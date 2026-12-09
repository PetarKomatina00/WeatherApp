//! Browser-facing security policy. Claude-specific changes are intentionally deferred.
use reqwest::Url;
use rocket::{
    fairing::{Fairing, Info, Kind},
    http::{Cookie, CookieJar, SameSite, Status},
    request::{FromRequest, Outcome},
    time::{Duration, OffsetDateTime},
    Request, Response,
};

pub struct WebSecurity {
    pub secure_cookies: bool,
    pub audience: String,
    pub client_id: String,
    pub auth0_domain: String,
    pub frontend_url: String,
    backend_url: String,
    pub allowed_origins: Vec<String>,
    logout_url: String,
}
impl WebSecurity {
    pub fn new(
        production: bool,
        frontend: &str,
        backend: &str,
        domain: &str,
        client_id: &str,
        audience: &str,
        extra_origins: &[&str],
    ) -> Result<Self, String> {
        let parse = |value: &str| -> Result<Url, String> {
            let url = Url::parse(value).map_err(|_| "Invalid public URL")?;
            if !matches!(url.scheme(), "http" | "https")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(
                    "Public URLs must be HTTP(S), without credentials, query or fragment".into(),
                );
            }
            if production && url.scheme() != "https" {
                return Err("Production public URLs must use HTTPS".into());
            }
            if !production
                && url.scheme() == "http"
                && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            {
                return Err("Development HTTP is restricted to loopback hosts".into());
            }
            Ok(url)
        };
        if audience.trim().is_empty() {
            return Err("Audience must not be empty".into());
        }
        let frontend = parse(frontend)?;
        let backend = parse(backend)?;
        let mut allowed_origins = vec![
            frontend.origin().ascii_serialization(),
            backend.origin().ascii_serialization(),
        ];
        // Native development can be opened through either loopback hostname.
        // Keep ports exact and never add HTTP aliases to production.
        if !production {
            for url in [&frontend, &backend] {
                if matches!(url.host_str(), Some("localhost" | "127.0.0.1")) {
                    for host in ["localhost", "127.0.0.1"] {
                        let mut alias = url.clone();
                        alias
                            .set_host(Some(host))
                            .map_err(|_| "Invalid loopback host")?;
                        allowed_origins.push(alias.origin().ascii_serialization());
                    }
                }
            }
        }
        for origin in extra_origins {
            let url = parse(origin)?;
            if url.path() != "/" {
                return Err("Allowed origins cannot contain a path".into());
            }
            allowed_origins.push(url.origin().ascii_serialization());
        }
        allowed_origins.sort();
        allowed_origins.dedup();
        let mut logout = Url::parse(&format!("https://{domain}/v2/logout"))
            .map_err(|_| "Invalid Auth0 domain")?;
        if logout.host_str() != Some(domain)
            || !logout.username().is_empty()
            || logout.password().is_some()
            || domain.contains('/')
            || client_id.trim().is_empty()
        {
            return Err("Invalid Auth0 logout configuration".into());
        }
        logout
            .query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("returnTo", frontend.as_str());
        Ok(Self {
            secure_cookies: production || backend.scheme() == "https",
            audience: audience.into(),
            client_id: client_id.into(),
            auth0_domain: domain.into(),
            frontend_url: frontend.to_string(),
            backend_url: backend.as_str().trim_end_matches('/').into(),
            allowed_origins,
            logout_url: logout.to_string(),
        })
    }
    pub fn from_env() -> Result<Self, String> {
        let production = match std::env::var("SECURITY_MODE").as_deref() {
            Ok("development") => false,
            Ok("production") | Err(_) => true,
            _ => return Err("SECURITY_MODE must be development or production".into()),
        };
        let frontend = std::env::var("PUBLIC_FRONTEND_URL")
            .or_else(|_| std::env::var("FRONTEND_URL"))
            .map_err(|_| "Set PUBLIC_FRONTEND_URL")?;
        let backend = std::env::var("PUBLIC_BACKEND_URL")
            .map_err(|_| "Set PUBLIC_BACKEND_URL including /backend")?;
        let domain = std::env::var("AUTH0_DOMAIN").map_err(|_| "Set AUTH0_DOMAIN")?;
        let client_id = std::env::var("CLIENT_ID").map_err(|_| "Set CLIENT_ID")?;
        let audience = std::env::var("AUDIENCE").map_err(|_| "Set AUDIENCE")?;
        let origins = std::env::var("CORS_ALLOWED_ORIGINS").unwrap_or_default();
        let origins: Vec<_> = origins
            .split(',')
            .map(str::trim)
            .filter(|o| !o.is_empty())
            .collect();
        Self::new(
            production, &frontend, &backend, &domain, &client_id, &audience, &origins,
        )
    }
    pub fn callback_url(&self) -> String {
        format!("{}/auth0/callback", self.backend_url)
    }
    pub fn logout_url(&self) -> &str {
        &self.logout_url
    }
    pub fn set_cookie(&self, jar: &CookieJar<'_>, name: &'static str, value: String, seconds: i64) {
        let age = Duration::seconds(seconds.clamp(1, 86400));
        jar.add_private(
            Cookie::build((name, value))
                .path("/")
                .secure(self.secure_cookies)
                .http_only(true)
                .same_site(SameSite::Lax)
                .max_age(age)
                .expires(OffsetDateTime::now_utc() + age)
                .build(),
        );
    }
    pub fn clear_session(&self, jar: &CookieJar<'_>) {
        jar.remove_private(
            Cookie::build(("access_token", ""))
                .path("/")
                .secure(self.secure_cookies)
                .http_only(true)
                .same_site(SameSite::Lax)
                .build(),
        );
    }
    fn trusted_source(&self, request: &Request<'_>) -> bool {
        // A present but untrusted Origin must never fall back to Referer.
        if let Some(origin) = request.headers().get_one("Origin") {
            return self.allowed_origins.iter().any(|allowed| allowed == origin);
        }
        request
            .headers()
            .get_one("Referer")
            .and_then(|r| Url::parse(r).ok())
            .is_some_and(|url| {
                self.allowed_origins
                    .contains(&url.origin().ascii_serialization())
            })
    }
}

