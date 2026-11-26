//! Stateless car routing. Provider bodies and coordinates are never logged.
use std::time::Duration;

use rocket::{http::Status, response::status::Custom, serde::json::Json, State};
use serde::Deserialize;
use shared::routing::{Coordinates, RouteError, RouteRequest, RouteResponse};

const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
type RoutingFailure = Custom<Json<RouteError>>;

/// Prevent caches from retaining route geometry for either success or failure.
pub struct RoutingResponse(Result<Json<RouteResponse>, RoutingFailure>);

impl<'r> rocket::response::Responder<'r, 'static> for RoutingResponse {
    fn respond_to(self, request: &'r rocket::Request<'_>) -> rocket::response::Result<'static> {
        let mut response = self.0.respond_to(request)?;
        response.set_header(rocket::http::Header::new("Cache-Control", "no-store"));
        Ok(response)
    }
}

pub struct CarRouter {
    client: reqwest::Client,
    base_url: reqwest::Url,
}

impl CarRouter {
    pub fn from_env() -> Result<Self, String> {
        dotenv::dotenv().ok();
        Self::new(
            &std::env::var("OSRM_BASE_URL")
                .unwrap_or_else(|_| "https://router.project-osrm.org".into()),
            Duration::from_secs(10),
        )
    }

    pub fn new(base_url: &str, timeout: Duration) -> Result<Self, String> {
        let mut base_url = reqwest::Url::parse(base_url).map_err(|_| "Invalid OSRM_BASE_URL")?;
        if !matches!(base_url.scheme(), "http" | "https")
            || base_url.host_str().is_none()
            || !base_url.username().is_empty()
            || base_url.password().is_some()
            || base_url.query().is_some()
            || base_url.fragment().is_some()
        {
            return Err(
                "OSRM_BASE_URL must be an HTTP(S) URL without credentials, query or fragment"
                    .into(),
            );
        }
        let path = format!("{}/", base_url.path().trim_end_matches('/'));
        base_url.set_path(&path);
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Could not initialize routing HTTP client")?;
        Ok(Self { client, base_url })
    }

    async fn route(&self, request: &RouteRequest) -> Result<RouteResponse, RoutingFailure> {
        if !request.is_valid() {
            return Err(failure(
                Status::BadRequest,
                "invalid_coordinates",
                "Provide distinct valid origin and destination coordinates.",
            ));
        }
        let path = format!(
            "route/v1/driving/{},{};{},{}",
            request.origin.longitude,
            request.origin.latitude,
            request.destination.longitude,
            request.destination.latitude
        );
        let url = self.base_url.join(&path).map_err(|_| malformed())?;
        let mut response = self
            .client
            .get(url)
            .query(&[
                ("overview", "full"),
                ("geometries", "geojson"),
                ("alternatives", "false"),
                ("steps", "false"),
            ])
            .send()
            .await
            .map_err(transport_failure)?;
        let status = response.status();
        if !(status.is_success() || status == reqwest::StatusCode::BAD_REQUEST) {
            return Err(failure(
                Status::ServiceUnavailable,
                "routing_unavailable",
                "Routing provider is unavailable.",
            ));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_BODY_BYTES as u64)
        {
            return Err(malformed());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_failure)? {
            if body.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
                return Err(malformed());
            }
            body.extend_from_slice(&chunk);
        }
        let payload: OsrmResponse = serde_json::from_slice(&body).map_err(|_| malformed())?;
        if payload.code == "NoRoute" || payload.code == "NoSegment" {
            return Err(failure(
                Status::NotFound,
                "no_route",
                "No car route was found between these locations.",
            ));
        }
        if !status.is_success() || payload.code != "Ok" {
            return Err(malformed());
        }
        let routes = payload.routes.ok_or_else(malformed)?;
        if routes.len() != 1 {
            return Err(malformed());
        }
        let route = routes.into_iter().next().ok_or_else(malformed)?;
        if !route.distance.is_finite()
            || route.distance <= 0.0
            || !route.duration.is_finite()
            || route.duration <= 0.0
            || route.geometry.kind != "LineString"
            || route.geometry.coordinates.len() < 2
        {
            return Err(malformed());
        }
        let geometry: Vec<Coordinates> = route
            .geometry
            .coordinates
            .into_iter()
            .map(|[longitude, latitude]| Coordinates {
                latitude,
                longitude,
            })
            .collect();
        if geometry.iter().any(|point| !point.is_valid())
            || !geometry.windows(2).any(|pair| pair[0] != pair[1])
        {
            return Err(malformed());
        }
        Ok(RouteResponse {
            distance_meters: route.distance,
            duration_seconds: route.duration,
            geometry,
            provider: "OSRM".into(),
        })
    }
}

fn failure(status: Status, code: &str, message: &str) -> RoutingFailure {
    Custom(
        status,
        Json(RouteError {
            code: code.into(),
            message: message.into(),
        }),
    )
}
fn malformed() -> RoutingFailure {
    failure(
        Status::BadGateway,
        "invalid_routing_response",
        "Routing provider returned an invalid response.",
    )
}
fn transport_failure(error: reqwest::Error) -> RoutingFailure {
    if error.is_timeout() {
        failure(
            Status::GatewayTimeout,
            "routing_timeout",
            "Routing provider did not respond in time.",
        )
    } else {
        failure(
            Status::ServiceUnavailable,
            "routing_unavailable",
            "Routing provider is unavailable.",
        )
    }
}

#[derive(Deserialize)]
struct OsrmResponse {
    code: String,
    routes: Option<Vec<OsrmRoute>>,
}
#[derive(Deserialize)]
struct OsrmRoute {
    distance: f64,
    duration: f64,
    geometry: OsrmGeometry,
}
#[derive(Deserialize)]
struct OsrmGeometry {
    #[serde(rename = "type")]
    kind: String,
    coordinates: Vec<[f64; 2]>,
}

#[utoipa::path(post, path = "/backend/routes/car", request_body = RouteRequest,
    responses((status = 200, body = RouteResponse), (status = 400, body = RouteError),
        (status = 404, body = RouteError), (status = 502, body = RouteError),
        (status = 503, body = RouteError), (status = 504, body = RouteError)), tag = "Routing")]
#[post("/routes/car", format = "json", data = "<request>")]
pub async fn car_route(
    request: Result<Json<RouteRequest>, rocket::serde::json::Error<'_>>,
    router: &State<CarRouter>,
) -> RoutingResponse {
    RoutingResponse(handle_route(request, router).await)
}

async fn handle_route(
    request: Result<Json<RouteRequest>, rocket::serde::json::Error<'_>>,
    router: &State<CarRouter>,
) -> Result<Json<RouteResponse>, RoutingFailure> {
    let request = request.map_err(|_| {
        failure(
            Status::BadRequest,
            "invalid_request",
            "Provide a valid routing JSON request.",
        )
    })?;
    router.route(&request).await.map(Json)
}

#[cfg(test)]
mod tests;
