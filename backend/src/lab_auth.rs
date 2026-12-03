//! Authentication for private lab endpoints, independent of legacy test bypasses.
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use rocket::{
    http::Status,
    request::{FromRequest, Outcome, Request},
};
use serde::Deserialize;
use tokio::sync::Mutex;

pub struct LabUser(pub String);

#[derive(Deserialize)]
struct LabClaims {
    sub: String,
    exp: u64,
}

struct CachedKeys {
    domain: String,
    fetched: Instant,
    keys: JwkSet,
}

static KEYS: Mutex<Option<CachedKeys>> = Mutex::const_new(None);
static CLIENT: OnceLock<Result<reqwest::Client, ()>> = OnceLock::new();

fn configuration() -> Result<(String, String), Status> {
    let domain = std::env::var("AUTH0_DOMAIN").map_err(|_| Status::ServiceUnavailable)?;
    let audience = std::env::var("AUDIENCE").map_err(|_| Status::ServiceUnavailable)?;
    if !valid_domain(&domain) || audience.trim().is_empty() {
        return Err(Status::ServiceUnavailable);
    }
    Ok((domain, audience))
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= 253
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

async fn key_for(domain: &str, kid: &str) -> Result<DecodingKey, Status> {
    // Serialize refreshes so a burst of lab requests makes one bounded JWKS fetch.
    let mut cache = KEYS.lock().await;
    let fresh = cache.as_ref().is_some_and(|entry| {
        entry.domain == domain && entry.fetched.elapsed() < Duration::from_secs(300)
    });
    if !fresh {
        let client = CLIENT
            .get_or_init(|| {
                reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(2))
                    .timeout(Duration::from_secs(5))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .map_err(|_| ())
            })
            .as_ref()
            .map_err(|_| Status::ServiceUnavailable)?;
        let mut response = client
            .get(format!("https://{domain}/.well-known/jwks.json"))
            .send()
            .await
            .map_err(|_| Status::ServiceUnavailable)?;
        if !response.status().is_success() {
            return Err(Status::ServiceUnavailable);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Status::ServiceUnavailable)?
        {
            if bytes.len() + chunk.len() > 65_536 {
                return Err(Status::ServiceUnavailable);
            }
            bytes.extend_from_slice(&chunk);
        }
        let keys = serde_json::from_slice(&bytes).map_err(|_| Status::ServiceUnavailable)?;
        *cache = Some(CachedKeys {
            domain: domain.to_owned(),
            fetched: Instant::now(),
            keys,
        });
    }
    let key = cache
        .as_ref()
        .and_then(|entry| entry.keys.find(kid))
        .ok_or(Status::Unauthorized)?;
    DecodingKey::from_jwk(key).map_err(|_| Status::Unauthorized)
}

async fn validate(token: &str) -> Result<String, Status> {
    let header = decode_header(token).map_err(|_| Status::Unauthorized)?;
    if header.alg != Algorithm::RS256 {
        return Err(Status::Unauthorized);
    }
    let kid = header
        .kid
        .filter(|kid| !kid.is_empty() && kid.len() <= 256)
        .ok_or(Status::Unauthorized)?;
    let (domain, audience) = configuration()?;
    let key = key_for(&domain, &kid).await?;
    validate_with_key(token, &key, &domain, &audience)
}

