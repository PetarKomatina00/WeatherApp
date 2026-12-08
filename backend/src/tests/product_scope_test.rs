use crate::rocket_routes::weather_route::ApiDoc;
use utoipa::OpenApi;

#[test]
fn public_api_keeps_weather_and_excludes_retired_route_planning() {
    let document = serde_json::to_value(ApiDoc::openapi()).expect("Serialize public API");
    let paths = document["paths"].as_object().expect("Public API paths");
    assert!(paths.contains_key("/fetch/{city}"));
    assert!(!paths.contains_key("/backend/routes/car"));
    let schemas = document["components"]["schemas"]
        .as_object()
        .expect("Public schemas");
    for retired in ["Coordinates", "RouteRequest", "RouteResponse", "RouteError"] {
        assert!(!schemas.contains_key(retired), "Retired schema: {retired}");
    }
}
