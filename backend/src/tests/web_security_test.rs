//! OAuth adapter is simulated; real Rocket guards, cookies and CORS are exercised.
use crate::{
    auth0_routes::auth0::{self, Auth0},
    config_cors::cors,
    web_security::{BrowserWrite, SecurityHeaders, WebSecurity},
};
use rocket::{
    http::{uri::Absolute, Header, Method, Status},
    local::asynchronous::Client,
};
use rocket_oauth2::{
    Adapter, Error, OAuth2, OAuthConfig, StaticProvider, TokenRequest, TokenResponse,
};
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

struct Provider(Arc<AtomicUsize>);
#[rocket::async_trait]
impl Adapter for Provider {
    fn authorization_uri(
        &self,
        _: &OAuthConfig,
        state: &str,
        _: &[&str],
        _: &[(&str, &str)],
    ) -> Result<Absolute<'static>, Error> {
        Ok(
            Absolute::parse_owned(format!("https://tenant.auth0.com/authorize?state={state}"))
                .unwrap(),
        )
    }
    async fn exchange_code(
        &self,
        _: &OAuthConfig,
        _: TokenRequest,
    ) -> Result<TokenResponse<()>, Error> {
        self.0.fetch_add(1, Ordering::SeqCst);
        TokenResponse::try_from(
            json!({"access_token":"test-access-token-never-real","token_type":"Bearer","expires_in":120}),
        )
    }
}
#[rocket::post("/write")]
fn write(_write: BrowserWrite) -> Status {
    Status::NoContent
}
#[rocket::post("/lab-write")]
fn lab_write(_write: crate::lab::LabWrite) -> Status {
    Status::NoContent
}

