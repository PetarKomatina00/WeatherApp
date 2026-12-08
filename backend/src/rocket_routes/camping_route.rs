//! Geographic discovery only: catalog inclusion is not an availability claim.
use crate::DbConnection;
use chrono::NaiveDate;
use diesel::{
    prelude::*,
    sql_types::{Double, Nullable, Text},
};
use rocket::{http::Status, response::status::Custom, serde::json::Json};
use shared::camping::*;

type Failure = Custom<Json<serde_json::Value>>;
fn failure(status: Status, message: &str) -> Failure {
    Custom(status, Json(serde_json::json!({"error":message})))
}
/// Representative city centers, not municipal boundaries. Offline discovery catalog.
pub fn cities() -> Vec<CampingCity> {
    [
        ("beograd", "Beograd", 44.8125, 20.4612),
        ("novi-sad", "Novi Sad", 45.2671, 19.8335),
        ("nis", "Niš", 43.3209, 21.8958),
        ("kragujevac", "Kragujevac", 44.0128, 20.9114),
        ("subotica", "Subotica", 46.1005, 19.6651),
        ("zrenjanin", "Zrenjanin", 45.3816, 20.3686),
        ("sombor", "Sombor", 45.7742, 19.1122),
        ("sremska-mitrovica", "Sremska Mitrovica", 44.9764, 19.6122),
        ("pancevo", "Pančevo", 44.8709, 20.6470),
        ("vrsac", "Vršac", 45.1167, 21.3036),
        ("sabac", "Šabac", 44.7467, 19.6900),
        ("valjevo", "Valjevo", 44.2751, 19.8982),
        ("loznica", "Loznica", 44.5333, 19.2258),
        ("uzice", "Užice", 43.8556, 19.8425),
        ("cacak", "Čačak", 43.8914, 20.3497),
        ("kraljevo", "Kraljevo", 43.7238, 20.6873),
        ("novi-pazar", "Novi Pazar", 43.1367, 20.5122),
        ("krusevac", "Kruševac", 43.5800, 21.3339),
        ("jagodina", "Jagodina", 43.9771, 21.2612),
        ("pozarevac", "Požarevac", 44.6213, 21.1878),
        ("smederevo", "Smederevo", 44.6644, 20.9276),
        ("bor", "Bor", 44.0749, 22.0959),
        ("zajecar", "Zaječar", 43.9036, 22.2641),
        ("pirot", "Pirot", 43.1531, 22.5861),
        ("leskovac", "Leskovac", 42.9981, 21.9461),
        ("vranje", "Vranje", 42.5514, 21.9003),
        ("prijepolje", "Prijepolje", 43.3892, 19.6487),
    ]
    .into_iter()
    .map(|(id, name, latitude, longitude)| CampingCity {
        id: id.into(),
        name: name.into(),
        latitude,
        longitude,
    })
    .collect()
}
#[derive(QueryableByName)]
struct Today {
    #[diesel(sql_type=Text)]
    today: String,
}
fn today(conn: &mut PgConnection) -> QueryResult<String> {
    diesel::sql_query(
        "SELECT (CURRENT_TIMESTAMP AT TIME ZONE 'Europe/Belgrade')::date::text AS today",
    )
    .get_result::<Today>(conn)
    .map(|d| d.today)
}
fn validate(input: &CampsiteSearchRequest, current: &str) -> Result<CampingCity, &'static str> {
    let city = cities()
        .into_iter()
        .find(|c| c.id == input.city_id)
        .ok_or("Izaberite podržani grad.")?;
    if !input.radius_km.is_finite() || input.radius_km < 1.0 || input.radius_km > 200.0 {
        return Err("Radijus mora biti od 1 do 200 km.");
    }
    if input.arrival != current {
        return Err("Dolazak mora biti današnji datum. Osvežite stranicu.");
    }
    let arrival = NaiveDate::parse_from_str(&input.arrival, "%Y-%m-%d")
        .map_err(|_| "Neispravan datum dolaska.")?;
    let departure = NaiveDate::parse_from_str(&input.departure, "%Y-%m-%d")
        .map_err(|_| "Neispravan datum odlaska.")?;
    if departure <= arrival {
        return Err("Odlazak mora biti posle dolaska.");
    }
    Ok(city)
}
pub fn distance_km(lat: f64, lon: f64, other_lat: f64, other_lon: f64) -> f64 {
    let dlat = (other_lat - lat).to_radians();
    let dlon = (other_lon - lon).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat.to_radians().cos() * other_lat.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.clamp(0.0, 1.0).sqrt().asin()
}
#[derive(QueryableByName)]
struct CatalogRow {
    #[diesel(sql_type=Text)]
    id: String,
    #[diesel(sql_type=Nullable<Text>)]
    name: Option<String>,
    #[diesel(sql_type=Double)]
    latitude: f64,
    #[diesel(sql_type=Double)]
    longitude: f64,
    #[diesel(sql_type=Nullable<Text>)]
    source_url: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    tags: Option<String>,
}
fn nearby(
    conn: &mut PgConnection,
    city: &CampingCity,
    radius: f64,
) -> QueryResult<Vec<NearbyCampsite>> {
    // The small imported catalog is evaluated once per explicit search. No provider calls.
    let rows=diesel::sql_query("SELECT c.id::text,c.name,c.latitude,c.longitude,s.source_url,(s.raw_element->'tags')::text AS tags FROM campsites c LEFT JOIN LATERAL (SELECT source_url,raw_element FROM campsite_sources WHERE campsite_id=c.id AND source='openstreetmap' ORDER BY external_id LIMIT 1) s ON true").load::<CatalogRow>(conn)?;
    let mut found = Vec::new();
    for row in rows {
        let distance = distance_km(city.latitude, city.longitude, row.latitude, row.longitude);
        if distance > radius {
            continue;
        }
        let tags: serde_json::Value = row
            .tags
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let mut restrictions = Vec::new();
        if let Some(access) = tags["access"].as_str() {
            restrictions.push(match access {
                "no" => "Pristup zabranjen".into(),
                "private" => "Privatan pristup".into(),
                "customers" => "Pristup za goste".into(),
                other => format!("Pristup (OSM): {other}"),
            });
        }
        if tags["informal"] == "yes" {
            restrictions.push("Neformalno kamp mesto".into());
        }
        if tags["backcountry"] == "yes" {
            restrictions.push("Kamp u prirodi / udaljeno područje".into());
        }
        if let Some(kind) = tags["camp_site"].as_str() {
            restrictions.push(format!("Tip kampa (OSM): {kind}"));
        }
        found.push(NearbyCampsite {
            id: row.id,
            name: row.name,
            latitude: row.latitude,
            longitude: row.longitude,
            distance_km: distance,
            restrictions,
            source_url: row.source_url,
        });
    }
    found.sort_by(|a, b| {
        a.distance_km
            .total_cmp(&b.distance_km)
            .then(a.id.cmp(&b.id))
    });
    Ok(found)
}
#[utoipa::path(get,path="/camping/options",responses((status=200,body=CampingSearchOptions)))]
#[get("/camping/options")]
pub async fn options(db: DbConnection) -> Result<Json<CampingSearchOptions>, Failure> {
    let date = db.run(today).await.map_err(|_| {
        failure(
            Status::ServiceUnavailable,
            "Katalog trenutno nije dostupan.",
        )
    })?;
    Ok(Json(CampingSearchOptions {
        today: date,
        cities: cities(),
    }))
}
#[utoipa::path(post,path="/camping/search",request_body=CampsiteSearchRequest,responses((status=200,body=CampsiteSearchResponse),(status=400,description="Invalid search")))]
#[post("/camping/search", format = "json", data = "<input>")]
pub async fn search(
    db: DbConnection,
    input: Json<CampsiteSearchRequest>,
) -> Result<Json<CampsiteSearchResponse>, Failure> {
    db.run(move |conn| {
        let date = today(conn).map_err(|_| {
            failure(
                Status::ServiceUnavailable,
                "Katalog trenutno nije dostupan.",
            )
        })?;
        let city = validate(&input, &date).map_err(|m| failure(Status::BadRequest, m))?;
        let campsites = nearby(conn, &city, input.radius_km).map_err(|_| {
            failure(
                Status::ServiceUnavailable,
                "Pretraga trenutno nije dostupna.",
            )
        })?;
        Ok(Json(CampsiteSearchResponse {
            city,
            radius_km: input.radius_km,
            arrival: input.arrival.clone(),
            departure: input.departure.clone(),
            campsites,
        }))
    })
    .await
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request() -> CampsiteSearchRequest {
        CampsiteSearchRequest {
            city_id: "beograd".into(),
            radius_km: 25.0,
            arrival: "2026-12-08".into(),
            departure: "2026-12-09".into(),
        }
    }
    #[test]
    fn validates_dates_city_and_radius() {
        let mut q = request();
        assert!(validate(&q, "2026-12-08").is_ok());
        for radius in [0.0, 200.001, f64::NAN, f64::INFINITY] {
            q.radius_km = radius;
            assert!(validate(&q, "2026-12-08").is_err());
        }
        q = request();
        assert!(validate(&q, "2026-12-09").is_err());
        q.departure = q.arrival.clone();
        assert!(validate(&q, "2026-12-08").is_err());
        q = request();
        q.city_id = "unknown".into();
        assert!(validate(&q, "2026-12-08").is_err());
    }
    #[test]
    fn spherical_distance_and_boundary() {
        assert_eq!(distance_km(44.0, 20.0, 44.0, 20.0), 0.0);
        let latitude = (25.0 / 6371.0_f64).to_degrees();
        assert!((distance_km(0.0, 0.0, latitude, 0.0) - 25.0).abs() < 1e-10);
        assert!(distance_km(0.0, 0.0, latitude + 0.0001, 0.0) > 25.0);
    }
    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_CAMPING_DATABASE_URL with imported catalog"]
    async fn postgres_http_search() {
        use rocket::{http::ContentType, local::asynchronous::Client};
        let url =
            std::env::var("TEST_CAMPING_DATABASE_URL").expect("Set isolated test database URL");
        let figment = rocket::Config::figment().merge((
            "databases",
            serde_json::json!({"postgres":{"url":url,"pool_size":2}}),
        ));
        let client = Client::tracked(
            rocket::custom(figment)
                .attach(DbConnection::fairing())
                .mount("/backend", routes![options, search]),
        )
        .await
        .unwrap();
        let response = client.get("/backend/camping/options").dispatch().await;
        assert_eq!(response.status(), Status::Ok);
        let options: CampingSearchOptions = response.into_json().await.unwrap();
        assert_eq!(options.cities.len(), cities().len());
        let date = NaiveDate::parse_from_str(&options.today, "%Y-%m-%d").unwrap();
        let mut q = request();
        q.arrival = options.today;
        q.departure = date.succ_opt().unwrap().to_string();
        q.radius_km = 200.0;
        let response = client
            .post("/backend/camping/search")
            .header(ContentType::JSON)
            .body(serde_json::to_string(&q).unwrap())
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        let payload: CampsiteSearchResponse = response.into_json().await.unwrap();
        assert!(!payload.campsites.is_empty());
        assert!(payload
            .campsites
            .windows(2)
            .all(|pair| pair[0].distance_km <= pair[1].distance_km));
        assert!(payload
            .campsites
            .iter()
            .all(|camp| camp.distance_km <= 200.0));
        assert!(payload.campsites.iter().any(|camp| camp.name.is_none()));
        for invalid in [0.0, 200.1] {
            q.radius_km = invalid;
            let response = client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(serde_json::to_string(&q).unwrap())
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::BadRequest);
        }
        q.radius_km = 25.0;
        q.arrival = "2000-01-01".into();
        assert_eq!(
            client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(serde_json::to_string(&q).unwrap())
                .dispatch()
                .await
                .status(),
            Status::BadRequest
        );
        assert_eq!(
            client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body("{}")
                .dispatch()
                .await
                .status(),
            Status::UnprocessableEntity
        );
        q.arrival = date.to_string();
        q.departure = q.arrival.clone();
        assert_eq!(
            client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(serde_json::to_string(&q).unwrap())
                .dispatch()
                .await
                .status(),
            Status::BadRequest
        );
    }
}
