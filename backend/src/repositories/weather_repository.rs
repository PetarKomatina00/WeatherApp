use std::{env, time::Duration};

use crate::redis_utility::{distributed_weather::get_or_fetch_weather, utility::REDIS_POOL};
use shared::WeatherData;

lazy_static::lazy_static! {
    static ref WEATHER_CLIENT: reqwest::Client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build().expect("Failed to build weather HTTP client");
}

pub struct WeatherRepository;

impl WeatherRepository {
    pub async fn get_city_weather_by_name(city: &str) -> Result<WeatherData, String> {
        get_or_fetch_weather(&REDIS_POOL, city, || Self::fetch_data_weather_api(city)).await
    }

    pub async fn fetch_data_weather_api(city: &str) -> Result<WeatherData, String> {
        dotenv::dotenv().ok();
        let api_key = env::var("WEATHER_API_KEY")
            .map_err(|_| "Weather provider is not configured".to_owned())?;
        let endpoint = env::var("WEATHER_API_URL")
            .unwrap_or_else(|_| "https://api.openweathermap.org/data/2.5/weather".into());
        Self::fetch_from_url(&WEATHER_CLIENT, &endpoint, &api_key, city).await
    }

    /// Explicit dependencies let tests use a counted local HTTP provider.
    /// Errors deliberately exclude request URLs, API keys, and provider bodies.
    pub(crate) async fn fetch_from_url(
        client: &reqwest::Client,
        endpoint: &str,
        api_key: &str,
        city: &str,
    ) -> Result<WeatherData, String> {
        let endpoint = reqwest::Url::parse(endpoint)
            .map_err(|_| "Invalid weather provider configuration".to_owned())?;
        if !matches!(endpoint.scheme(), "http" | "https")
            || endpoint.host_str().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err("Invalid weather provider configuration".into());
        }
        let city = city.trim().to_ascii_lowercase();
        let mut response = client
            .get(endpoint)
            .query(&[
                ("q", city.as_str()),
                ("appid", api_key),
                ("units", "metric"),
            ])
            .send()
            .await
            .map_err(|_| "Weather provider unavailable".to_owned())?;
        if response.status() != reqwest::StatusCode::OK {
            return Err("Weather provider rejected request".into());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Weather provider response failed".to_owned())?
        {
            if body.len() + chunk.len() > 64 * 1024 {
                return Err("Weather provider response too large".into());
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| "Invalid weather provider response".into())
    }
}