fn validate_with_key(
    token: &str,
    key: &DecodingKey,
    domain: &str,
    audience: &str,
) -> Result<String, Status> {
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[audience]);
    validation.set_issuer(&[format!("https://{domain}/")]);
    validation.set_required_spec_claims(&["exp", "sub", "iss", "aud"]);
    validation.leeway = 0;
    let claims = decode::<LabClaims>(token, key, &validation)
        .map_err(|_| Status::Unauthorized)?
        .claims;
    if claims.sub.trim().is_empty() || claims.exp == 0 {
        return Err(Status::Unauthorized);
    }
    Ok(claims.sub)
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for LabUser {
    type Error = ();

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let Some(cookie) = request.cookies().get_private("access_token") else {
            return Outcome::Error((Status::Unauthorized, ()));
        };
        // Include time waiting for the shared JWKS refresh lock in the deadline.
        match tokio::time::timeout(Duration::from_secs(6), validate(cookie.value())).await {
            Ok(Ok(subject)) => Outcome::Success(Self(subject)),
            Ok(Err(status)) => Outcome::Error((status, ())),
            Err(_) => Outcome::Error((Status::ServiceUnavailable, ())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rocket::{
        http::{Cookie, Header},
        local::asynchronous::Client,
    };

    #[rocket::get("/private")]
    fn private(_user: LabUser) -> &'static str {
        "private"
    }

    #[rocket::get("/malformed")]
    fn malformed(cookies: &rocket::http::CookieJar<'_>) {
        cookies.add_private(Cookie::new("access_token", "not-a-jwt"));
    }

    #[rocket::async_test]
    async fn private_lab_rejects_anonymous_legacy_bypass_and_malformed_cookie() {
        let client =
            Client::tracked(rocket::build().mount("/", rocket::routes![private, malformed]))
                .await
                .unwrap();
        assert_eq!(
            client.get("/private").dispatch().await.status(),
            Status::Unauthorized
        );
        assert_eq!(
            client
                .get("/private")
                .header(Header::new("Authorization", "Bearer secret-token"))
                .dispatch()
                .await
                .status(),
            Status::Unauthorized
        );
        client.get("/malformed").dispatch().await;
        assert_eq!(
            client.get("/private").dispatch().await.status(),
            Status::Unauthorized
        );
    }

    // These committed keys are public fixtures, never application credentials.
    const PRIVATE_KEY: &[u8] = include_bytes!("tests/fixtures/lab_test_private.pem");
    const PUBLIC_KEY: &[u8] = include_bytes!("tests/fixtures/lab_test_public.pem");

    fn signed_token(issuer: &str, audience: &str, expires: u64) -> String {
        let claims = serde_json::json!({
            "sub": "auth0|test-lab-user", "exp": expires,
            "iss": issuer, "aud": audience
        });
        let mut header = jsonwebtoken::Header::new(Algorithm::RS256);
        header.kid = Some("public-test-fixture".to_owned());
        jsonwebtoken::encode(
            &header,
            &claims,
            &jsonwebtoken::EncodingKey::from_rsa_pem(PRIVATE_KEY).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn validates_signed_subject_and_rejects_expiry_wrong_issuer_audience_and_forgery() {
        let key = DecodingKey::from_rsa_pem(PUBLIC_KEY).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let token = signed_token("https://tenant.auth0.com/", "lab-api", now + 300);
        assert_eq!(
            validate_with_key(&token, &key, "tenant.auth0.com", "lab-api").unwrap(),
            "auth0|test-lab-user"
        );
        for invalid in [
            signed_token("https://tenant.auth0.com/", "lab-api", now - 1),
            signed_token("https://other.auth0.com/", "lab-api", now + 300),
            signed_token("https://tenant.auth0.com/", "different-api", now + 300),
        ] {
            assert_eq!(
                validate_with_key(&invalid, &key, "tenant.auth0.com", "lab-api"),
                Err(Status::Unauthorized)
            );
        }
        // Modify an early signature character (not padding bits) while retaining valid JWT syntax.
        let mut forged = token.into_bytes();
        let signature_start = forged.iter().rposition(|byte| *byte == b'.').unwrap() + 1;
        forged[signature_start] = if forged[signature_start] == b'A' {
            b'B'
        } else {
            b'A'
        };
        let forged = String::from_utf8(forged).unwrap();
        assert_eq!(
            validate_with_key(&forged, &key, "tenant.auth0.com", "lab-api"),
            Err(Status::Unauthorized)
        );
    }

    #[test]
    fn only_bare_configured_tenant_hosts_are_allowed() {
        assert!(valid_domain("tenant.eu.auth0.com"));
        for invalid in [
            "",
            "localhost",
            "https://tenant.auth0.com",
            "tenant.auth0.com/path",
            "user@tenant.auth0.com",
            "tenant.auth0.com:443",
            "tenant.auth0.com?x",
            "-tenant.auth0.com",
        ] {
            assert!(!valid_domain(invalid));
        }
    }
}
