use rocket::{http::Status, response::status, serde::json::Json};
use serde::Deserialize;
use std::env;
//use crate::models::weather::WeatherData;
use shared::WeatherData;
use utoipa::OpenApi;

use crate::{models::UserInfo, repositories::weather_repository::WeatherRepository};
// use crate::models::weather::WeatherData;

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
struct TokenResponse {
    access_token: String,
    token_type: String,
    expires_in: i32,
}

#[utoipa::path(
    get,
    path = "/fetch/{city}",
    responses(
        (status = 200, description = "WeatherData found successfully", body = WeatherData),
        (status = 400, description = "Invalid city"),
        (status = 503, description = "Weather or cache temporarily unavailable"),
        (status = 504, description = "Weather request timed out")
    ),
    params(
        ("city" = String, Path, description = "Enter city to call API"),
    ),
    tag = "Get Operation"
)]
#[get("/fetch/<city>")]
pub async fn get_weather_api(
    city: String,
) -> Result<Json<WeatherData>, status::Custom<Json<serde_json::Value>>> {
    WeatherRepository::get_city_weather_by_name(&city)
        .await
        .map(Json)
        .map_err(|error| {
            let (status, code) = match error.as_str() {
                "City must not be empty" => (Status::BadRequest, "invalid_city"),
                "Weather request timed out" | "Weather provider timed out" => {
                    (Status::GatewayTimeout, "weather_timeout")
                }
                _ => (Status::ServiceUnavailable, "weather_unavailable"),
            };
            status::Custom(status, Json(serde_json::json!({"code": code})))
        })
}

pub async fn fetch_access_token() -> Result<(), String> {
    dotenv::dotenv().ok();

    let client_id = env::var("CLIENT_ID").expect("Cannot get client id");
    let client_secret = env::var("CLIENT_SECRET").expect("Cannot get client secret");
    let audience = env::var("AUDIENCE").expect("Cannot get audience");

    let client = reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .expect("Could not create client to send HTTP");

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "Accept",
        "application/x-www-form-urlencoded"
            .parse()
            .expect("Could not parse http"),
    );

    let request = client
        .request(
            reqwest::Method::POST,
            "https://dev-kr7vi67c2vo4vs3w.eu.auth0.com/oauth/token",
        )
        .header("content-type", "application/x-www-form-urlencoded")
        .query(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("audience", audience),
        ]);
    let response = request.send().await.expect("Could not send HTTP");

    println!("Response : {:?}", response);

    let body = response
        .json::<TokenResponse>()
        .await
        .expect("Cannot convert");
    println!("Body : {:?}", body);
    Ok(())
}

pub async fn fetch_auth0_userinfo(access_token: &str) -> Result<UserInfo, String> {
    let client = reqwest::Client::builder()
        .build()
        .expect("Could not create client to send HTTP");

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "Accept",
        "application/json".parse().expect("Could not parse http"),
    );

    println!("Headers: {:?}", headers);

    let request = client
        .request(
            reqwest::Method::GET,
            "https://dev-kr7vi67c2vo4vs3w.eu.auth0.com/userinfo",
        )
        .bearer_auth(access_token);
    let response = request.send().await.expect("Could not send HTTP");

    println!("Response : {:?}", response);
    let body = response
        .json::<UserInfo>()
        .await
        .expect("Could get BODY from response");

    println!("Body is: {:?}", body);
    Ok(body)
}

#[derive(OpenApi)]
#[openapi(
    paths(
        get_weather_api,
        crate::rocket_routes::routing_route::car_route
    ),
    components(
        schemas(WeatherData, shared::routing::Coordinates, shared::routing::RouteRequest,
            shared::routing::RouteResponse, shared::routing::RouteError)
    ),
    tags(
        (name = "Petar Komatina", description = "Endpoints for fetchin data")
    )
)]
pub struct ApiDoc;
