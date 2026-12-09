//! Authenticated five-day forecasts with application warning thresholds.
mod warnings;
use super::forecast_control::ControlError;
pub use super::forecast_control::ForecastResources;
use crate::{jwt::jwt_guards::User, web_security::BrowserWrite, DbConnection};
use chrono::{DateTime, Days, Duration, NaiveDate, Utc};
use chrono_tz::Europe::Belgrade;
use diesel::{
    prelude::*,
    sql_types::{Double, Text},
};
use rocket::{
    http::Status,
    response::{Responder, Response},
    serde::json::Json,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration as StdDuration};
use uuid::Uuid;
pub use warnings::ForecastWarning;
use warnings::Thresholds;

pub struct Failure {
    status: Status,
    body: serde_json::Value,
    retry_after: Option<u64>,
}
impl<'r> Responder<'r, 'static> for Failure {
    fn respond_to(self, request: &'r rocket::Request<'_>) -> rocket::response::Result<'static> {
        let mut response = Response::build_from(Json(self.body).respond_to(request)?);
        response.status(self.status);
        if let Some(seconds) = self.retry_after {
            response.raw_header("Retry-After", seconds.to_string());
        }
        response.ok()
    }
}
fn failure(status: Status, message: &str) -> Failure {
    Failure {
        status,
        body: serde_json::json!({"error":message}),
        retry_after: None,
    }
}
fn control_failure(error: ControlError) -> Failure {
    match error {
        ControlError::Unavailable => failure(
            Status::ServiceUnavailable,
            "Prognoza trenutno nije dostupna. Pokušajte ponovo kasnije.",
        ),
        ControlError::RateLimited(seconds) => Failure {
            status: Status::TooManyRequests,
            body: serde_json::json!({"error":"Trenutno se pribavlja veliki broj prognoza. Pokušajte ponovo malo kasnije.","retry_after_secs":seconds}),
            retry_after: Some(seconds),
        },
    }
}
#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ForecastRequest {
    #[schema(value_type = String, format = "uuid")]
    campsite_id: Uuid,
    #[schema(value_type = String, format = Date)]
    arrival: NaiveDate,
    #[schema(value_type = String, format = Date)]
    departure: NaiveDate,
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ForecastSlot {
    #[schema(value_type = String, format = DateTime)]
    timestamp: DateTime<Utc>,
    temperature_c: f64,
    weather_ids: Vec<u16>,
    description: String,
    rain_mm_3h: f64,
    snow_mm_3h: f64,
    precipitation_probability: f64,
    wind_m_s: f64,
    gust_m_s: Option<f64>,
    thunderstorm: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Snapshot {
    fetched_at: DateTime<Utc>,
    slots: Vec<ForecastSlot>,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ForecastDay {
    #[schema(value_type = String, format = Date)]
    date: NaiveDate,
    status: &'static str,
    slots: Vec<ForecastSlot>,
    warnings: Vec<ForecastWarning>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct ForecastResponse {
    #[schema(value_type = String, format = "uuid")]
    campsite_id: Uuid,
    #[schema(value_type = String, format = DateTime)]
    fetched_at: DateTime<Utc>,
    source: &'static str,
    days: Vec<ForecastDay>,
}
#[derive(QueryableByName)]
struct Location {
    #[diesel(sql_type = Double)]
    latitude: f64,
    #[diesel(sql_type = Double)]
    longitude: f64,
}
#[derive(QueryableByName)]
struct Cached {
    #[diesel(sql_type = Text)]
    document: String,
}
#[derive(Deserialize)]
struct ProviderDocument {
    list: Vec<ProviderSlot>,
}
#[derive(Deserialize)]
struct ProviderSlot {
    dt: i64,
    main: Temperature,
    weather: Vec<Conditions>,
    wind: Wind,
    pop: f64,
    rain: Option<Precipitation>,
    snow: Option<Precipitation>,
}
#[derive(Deserialize)]
struct Temperature {
    temp: f64,
}
#[derive(Deserialize)]
struct Conditions {
    id: u16,
    description: String,
}
#[derive(Deserialize)]
struct Wind {
    speed: f64,
    gust: Option<f64>,
}
#[derive(Deserialize)]
struct Precipitation {
    #[serde(rename = "3h")]
    three_hours: f64,
}

fn valid_dates(input: &ForecastRequest, now: DateTime<Utc>) -> bool {
    input.arrival == now.with_timezone(&Belgrade).date_naive()
        && input.departure > input.arrival
        && (input.departure - input.arrival).num_days() <= 366
}

fn normalize(document: ProviderDocument, fetched_at: DateTime<Utc>) -> Result<Snapshot, ()> {
    if document.list.is_empty() || document.list.len() > 48 {
        return Err(());
    }
    let mut slots = BTreeMap::new();
    for entry in document.list {
        let timestamp = DateTime::<Utc>::from_timestamp(entry.dt, 0).ok_or(())?;
        // Ignore already expired entries and reject data beyond this product's rolling horizon.
        if timestamp < fetched_at {
            continue;
        }
        if timestamp > fetched_at + Duration::days(5) + Duration::minutes(5) {
            return Err(());
        }
        let rain = entry.rain.map_or(0.0, |v| v.three_hours);
        let snow = entry.snow.map_or(0.0, |v| v.three_hours);
        if !entry.main.temp.is_finite()
            || !(-100.0..=70.0).contains(&entry.main.temp)
            || !entry.pop.is_finite()
            || !(0.0..=1.0).contains(&entry.pop)
            || !rain.is_finite()
            || rain < 0.0
            || !snow.is_finite()
            || snow < 0.0
            || !entry.wind.speed.is_finite()
            || entry.wind.speed < 0.0
            || entry.wind.gust.is_some_and(|v| !v.is_finite() || v < 0.0)
            || entry.weather.is_empty()
        {
            return Err(());
        }
        let ids: Vec<_> = entry.weather.iter().map(|v| v.id).collect();
        let description = entry
            .weather
            .iter()
            .map(|v| v.description.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        if description.len() > 1000 {
            return Err(());
        }
        if slots.contains_key(&timestamp) {
            return Err(());
        }
        slots.insert(
            timestamp,
            ForecastSlot {
                timestamp,
                temperature_c: entry.main.temp,
                thunderstorm: ids.iter().any(|id| (200..300).contains(id)),
                weather_ids: ids,
                description,
                rain_mm_3h: rain,
                snow_mm_3h: snow,
                precipitation_probability: entry.pop,
                wind_m_s: entry.wind.speed,
                gust_m_s: entry.wind.gust,
            },
        );
    }
    if slots.is_empty() {
        return Err(());
    }
    Ok(Snapshot {
        fetched_at,
        slots: slots.into_values().collect(),
    })
}

fn response(
    input: &ForecastRequest,
    snapshot: Snapshot,
    now: DateTime<Utc>,
    thresholds: Thresholds,
) -> ForecastResponse {
    let mut grouped: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for slot in snapshot.slots {
        if slot.timestamp >= now {
            grouped
                .entry(slot.timestamp.with_timezone(&Belgrade).date_naive())
                .or_default()
                .push(slot);
        }
    }
    let mut date = input.arrival;
    let mut days = Vec::new();
    while date < input.departure {
        let slots = grouped.remove(&date).unwrap_or_default();
        // Eight slots alone must not hide a missing interval. DST days are conservative partials.
        let continuous = slots
            .windows(2)
            .all(|pair| pair[1].timestamp - pair[0].timestamp == Duration::hours(3));
        let full = slots.len() == 8
            && continuous
            && slots.first().is_some_and(|v| {
                v.timestamp.with_timezone(&Belgrade).time()
                    < chrono::NaiveTime::from_hms_opt(3, 0, 0).unwrap()
            })
            && slots.last().is_some_and(|v| {
                v.timestamp.with_timezone(&Belgrade).time()
                    >= chrono::NaiveTime::from_hms_opt(21, 0, 0).unwrap()
            });
        days.push(ForecastDay {
            date,
            status: if slots.is_empty() {
                "unavailable"
            } else if full {
                "available"
            } else {
                "partial"
            },
            warnings: warnings::evaluate(&slots, thresholds),
            slots,
        });
        date = date
            .checked_add_days(Days::new(1))
            .expect("Validated bounded date range");
    }
    ForecastResponse {
        campsite_id: input.campsite_id,
        fetched_at: snapshot.fetched_at,
        source: "OpenWeather",
        days,
    }
}

async fn fetch(
    url: &str,
    key: &str,
    location: &Location,
    now: DateTime<Utc>,
) -> Result<Snapshot, ()> {
    let parsed = reqwest::Url::parse(url).map_err(|_| ())?;
    if parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !(parsed.scheme() == "https"
            || (parsed.scheme() == "http"
                && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))))
    {
        return Err(());
    }
    let client = reqwest::Client::builder()
        .timeout(StdDuration::from_secs(12))
        .connect_timeout(StdDuration::from_secs(4))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ())?;
    let mut received = client
        .get(url)
        .query(&[
            ("lat", location.latitude.to_string()),
            ("lon", location.longitude.to_string()),
            ("appid", key.to_owned()),
            ("units", "metric".into()),
        ])
        .send()
        .await
        .map_err(|_| ())?;
    if !received.status().is_success()
        || received.content_length().is_some_and(|size| size > 512_000)
    {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = received.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 512_000 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    normalize(serde_json::from_slice(&bytes).map_err(|_| ())?, now)
}

async fn cached_snapshot(
    db: &DbConnection,
    campsite: Uuid,
) -> Result<Option<Snapshot>, ControlError> {
    let id = campsite.to_string();
    let cached = db.run(move |conn| diesel::sql_query("SELECT document::text FROM campsite_forecast_snapshots WHERE campsite_id = $1::uuid AND fetched_at > now() - interval '15 minutes' ORDER BY fetched_at DESC LIMIT 1")
        .bind::<Text,_>(id).get_result::<Cached>(conn).optional()).await.map_err(|_| ControlError::Unavailable)?;
    let now = Utc::now();
    Ok(cached
        .and_then(|v| serde_json::from_str::<Snapshot>(&v.document).ok())
        .filter(|snapshot| {
            snapshot.fetched_at <= now
                && snapshot.fetched_at > now - Duration::minutes(15)
                && snapshot.slots.iter().any(|slot| slot.timestamp >= now)
        }))
}

/// Resolve authentication and browser origin before acquiring a database connection.
pub struct ForecastAccess(DbConnection, Option<ForecastResources>);
#[rocket::async_trait]
impl<'r> rocket::request::FromRequest<'r> for ForecastAccess {
    type Error = Status;
    async fn from_request(
        request: &'r rocket::Request<'_>,
    ) -> rocket::request::Outcome<Self, Status> {
        use rocket::request::Outcome;
        if !matches!(request.guard::<User>().await, Outcome::Success(_)) {
            return Outcome::Error((Status::Unauthorized, Status::Unauthorized));
        }
        if !matches!(request.guard::<BrowserWrite>().await, Outcome::Success(_)) {
            return Outcome::Error((Status::Forbidden, Status::Forbidden));
        }
        match request.guard::<DbConnection>().await {
            Outcome::Success(db) => Outcome::Success(Self(
                db,
                request.rocket().state::<ForecastResources>().cloned(),
            )),
            _ => Outcome::Error((Status::ServiceUnavailable, Status::ServiceUnavailable)),
        }
    }
}

#[utoipa::path(post, path = "/backend/camping/forecast", request_body = ForecastRequest,
    responses((status = 200, body = ForecastResponse), (status = 400, description = "Invalid dates or JSON"),
        (status = 401, description = "Login required"), (status = 403, description = "Untrusted browser request"),
        (status = 404, description = "Campsite not found"), (status = 429, description = "Forecast provider budget exhausted; Retry-After seconds"), (status = 503, description = "Forecast temporarily unavailable")),
    tag = "Camping")]