fn config(production: bool) -> WebSecurity {
    let (front, back) = if production {
        ("https://app.example.com", "https://api.example.com/backend")
    } else {
        ("http://127.0.0.1:8001", "http://127.0.0.1:8000/backend")
    };
    WebSecurity::new(
        production,
        front,
        back,
        "tenant.auth0.com",
        "fixture-client",
        "rust-weather-api",
        &[],
    )
    .unwrap()
}
async fn client(production: bool) -> (Client, Arc<AtomicUsize>) {
    let security = config(production);
    let oauth = OAuthConfig::new(
        StaticProvider::GitHub,
        "fixture-client".into(),
        "fixture-secret".into(),
        Some(security.callback_url()),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let cors = cors::cors(&security).unwrap();
    let client = Client::tracked(
        rocket::build()
            .configure(rocket::Config::figment().merge(("log_level", "critical")))
            .manage(security)
            .attach(SecurityHeaders)
            .attach(cors)
            .attach(OAuth2::<Auth0>::custom(Provider(calls.clone()), oauth))
            .mount(
                "/backend/auth0",
                rocket::routes![auth0::login, auth0::callback, auth0::logout],
            )
            .mount("/", rocket::routes![write, lab_write]),
    )
    .await
    .unwrap();
    (client, calls)
}
async fn begin(client: &Client) -> String {
    let response = client.get("/backend/auth0/login").dispatch().await;
    assert_eq!(response.status(), Status::SeeOther);
    assert_eq!(
        response.headers().get_one("Cache-Control"),
        Some("private, no-store")
    );
    let url = reqwest::Url::parse(response.headers().get_one("Location").unwrap()).unwrap();
    url.query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned()
}
#[test]
fn production_configuration_rejects_http_credentials_and_untrusted_origins() {
    assert!(WebSecurity::new(
        true,
        "http://app.example.com",
        "https://api.example.com/backend",
        "tenant.auth0.com",
        "id",
        "rust-weather-api",
        &[]
    )
    .is_err());
    assert!(WebSecurity::new(
        true,
        "https://app.example.com",
        "http://api.example.com/backend",
        "tenant.auth0.com",
        "id",
        "rust-weather-api",
        &[]
    )
    .is_err());
    assert!(WebSecurity::new(
        true,
        "https://user:pass@app.example.com",
        "https://api.example.com/backend",
        "tenant.auth0.com",
        "id",
        "rust-weather-api",
        &[]
    )
    .is_err());
    assert!(WebSecurity::new(
        true,
        "https://app.example.com",
        "https://api.example.com/backend",
        "tenant.auth0.com",
        "id",
        "rust-weather-api",
        &["*"]
    )
    .is_err());
    assert!(WebSecurity::new(
        false,
        "http://app.example.com",
        "http://api.example.com/backend",
        "tenant.auth0.com",
        "id",
        "rust-weather-api",
        &[]
    )
    .is_err());
    assert_eq!(
        config(true).callback_url(),
        "https://api.example.com/backend/auth0/callback"
    );
}
#[rocket::async_test]
async fn oauth_callback_sets_encrypted_bounded_cookie_and_local_http_remains_supported() {
    for production in [false, true] {
        let (client, calls) = client(production).await;
        let state = begin(&client).await;
        let state_cookie = client.cookies().get_private("rocket_oauth2_state").unwrap();
        assert_eq!(state_cookie.secure().unwrap_or(false), production);
        assert_eq!(state_cookie.http_only(), Some(true));
        let response = client
            .get(format!(
                "/backend/auth0/callback?code=fixture-code&state={state}"
            ))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::SeeOther);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(client
            .cookies()
            .get_private("rocket_oauth2_state")
            .is_none());
        assert_eq!(
            client
                .get(format!(
                    "/backend/auth0/callback?code=fixture-code&state={state}"
                ))
                .dispatch()
                .await
                .status(),
            Status::BadRequest
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "OAuth state cannot be replayed"
        );
        let cookie = client.cookies().get_private("access_token").unwrap();
        assert_eq!(cookie.http_only(), Some(true));
        assert_eq!(cookie.secure().unwrap_or(false), production);
        assert_eq!(cookie.path(), Some("/"));
        assert_eq!(cookie.same_site(), Some(rocket::http::SameSite::Lax));
        assert_eq!(cookie.max_age().unwrap().whole_seconds(), 120);
        assert!(client.cookies().get("test_cookie").is_none());
        assert_ne!(
            client.cookies().get("access_token").unwrap().value(),
            "test-access-token-never-real"
        );
        assert_eq!(
            response.headers().get_one("Location"),
            Some(if production {
                "https://app.example.com/"
            } else {
                "http://127.0.0.1:8001/"
            })
        );
        assert_eq!(
            response.headers().get_one("Referrer-Policy"),
            Some("no-referrer")
        );
    }
}
#[rocket::async_test]
async fn missing_or_wrong_oauth_state_does_not_exchange_code_or_create_session() {
    let (client, calls) = client(false).await;
    assert_eq!(
        client
            .get("/backend/auth0/callback?code=fixture&state=wrong")
            .dispatch()
            .await
            .status(),
        Status::BadRequest
    );
    begin(&client).await;
    assert_eq!(
        client
            .get("/backend/auth0/callback?code=fixture&state=wrong")
            .dispatch()
            .await
            .status(),
        Status::BadRequest
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(client.cookies().get_private("access_token").is_none());
}
#[rocket::async_test]
async fn logout_requires_post_and_trusted_origin_then_removes_the_cookie() {
    let (client, _) = client(false).await;
    let state = begin(&client).await;
    client
        .get(format!(
            "/backend/auth0/callback?code=fixture&state={state}"
        ))
        .dispatch()
        .await;
    assert_eq!(
        client
            .get("/backend/auth0/logout")
            .dispatch()
            .await
            .status(),
        Status::NotFound
    );
    assert!(client.cookies().get_private("access_token").is_some());
    for origin in [None, Some("https://attacker.invalid"), Some("null")] {
        let mut request = client
            .post("/backend/auth0/logout")
            .header(Header::new("X-Weather-Request", "1"));
        if let Some(origin) = origin {
            request = request.header(Header::new("Origin", origin));
        }
        assert_eq!(request.dispatch().await.status(), Status::Forbidden);
        assert!(client.cookies().get_private("access_token").is_some());
    }
    let response = client
        .post("/backend/auth0/logout")
        .header(Header::new("Origin", "http://127.0.0.1:8001"))
        .header(Header::new("X-Weather-Request", "1"))
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Ok);
    let body = response.into_json::<serde_json::Value>().await.unwrap();
    let url = reqwest::Url::parse(body["redirect_url"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("tenant.auth0.com"));
    assert!(url
        .query_pairs()
        .any(|(k, v)| k == "returnTo" && v == "http://127.0.0.1:8001/"));
    assert!(client.cookies().get_private("access_token").is_none());
    assert_eq!(
        client
            .get("/backend/auth0/api/token")
            .dispatch()
            .await
            .status(),
        Status::NotFound
    );
}
#[rocket::async_test]
async fn writes_require_custom_header_and_exact_origin_or_trusted_referer() {
    let (client, _) = client(false).await;
    for origin in [
        "null",
        "http://localhost.attacker.invalid:8001",
        "https://attacker.invalid",
    ] {
        assert_eq!(
            client
                .post("/write")
                .header(Header::new("Origin", origin))
                .header(Header::new("X-Weather-Request", "1"))
                .dispatch()
                .await
                .status(),
            Status::Forbidden
        );
    }
    assert_eq!(
        client
            .post("/write")
            .header(Header::new("Origin", "http://127.0.0.1:8001"))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );
    assert_eq!(
        client
            .post("/write")
            .header(Header::new("Origin", "http://127.0.0.1:8001"))
            .header(Header::new("X-Lab-Request", "1"))
            .dispatch()
            .await
            .status(),
        Status::NoContent
    );
    assert_eq!(
        client
            .post("/write")
            .header(Header::new("Referer", "http://127.0.0.1:8001/lab"))
            .header(Header::new("X-Weather-Request", "1"))
            .dispatch()
            .await
            .status(),
        Status::NoContent
    );
    assert_eq!(
        client
            .post("/write")
            .header(Header::new("Origin", "null"))
            .header(Header::new("Referer", "http://127.0.0.1:8001/"))
            .header(Header::new("X-Weather-Request", "1"))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );
}
#[rocket::async_test]
async fn cors_allows_only_configured_origins_and_write_headers() {
    let (client, _) = client(false).await;
    let response = client
        .req(Method::Options, "/write")
        .header(Header::new("Origin", "http://127.0.0.1:8001"))
        .header(Header::new("Access-Control-Request-Method", "POST"))
        .header(Header::new(
            "Access-Control-Request-Headers",
            "X-Weather-Request",
        ))
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::NoContent);
    assert_eq!(
        response.headers().get_one("Access-Control-Allow-Origin"),
        Some("http://127.0.0.1:8001")
    );
    assert_eq!(
        response
            .headers()
            .get_one("Access-Control-Allow-Credentials"),
        Some("true")
    );
    let response = client
        .req(Method::Options, "/write")
        .header(Header::new("Origin", "https://attacker.invalid"))
        .header(Header::new("Access-Control-Request-Method", "POST"))
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Forbidden);
}