/// Custom header + exact origin allowlist; no wildcard credentialed CORS.
pub struct BrowserWrite;
#[rocket::async_trait]
impl<'r> FromRequest<'r> for BrowserWrite {
    type Error = ();
    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, ()> {
        let Some(config) = request.rocket().state::<WebSecurity>() else {
            return Outcome::Error((Status::ServiceUnavailable, ()));
        };
        let custom = request.headers().get_one("X-Weather-Request") == Some("1")
            || request.headers().get_one("X-Lab-Request") == Some("1");
        if custom && config.trusted_source(request) {
            Outcome::Success(Self)
        } else {
            Outcome::Error((Status::Forbidden, ()))
        }
    }
}

pub struct SecurityHeaders;
#[rocket::async_trait]
impl Fairing for SecurityHeaders {
    fn info(&self) -> Info {
        Info {
            name: "Private browser authentication responses",
            kind: Kind::Response,
        }
    }
    async fn on_response<'r>(&self, request: &'r Request<'_>, response: &mut Response<'r>) {
        let path = request.uri().path().as_str();
        if path.starts_with("/backend/auth0/")
            || matches!(
                path,
                "/backend/whoami" | "/backend/get/user/claim" | "/backend/api/logs" | "/backend/camping/forecast" | "/backend/camping/search"
            )
        {
            response.set_raw_header("Cache-Control", "private, no-store");
            response.set_raw_header("Referrer-Policy", "no-referrer");
            response.set_raw_header("X-Content-Type-Options", "nosniff");
        }
    }
}
