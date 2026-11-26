use gloo_net::http::Request;
use shared::routing::{RouteError, RouteRequest, RouteResponse};

/// Route requests are public and do not need authentication cookies.
pub async fn calculate_car_route(
    backend_url: &str,
    route: &RouteRequest,
) -> Result<RouteResponse, String> {
    let request = Request::post(&format!("{}/routes/car", backend_url.trim_end_matches('/')))
        .json(route)
        .map_err(|_| "Could not prepare the route request.".to_owned())?;
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach the routing service. Please try again.".to_owned())?;
    if !response.ok() {
        return Err(response
            .json::<RouteError>()
            .await
            .map(|error| error.message)
            .unwrap_or_else(|_| {
                "The route could not be calculated. Please try again.".to_owned()
            }));
    }
    response
        .json::<RouteResponse>()
        .await
        .map_err(|_| "The routing service returned an unreadable response.".to_owned())
}