#[rocket::async_test]
async fn actual_lab_write_guard_checks_origin_and_custom_header() {
    let (client, _) = client(false).await;
    assert_eq!(
        client
            .post("/lab-write")
            .header(Header::new("X-Lab-Request", "1"))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );
    assert_eq!(
        client
            .post("/lab-write")
            .header(Header::new("X-Lab-Request", "1"))
            .header(Header::new("Origin", "http://127.0.0.1:8001"))
            .dispatch()
            .await
            .status(),
        Status::NoContent
    );
}

#[rocket::async_test]
async fn native_development_accepts_localhost_alias_only_on_configured_ports() {
    let (client, _) = client(false).await;
    for origin in ["http://localhost:8001", "http://127.0.0.1:8001"] {
        let response = client
            .post("/write")
            .header(Header::new("Origin", origin))
            .header(Header::new("X-Weather-Request", "1"))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::NoContent);
        assert_eq!(
            response.headers().get_one("Access-Control-Allow-Origin"),
            Some(origin)
        );
    }
    assert_eq!(
        client
            .post("/write")
            .header(Header::new("Origin", "http://localhost:9001"))
            .header(Header::new("X-Weather-Request", "1"))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );
    assert!(!config(true)
        .allowed_origins
        .iter()
        .any(|origin| origin.contains("localhost")));
}
