use rocket::http::Method;
use rocket_cors::{AllowedHeaders, AllowedOrigins};
use std::error::Error;

pub fn cors(
    config: &crate::web_security::WebSecurity,
) -> Result<rocket_cors::Cors, Box<dyn Error>> {
    let allowed_origins = AllowedOrigins::some_exact(
        &config
            .allowed_origins
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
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
        allowed_headers: AllowedHeaders::some(&[
            "Authorization",
            "Accept",
            "Content-Type",
            "X-Lab-Request",
            "X-Weather-Request",
        ]),
        expose_headers: ["X-Backend-Instance".to_owned(), "Retry-After".to_owned()]
            .into_iter()
            .collect(),
        allow_credentials: true,
        ..Default::default()
    }
    .to_cors()?;

    Ok(cors)
}
