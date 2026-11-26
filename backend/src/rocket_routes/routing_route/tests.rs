use super::*;
use rocket::{http::ContentType, local::asynchronous::Client};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};

const REQUEST: &str = r#"{"origin":{"latitude":44.8,"longitude":20.4},"destination":{"latitude":43.3,"longitude":21.9}}"#;
const SUCCESS: &str = r#"{"code":"Ok","routes":[{"distance":230000,"duration":9000,"geometry":{"type":"LineString","coordinates":[[20.4,44.8],[21.9,43.3]]}}]}"#;

fn provider(status: &str, body: String, delay: Duration) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    let status = status.to_owned();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut bytes = [0; 4096];
        let count = stream.read(&mut bytes).unwrap();
        sender
            .send(String::from_utf8_lossy(&bytes[..count]).into_owned())
            .ok();
        thread::sleep(delay);
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    });
    (format!("http://{address}"), receiver)
}

async fn client(base: &str, timeout: Duration) -> Client {
    Client::tracked(
        rocket::build()
            .manage(CarRouter::new(base, timeout).unwrap())
            .mount("/backend", routes![car_route]),
    )
    .await
    .unwrap()
}

#[rocket::async_test]
async fn success_preserves_units_and_converts_osrm_longitude_first() {
    let (base, captured) = provider("200 OK", SUCCESS.into(), Duration::ZERO);
    let client = client(&base, Duration::from_secs(2)).await;
    let response = client
        .post("/backend/routes/car")
        .header(ContentType::JSON)
        .body(REQUEST)
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Ok);
    assert_eq!(
        response.headers().get_one("Cache-Control"),
        Some("no-store")
    );
    let route = response.into_json::<RouteResponse>().await.unwrap();
    assert_eq!(route.distance_meters, 230000.0);
    assert_eq!(route.duration_seconds, 9000.0);
    assert_eq!(
        route.geometry[0],
        Coordinates {
            latitude: 44.8,
            longitude: 20.4
        }
    );
    assert_eq!(route.provider, "OSRM");
    let request = captured.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(request.starts_with("GET /route/v1/driving/20.4,44.8;21.9,43.3?"));
    assert!(request.contains("geometries=geojson"));
}

#[rocket::async_test]
async fn invalid_input_returns_json_without_provider_request() {
    let client = client("http://127.0.0.1:1", Duration::from_millis(100)).await;
    for body in [
        REQUEST.replace("44.8", "94.8"),
        "{}".into(),
        "not json".into(),
        REQUEST.replace("43.3", "44.8").replace("21.9", "20.4"),
    ] {
        let response = client
            .post("/backend/routes/car")
            .header(ContentType::JSON)
            .body(body)
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::BadRequest);
        assert!(response.into_json::<RouteError>().await.is_some());
    }
}

#[rocket::async_test]
async fn provider_failures_are_classified() {
    let cases = [
        ("200 OK", r#"{"code":"NoRoute"}"#.into(), Status::NotFound),
        (
            "400 Bad Request",
            r#"{"code":"NoSegment"}"#.into(),
            Status::NotFound,
        ),
        (
            "503 Service Unavailable",
            "unavailable".into(),
            Status::ServiceUnavailable,
        ),
        ("302 Found", String::new(), Status::ServiceUnavailable),
        ("200 OK", "not json".into(), Status::BadGateway),
        (
            "200 OK",
            SUCCESS.replace("230000", "-1"),
            Status::BadGateway,
        ),
        (
            "200 OK",
            SUCCESS.replace("44.8", "94.8"),
            Status::BadGateway,
        ),
        (
            "200 OK",
            SUCCESS.replace("LineString", "Polygon"),
            Status::BadGateway,
        ),
        (
            "200 OK",
            SUCCESS.replace("[21.9,43.3]", "[20.4,44.8]"),
            Status::BadGateway,
        ),
        ("200 OK", " ".repeat(MAX_BODY_BYTES + 1), Status::BadGateway),
    ];
    for (status, body, expected) in cases {
        let (base, _) = provider(status, body, Duration::ZERO);
        let client = client(&base, Duration::from_secs(2)).await;
        let response = client
            .post("/backend/routes/car")
            .header(ContentType::JSON)
            .body(REQUEST)
            .dispatch()
            .await;
        assert_eq!(response.status(), expected);
        assert_eq!(
            response.headers().get_one("Cache-Control"),
            Some("no-store")
        );
        assert!(response.into_json::<RouteError>().await.is_some());
    }
}

#[rocket::async_test]
async fn slow_provider_times_out() {
    let (base, _) = provider("200 OK", SUCCESS.into(), Duration::from_millis(200));
    let client = client(&base, Duration::from_millis(20)).await;
    let response = client
        .post("/backend/routes/car")
        .header(ContentType::JSON)
        .body(REQUEST)
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::GatewayTimeout);
    assert_eq!(
        response.into_json::<RouteError>().await.unwrap().code,
        "routing_timeout"
    );
}

#[test]
fn rejects_unsafe_provider_configuration() {
    for base in [
        "file:///tmp/osrm",
        "http://user:password@localhost",
        "http://localhost?token=secret",
        "http://localhost#fragment",
    ] {
        assert!(CarRouter::new(base, Duration::from_secs(1)).is_err());
    }
}

#[rocket::async_test]
async fn unreachable_provider_is_unavailable() {
    // Reserve and release a port so no service is expected at the destination.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let client = client(&format!("http://{address}"), Duration::from_secs(1)).await;
    let response = client
        .post("/backend/routes/car")
        .header(ContentType::JSON)
        .body(REQUEST)
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::ServiceUnavailable);
    assert_eq!(
        response.into_json::<RouteError>().await.unwrap().code,
        "routing_unavailable"
    );
}

#[test]
fn openapi_registers_routing_schemas() {
    use utoipa::OpenApi;
    let document = crate::rocket_routes::weather_route::ApiDoc::openapi();
    let schemas = &document.components.as_ref().unwrap().schemas;
    for name in ["Coordinates", "RouteRequest", "RouteResponse", "RouteError"] {
        assert!(schemas.contains_key(name), "missing schema {name}");
    }
    assert!(document.paths.paths.contains_key("/backend/routes/car"));
}