#[post("/camping/forecast", format = "json", data = "<input>")]
pub async fn forecast(
    access: Result<ForecastAccess, Status>,
    input: Result<Json<ForecastRequest>, rocket::serde::json::Error<'_>>,
) -> Result<Json<ForecastResponse>, Failure> {
    // Handle failures here so the browser receives JSON instead of Rocket's HTML errors.
    let ForecastAccess(db, resources) = access.map_err(|status| {
        failure(
            status,
            match status.code {
                401 => "Prijavite se da biste pogledali prognozu za kamp.",
                403 => "Zahtev nije prihvaćen. Osvežite stranicu i pokušajte ponovo.",
                _ => "Prognoza trenutno nije dostupna. Pokušajte ponovo kasnije.",
            },
        )
    })?;
    let input = input
        .map_err(|_| failure(Status::BadRequest, "Podaci za prognozu nisu ispravni."))?
        .into_inner();
    let now = Utc::now();
    if !valid_dates(&input, now) {
        return Err(failure(
            Status::BadRequest,
            "Dolazak mora biti danas, a odlazak posle dolaska, najviše 366 dana kasnije.",
        ));
    }
    let thresholds = Thresholds::configured().map_err(|_| {
        failure(
            Status::ServiceUnavailable,
            "Prognoza trenutno nije podešena. Pokušajte ponovo kasnije.",
        )
    })?;
    let id = input.campsite_id.to_string();
    let location = db
        .run(move |conn| {
            diesel::sql_query("SELECT latitude, longitude FROM campsites WHERE id = $1::uuid")
                .bind::<Text, _>(id)
                .get_result::<Location>(conn)
                .optional()
        })
        .await
        .map_err(|_| {
            failure(
                Status::ServiceUnavailable,
                "Podaci o kampu trenutno nisu dostupni.",
            )
        })?
        .ok_or_else(|| failure(Status::NotFound, "Izabrani kamp nije pronađen."))?;
    if let Some(snapshot) = cached_snapshot(&db, input.campsite_id)
        .await
        .map_err(control_failure)?
    {
        return Ok(Json(response(&input, snapshot, Utc::now(), thresholds)));
    }
    let key = std::env::var("WEATHER_API_KEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            failure(
                Status::ServiceUnavailable,
                "Prognoza trenutno nije podešena. Pokušajte ponovo kasnije.",
            )
        })?;
    let url = std::env::var("CAMPING_FORECAST_API_URL")
        .unwrap_or_else(|_| "https://api.openweathermap.org/data/2.5/forecast".into());
    let coordinator = resources
        .ok_or_else(|| control_failure(ControlError::Unavailable))?
        .coordinator(&key)
        .map_err(control_failure)?;
    let snapshot = coordinator.get_or_fetch(input.campsite_id,
        || cached_snapshot(&db, input.campsite_id),
        || async {
            let snapshot = fetch(&url, &key, &location, Utc::now()).await
                .map_err(|_| ControlError::Unavailable)?;
            let document = serde_json::to_string(&snapshot).map_err(|_| ControlError::Unavailable)?;
            let fetched_at = snapshot.fetched_at.to_rfc3339();
            let id = input.campsite_id.to_string();
            db.run(move |conn| diesel::sql_query("INSERT INTO campsite_forecast_snapshots(campsite_id,fetched_at,provider,document) VALUES ($1::uuid,$2::timestamptz,'OpenWeather',$3::jsonb)")
                .bind::<Text,_>(id).bind::<Text,_>(fetched_at).bind::<Text,_>(document).execute(conn)).await
                .map_err(|_| ControlError::Unavailable)?;
            Ok(snapshot)
        }).await.map_err(control_failure)?;
    Ok(Json(response(&input, snapshot, Utc::now(), thresholds)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rocket::{http::ContentType, local::asynchronous::Client};
    use serde_json::json;

    fn now(value: &str) -> DateTime<Utc> {
        value.parse().unwrap()
    }
    fn request(date: &str, departure: &str) -> ForecastRequest {
        ForecastRequest {
            campsite_id: Uuid::nil(),
            arrival: date.parse().unwrap(),
            departure: departure.parse().unwrap(),
        }
    }
    fn provider_slot(timestamp: DateTime<Utc>) -> serde_json::Value {
        json!({"dt":timestamp.timestamp(),"main":{"temp":18.5},"weather":[{"id":211,"description":"thunderstorm"}],"wind":{"speed":4.0,"gust":7.0},"pop":0.8,"rain":{"3h":2.5}})
    }
    #[test]
    fn dates_use_belgrade_and_reject_arbitrary_start_or_unbounded_stays() {
        let timestamp = now("2026-06-01T22:30:00Z");
        assert!(valid_dates(&request("2026-06-02", "2026-06-12"), timestamp));
        assert!(!valid_dates(
            &request("2026-06-01", "2026-06-12"),
            timestamp
        ));
        assert!(!valid_dates(
            &request("2026-06-02", "2026-06-02"),
            timestamp
        ));
        assert!(!valid_dates(
            &request("2026-06-02", "2028-06-02"),
            timestamp
        ));
    }
    #[test]
    fn ten_day_stay_preserves_partial_boundaries_and_unknown_days() {
        let timestamp = now("2026-12-09T10:00:00Z");
        let list: Vec<_> = (0..40)
            .map(|i| provider_slot(timestamp + Duration::hours(2 + i * 3)))
            .collect();
        let snapshot = normalize(
            serde_json::from_value(json!({"list":list})).unwrap(),
            timestamp,
        )
        .unwrap();
        let result = response(
            &request("2026-12-09", "2026-12-19"),
            snapshot,
            timestamp,
            Thresholds::default(),
        );
        assert_eq!(result.days.len(), 10);
        assert_eq!(result.days[0].status, "partial");
        assert_eq!(result.days[1].status, "available");
        assert_eq!(result.days[5].status, "partial");
        assert!(result.days[6..]
            .iter()
            .all(|d| d.status == "unavailable" && d.slots.is_empty()));
        let slot = &result.days[0].slots[0];
        assert!(slot.thunderstorm);
        assert_eq!(slot.rain_mm_3h, 2.5);
        assert_eq!(slot.snow_mm_3h, 0.0);
        assert_eq!(slot.weather_ids, vec![211]);
        assert_eq!(slot.precipitation_probability, 0.8);
    }
    #[test]
    fn daylight_saving_groups_by_actual_serbian_dates() {
        let timestamp = now("2026-03-28T22:00:00Z");
        let list = vec![
            provider_slot(now("2026-03-28T23:00:00Z")),
            provider_slot(now("2026-03-29T22:00:00Z")),
        ];
        let snapshot = normalize(
            serde_json::from_value(json!({"list":list})).unwrap(),
            timestamp,
        )
        .unwrap();
        let result = response(
            &request("2026-03-28", "2026-03-31"),
            snapshot,
            timestamp,
            Thresholds::default(),
        );
        assert_eq!(result.days[0].status, "unavailable");
        assert_eq!(result.days[1].slots.len(), 1);
        assert_eq!(result.days[2].slots.len(), 1);
    }
    #[test]
    fn missing_intervals_and_expired_cached_slots_never_mean_full_day() {
        let timestamp = now("2026-12-09T00:00:00Z");
        let list: Vec<_> = (0..8)
            .filter(|i| *i != 3)
            .map(|i| provider_slot(timestamp + Duration::hours(i * 3)))
            .collect();
        let snapshot = normalize(
            serde_json::from_value(json!({"list":list})).unwrap(),
            timestamp,
        )
        .unwrap();
        let result = response(
            &request("2026-12-09", "2026-12-10"),
            snapshot,
            timestamp + Duration::hours(4),
            Thresholds::default(),
        );
        assert_eq!(result.days[0].status, "partial");
        assert!(result.days[0]
            .slots
            .iter()
            .all(|s| s.timestamp >= timestamp + Duration::hours(4)));
    }
    #[test]
    fn rejects_empty_invalid_or_out_of_horizon_provider_data() {
        let timestamp = now("2026-12-09T10:00:00Z");
        assert!(normalize(ProviderDocument { list: vec![] }, timestamp).is_err());
        let mut slot = provider_slot(timestamp + Duration::hours(2));
        slot["pop"] = json!(2.0);
        assert!(normalize(
            serde_json::from_value(json!({"list":[slot]})).unwrap(),
            timestamp
        )
        .is_err());
        let slot = provider_slot(timestamp + Duration::days(6));
        assert!(normalize(
            serde_json::from_value(json!({"list":[slot]})).unwrap(),
            timestamp
        )
        .is_err());
    }
    #[rocket::async_test]
    async fn anonymous_request_returns_friendly_json_without_db_or_provider_setup() {
        let client = Client::tracked(
            rocket::build()
                .attach(crate::web_security::SecurityHeaders)
                .mount("/backend", routes![forecast]),
        )
        .await
        .unwrap();
        for body in ["{}", "not-json"] {
            let received = client
                .post("/backend/camping/forecast")
                .header(ContentType::JSON)
                .body(body)
                .dispatch()
                .await;
            assert_eq!(received.status(), Status::Unauthorized);
            assert_eq!(
                received.headers().get_one("Cache-Control"),
                Some("private, no-store")
            );
            let body = received.into_json::<serde_json::Value>().await.unwrap();
            assert!(body["error"].as_str().unwrap().contains("Prijavite"));
        }
    }
    #[rocket::async_test]
    async fn mock_provider_receives_camp_coordinates_and_metric_units() {
        use std::io::{Read, Write};
        let timestamp = now("2026-12-09T10:00:00Z");
        let document = json!({"list":[provider_slot(timestamp + Duration::hours(2))]}).to_string();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(StdDuration::from_secs(3)))
                .unwrap();
            let mut bytes = [0; 4096];
            let size = stream.read(&mut bytes).unwrap();
            let request = std::str::from_utf8(&bytes[..size]).unwrap();
            assert!(
                request.contains("lat=44.8")
                    && request.contains("lon=20.4")
                    && request.contains("units=metric")
            );
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",document.len(),document).unwrap();
        });
        let result = fetch(
            &format!("http://{address}/forecast"),
            "test-key",
            &Location {
                latitude: 44.8,
                longitude: 20.4,
            },
            timestamp,
        )
        .await
        .unwrap();
        assert_eq!(result.slots.len(), 1);
        task.join().unwrap();
    }
    #[rocket::get("/test-session")]
    fn test_session(cookies: &rocket::http::CookieJar<'_>) {
        cookies.add_private(rocket::http::Cookie::new("access_token", "test-only"));
    }

    #[rocket::get("/rate-limit-fixture")]
    fn rate_limit_fixture() -> Result<Json<serde_json::Value>, Failure> {
        Err(control_failure(ControlError::RateLimited(12)))
    }

    #[rocket::async_test]
    async fn budget_exhaustion_has_json_and_retry_after_header() {
        let security = crate::web_security::WebSecurity::new(
            false,
            "http://localhost:8001",
            "http://localhost:8000",
            "example.auth0.com",
            "client",
            "audience",
            &[],
        )
        .unwrap();
        let cors = crate::config_cors::cors::cors(&security).unwrap();
        let client = Client::tracked(
            rocket::build()
                .attach(cors)
                .mount("/", routes![rate_limit_fixture]),
        )
        .await
        .unwrap();
        let received = client
            .get("/rate-limit-fixture")
            .header(rocket::http::Header::new("Origin", "http://localhost:8001"))
            .dispatch()
            .await;
        assert_eq!(received.status(), Status::TooManyRequests);
        assert_eq!(received.headers().get_one("Retry-After"), Some("12"));
        assert!(received
            .headers()
            .get_one("Access-Control-Expose-Headers")
            .unwrap()
            .split(',')
            .any(|header| header.trim().eq_ignore_ascii_case("Retry-After")));
        let body = received.into_json::<serde_json::Value>().await.unwrap();
        assert_eq!(body["retry_after_secs"], 12);
        assert!(body["error"].as_str().unwrap().contains("Pokušajte"));
    }

    /// Uses a test-only verified-user cache; never modifies production authentication.
    #[rocket::async_test]
    #[ignore = "Requires TEST_FORECAST_DATABASE_URL (migrated) and TEST_FORECAST_REDIS_URL"]
    async fn database_snapshot_reaches_authenticated_stay_response() {
        use rocket::{
            fairing::{Fairing, Info, Kind},
            http::Header,
        };
        struct TestIdentity;
        #[rocket::async_trait]
        impl Fairing for TestIdentity {
            fn info(&self) -> Info {
                Info {
                    name: "Test-only verified identity",
                    kind: Kind::Request,
                }
            }
            async fn on_request(&self, req: &mut rocket::Request<'_>, _: &mut rocket::Data<'_>) {
                req.local_cache(|| {
                    let mut claims = crate::models::Claims::default();
                    claims.sub = "forecast-test".into();
                    crate::jwt::jwt_guards::VerifiedUser(Ok(claims))
                });
            }
        }
        let database_url =
            std::env::var("TEST_FORECAST_DATABASE_URL").expect("Set forecast test database URL");
        let mut connection =
            PgConnection::establish(&database_url).expect("Test database must be reachable");
        let id = Uuid::new_v4();
        diesel::sql_query("INSERT INTO campsites(id,name,latitude,longitude) VALUES ($1::uuid,'Forecast integration fixture',44.8,20.4)")
            .bind::<Text,_>(id.to_string()).execute(&mut connection).unwrap();
        let timestamp = Utc::now();
        use std::io::{Read, Write};
        let document = json!({"list":[provider_slot(timestamp + Duration::hours(2))]}).to_string();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let task = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(StdDuration::from_secs(3)))
                .unwrap();
            let mut bytes = [0; 4096];
            let size = stream.read(&mut bytes).unwrap();
            let request = std::str::from_utf8(&bytes[..size]).unwrap();
            assert!(request.contains("lat=44.8") && request.contains("lon=20.4"));
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",document.len(),document).unwrap();
        });
        struct Restore {
            key: Option<std::ffi::OsString>,
            url: Option<std::ffi::OsString>,
            connection: PgConnection,
            id: String,
        }
        impl Drop for Restore {
            fn drop(&mut self) {
                for (name, value) in [
                    ("WEATHER_API_KEY", &self.key),
                    ("CAMPING_FORECAST_API_URL", &self.url),
                ] {
                    if let Some(value) = value {
                        std::env::set_var(name, value);
                    } else {
                        std::env::remove_var(name);
                    }
                }
                let _ = diesel::sql_query("DELETE FROM campsites WHERE id=$1::uuid")
                    .bind::<Text, _>(&self.id)
                    .execute(&mut self.connection);
            }
        }
        let _restore = Restore {
            key: std::env::var_os("WEATHER_API_KEY"),
            url: std::env::var_os("CAMPING_FORECAST_API_URL"),
            connection: PgConnection::establish(&database_url).unwrap(),
            id: id.to_string(),
        };
        std::env::set_var("WEATHER_API_KEY", "test-only-key");
        std::env::set_var(
            "CAMPING_FORECAST_API_URL",
            format!("http://{address}/forecast"),
        );
        let redis_url =
            std::env::var("TEST_FORECAST_REDIS_URL").expect("Set isolated forecast Redis URL");
        let pool = deadpool_redis::Config::from_url(redis_url)
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .unwrap();
        let resources = ForecastResources::from_pool(pool);
        let config = rocket::Config::figment().merge((
            "databases",
            json!({"postgres":{"url":database_url,"pool_size":2}}),
        ));
        let security = crate::web_security::WebSecurity::new(
            false,
            "http://localhost:8001",
            "http://localhost:8000",
            "example.auth0.com",
            "client",
            "audience",
            &[],
        )
        .unwrap();
        let client = Client::tracked(
            rocket::custom(config)
                .manage(resources)
                .manage(security)
                .attach(DbConnection::fairing())
                .attach(TestIdentity)
                .mount("/backend", routes![forecast, test_session]),
        )
        .await
        .unwrap();
        client.get("/backend/test-session").dispatch().await;
        let arrival = timestamp.with_timezone(&Belgrade).date_naive();
        let payload =
            json!({"campsite_id":id,"arrival":arrival,"departure":arrival + Duration::days(10)})
                .to_string();
        let denied = client
            .post("/backend/camping/forecast")
            .header(ContentType::JSON)
            .body(payload.clone())
            .dispatch()
            .await;
        assert_eq!(denied.status(), Status::Forbidden);
        assert!(denied.into_json::<serde_json::Value>().await.unwrap()["error"].is_string());
        let received = client
            .post("/backend/camping/forecast")
            .header(ContentType::JSON)
            .header(Header::new("Origin", "http://localhost:8001"))
            .header(Header::new("X-Weather-Request", "1"))
            .body(payload.clone())
            .dispatch()
            .await;
        assert_eq!(received.status(), Status::Ok);
        let received = received.into_json::<serde_json::Value>().await.unwrap();
        assert_eq!(received["days"].as_array().unwrap().len(), 10);
        assert!(received["days"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["slots"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["thunderstorm"] == true && s["rain_mm_3h"] == 2.5)));
        assert_eq!(received["days"][9]["status"], "unavailable");
        task.join().unwrap();
        let stored = diesel::sql_query(
            "SELECT document::text FROM campsite_forecast_snapshots WHERE campsite_id=$1::uuid",
        )
        .bind::<Text, _>(id.to_string())
        .get_result::<Cached>(&mut connection)
        .unwrap();
        let stored: Snapshot = serde_json::from_str(&stored.document).unwrap();
        assert!(stored.slots[0].thunderstorm);
        assert_eq!(stored.slots[0].rain_mm_3h, 2.5);
        // The mock server is now gone; a second click must reuse the saved snapshot.
        let again = client
            .post("/backend/camping/forecast")
            .header(ContentType::JSON)
            .header(Header::new("Origin", "http://localhost:8001"))
            .header(Header::new("X-Weather-Request", "1"))
            .body(payload)
            .dispatch()
            .await;
        assert_eq!(again.status(), Status::Ok);
        #[derive(QueryableByName)]
        struct Count {
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            count: i64,
        }
        assert_eq!(diesel::sql_query("SELECT count(*) AS count FROM campsite_forecast_snapshots WHERE campsite_id=$1::uuid").bind::<Text,_>(id.to_string()).get_result::<Count>(&mut connection).unwrap().count,1);
        diesel::sql_query("DELETE FROM campsites WHERE id=$1::uuid")
            .bind::<Text, _>(id.to_string())
            .execute(&mut connection)
            .unwrap();
    }
}
