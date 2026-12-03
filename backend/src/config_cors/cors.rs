use rocket::http::Method;
use rocket_cors::{AllowedHeaders, AllowedOrigins};
use std::error::Error;

pub fn cors() -> Result<rocket_cors::Cors, Box<dyn Error>> {
    dotenv::dotenv().ok();
    //let host_url = env::var("FRONTEND_URL").expect("Cannot get HOST URL");
    let allowed_origins = AllowedOrigins::some_exact(&[
        "http://127.0.0.1:8001",
        "http://localhost:8001",
        "https://127.0.0.1:8001",
        "https://localhost:8001",
        "http://weatherapp.test",
        "https://weatherapp.test",
    ]);
    let cors: rocket_cors::Cors = rocket_cors::CorsOptions {
        allowed_origins,
        allowed_methods: vec![
            Method::Get,
            Method::Post,
            Method::Put,
            Method::Delete,
            Method::Options,
        ]
        .into_iter()
        .map(From::from)
        .collect(),
        allowed_headers: AllowedHeaders::some(&["Authorization", "Accept", "Content-Type", "X-Lab-Request"]),
        expose_headers: ["X-Backend-Instance".to_owned()].into_iter().collect(),
        allow_credentials: true,
        ..Default::default()
    }
    .to_cors()?;

    Ok(cors)
}
