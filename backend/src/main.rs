use std::{env, sync::atomic::AtomicUsize};

use diesel::{Connection, PgConnection};
use repositories::api_logs_repository;
use rocket_oauth2::OAuth2;
use rocket_routes::{api_logs_route, weather_route::ApiDoc};
use rocket_sync_db_pools::database;
use utoipa::OpenApi;

use utoipa_swagger_ui::SwaggerUi;

use crate::{mock::fake_endpoint, repositories::claude_repository::ClaudeRepository};
#[macro_use]
extern crate rocket;

pub mod auth0_routes;
pub mod benchmark;
pub mod config_cors;
mod instance;
pub mod jwt;
mod lab;
mod lab_auth;
pub mod mock;
pub mod models;
pub mod redis_utility;
pub mod repositories;
pub mod rocket_routes;
mod schema;
pub mod swagger;
#[cfg(test)]
pub mod tests;
mod web_security;

#[database("postgres")]
pub struct DbConnection(PgConnection);

pub fn establish_connection() -> PgConnection {
    dotenv::dotenv().ok();
    let database_url = env::var("DATABSE_URL").expect("Database url must be set");
    PgConnection::establish(&database_url)
        .unwrap_or_else(|_| panic!("error connection to {}", database_url))
}
#[rocket::main]
async fn main() -> Result<(), rocket::Error> {
    let _city_name = String::from("Barcelona");
    dotenv::dotenv().ok();
    let security =
        web_security::WebSecurity::from_env().expect("Invalid browser security configuration");
    let cors = config_cors::cors::cors(&security).expect("Cannot create CORS");
    // Rocket request logs include callback query strings; do not log credentials.
    let figment = rocket::Config::figment()
        .merge(("log_level", "critical"))
        .merge(("oauth.auth0.redirect_uri", security.callback_url()))
        .merge((
            "oauth.auth0.auth_uri",
            format!("https://{}/authorize", security.auth0_domain),
        ))
        .merge((
            "oauth.auth0.token_uri",
            format!("https://{}/oauth/token", security.auth0_domain),
        ))
        .merge(("oauth.auth0.client_id", security.client_id.clone()))
        .merge((
            "oauth.auth0.client_secret",
            env::var("CLIENT_SECRET").expect("CLIENT_SECRET must be set at runtime"),
        ));
    let rocket = rocket::custom(figment)
        .manage(security)
        .attach(web_security::SecurityHeaders)
        .attach(cors)
        .attach(lab::LabHeaders)
        .manage(lab::state_from_env())
        .manage(rocket_routes::camping_forecast::ForecastResources::from_pool(redis_utility::utility::REDIS_POOL.clone()))
        .attach(OAuth2::<auth0_routes::auth0::Auth0>::fairing("auth0"))
        .attach(DbConnection::fairing())
        .attach(api_logs_repository::ApiLogger)
        .attach(instance::InstanceIdentity::from_env().expect("Invalid INSTANCE_ID"))
        .manage(mock::fake_endpoint::FakeWeatherState {
            calls: AtomicUsize::new(0),
        })
        .manage(ClaudeRepository::new())
        .mount(
            "/backend",
            routes![
                rocket_routes::weather_route::get_weather_api,
                rocket_routes::camping_route::options,
                rocket_routes::camping_route::search,
                rocket_routes::camping_forecast::forecast,
                lab::session,
                lab::create_run,
                lab::run_request,
                lab::events,
                api_logs_route::get_api_logs,
                jwt::jwt_routes::get_user_claim,
                jwt::jwt_routes::who_am_i,
                rocket_routes::claude_route::chat,
            ],
        )
        .mount(
            "/",
            SwaggerUi::new("/swagger-ui/<_..>").url("/api-docs/openapi.json", ApiDoc::openapi()),
        )
        .mount(
            "/",
            routes![
                fake_endpoint::get_fake_weather_data,
                fake_endpoint::get_number_of_calls,
                fake_endpoint::reset_state_counter,
                benchmark::openweather_benchmark::benchmark_weather
            ],
        )
        .mount(
            "/backend/auth0",
            routes![
                auth0_routes::auth0::login,
                auth0_routes::auth0::logout,
                auth0_routes::auth0::callback
            ],
        )
        .launch()
        .await?;

    println!("Starting rocket");
    for route in rocket.routes() {
        println!("{} {} {:?}", route.method, route.uri, route.name);
    }
    rocket.launch().await?;
    Ok(())
}
