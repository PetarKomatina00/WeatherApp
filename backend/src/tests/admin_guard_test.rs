//! Local HTTP guard tests use real RSA signatures and replace only JWKS lookup.
use crate::{
    jwt::{
        jwt_guards::{AdminGuard, User, VerifiedUser},
        jwt_utility::validate_token_with_key,
    },
    rocket_routes::api_logs_route::get_api_logs,
    DbConnection,
};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header};
use rocket::{
    fairing::{Fairing, Info, Kind},
    http::{Cookie, CookieJar, Header as HttpHeader, Status},
    local::asynchronous::Client,
    Data, Request, State,
};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

const PRIVATE: &[u8] = include_bytes!("fixtures/lab_test_private.pem");
const PUBLIC: &[u8] = include_bytes!("fixtures/lab_test_public.pem");
const DOMAIN: &str = "tenant.auth0.com";
const AUDIENCE: &str = "rust-weather-api";

fn payload(roles: Value) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    json!({"sub":"auth0|admin-test", "iss":format!("https://{DOMAIN}/"), "aud":[AUDIENCE], "exp":now+300, "iat":now,
        "https://rust-weather-api.com/roles":roles})
}
fn sign(claims: &Value) -> String {
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("public-test-fixture".into());
    jsonwebtoken::encode(
        &header,
        claims,
        &EncodingKey::from_rsa_pem(PRIVATE).unwrap(),
    )
    .unwrap()
}
struct FixtureJwks;
#[rocket::async_trait]
impl Fairing for FixtureJwks {
    fn info(&self) -> Info {
        Info {
            name: "Local RSA verification instead of Auth0 JWKS HTTP",
            kind: Kind::Request,
        }
    }
    async fn on_request(&self, request: &mut Request<'_>, _: &mut Data<'_>) {
        if let Some(cookie) = request.cookies().get_private("access_token") {
            let result = validate_token_with_key(
                cookie.value(),
                &DecodingKey::from_rsa_pem(PUBLIC).unwrap(),
                DOMAIN,
                AUDIENCE,
            )
            .map_err(|_| Status::Unauthorized);
            request.local_cache(|| VerifiedUser(result));
        }
    }
}
#[rocket::get("/session")]
fn session(jar: &CookieJar<'_>, token: &State<String>) {
    jar.add_private(Cookie::new("access_token", token.inner().clone()));
}
#[rocket::get("/admin")]
fn admin(_admin: AdminGuard) -> &'static str {
    "admin"
}
#[rocket::get("/user")]
fn user(_user: User) -> &'static str {
    "user"
}
async fn fixture_client(token: String) -> Client {
    let pool = deadpool_redis::Config::from_url("redis://127.0.0.1:1")
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .unwrap();
    Client::tracked(
        rocket::build()
            .manage(token)
            .manage(crate::lab::LabState::new(pool, "test-instance".into()))
            .attach(FixtureJwks)
            .mount(
                "/",
                rocket::routes![
                    session,
                    admin,
                    user,
                    crate::lab::session,
                    crate::lab::create_run,
                    crate::lab::run_request,
                    crate::lab::events,
                    crate::jwt::jwt_routes::get_user_claim
                ],
            ),
    )
    .await
    .unwrap()
}

#[rocket::async_test]
async fn guest_and_legacy_bypass_are_rejected() {
    let client = fixture_client(String::new()).await;
    for path in ["/admin", "/user", "/lab/session", "/get/user/claim"] {
        assert_eq!(
            client.get(path).dispatch().await.status(),
            Status::Unauthorized
        );
        assert_eq!(
            client
                .get(path)
                .header(HttpHeader::new("Authorization", "Bearer secret-token"))
                .dispatch()
                .await
                .status(),
            Status::Unauthorized
        );
    }
}
#[rocket::async_test]
async fn every_lab_operation_rejects_guests_and_non_admins() {
    let client = fixture_client(sign(&payload(json!(["user"])))).await;
    for expected in [Status::Unauthorized, Status::Forbidden] {
        for path in ["/lab/session", "/lab/runs/fixture/events"] {
            assert_eq!(client.get(path).dispatch().await.status(), expected);
        }
        for path in ["/lab/runs", "/lab/runs/fixture/requests/0"] {
            assert_eq!(
                client
                    .post(path)
                    .header(rocket::http::ContentType::JSON)
                    .body("{}")
                    .dispatch()
                    .await
                    .status(),
                expected
            );
        }
        client.get("/session").dispatch().await;
    }
}
#[rocket::async_test]
async fn only_exact_admin_role_in_namespaced_claim_grants_access() {
    for roles in [
        json!([]),
        json!(["user"]),
        json!(["superadmin"]),
        json!(["non-admin"]),
        json!(["ADMIN"]),
    ] {
        let client = fixture_client(sign(&payload(roles))).await;
        client.get("/session").dispatch().await;
        assert_eq!(client.get("/user").dispatch().await.status(), Status::Ok);
        assert_eq!(
            client.get("/lab/session").dispatch().await.status(),
            Status::Forbidden
        );
        assert_eq!(
            client
                .get("/get/user/claim")
                .dispatch()
                .await
                .into_json::<Value>()
                .await
                .unwrap()["is_admin"],
            false
        );
        assert_eq!(
            client.get("/admin").dispatch().await.status(),
            Status::Forbidden
        );
    }
    let mut missing = payload(json!([]));
    missing
        .as_object_mut()
        .unwrap()
        .remove("https://rust-weather-api.com/roles");
    missing["roles"] = json!(["admin"]); // An unnamespaced claim grants no rights.
    let client = fixture_client(sign(&missing)).await;
    client.get("/session").dispatch().await;
    assert_eq!(
        client.get("/admin").dispatch().await.status(),
        Status::Forbidden
    );
    for roles in [json!(["admin"]), json!(["user", "admin"])] {
        let client = fixture_client(sign(&payload(roles))).await;
        client.get("/session").dispatch().await;
        assert_eq!(client.get("/admin").dispatch().await.status(), Status::Ok);
        assert_eq!(
            client.get("/lab/session").dispatch().await.status(),
            Status::Ok
        );
        assert_eq!(
            client
                .get("/get/user/claim")
                .dispatch()
                .await
                .into_json::<Value>()
                .await
                .unwrap()["is_admin"],
            true
        );
    }
}
#[rocket::async_test]
async fn invalid_signed_tokens_and_malformed_cookie_never_grant_admin() {
    let mut expired = payload(json!(["admin"]));
    expired["exp"] = json!(1);
    let mut issuer = payload(json!(["admin"]));
    issuer["iss"] = json!("https://attacker.invalid/");
    let mut audience = payload(json!(["admin"]));
    audience["aud"] = json!(["another-api"]);
    let mut forged = sign(&payload(json!(["admin"]))).into_bytes();
    let start = forged.iter().rposition(|b| *b == b'.').unwrap() + 1;
    forged[start] = if forged[start] == b'A' { b'B' } else { b'A' };
    for token in [
        sign(&expired),
        sign(&issuer),
        sign(&audience),
        String::from_utf8(forged).unwrap(),
        "not-a-jwt".into(),
    ] {
        let client = fixture_client(token).await;
        client.get("/session").dispatch().await;
        assert_eq!(
            client.get("/admin").dispatch().await.status(),
            Status::Unauthorized
        );
    }
}
#[rocket::async_test]
async fn malformed_cookie_is_rejected_by_real_user_validator_without_fixture() {
    let client = Client::tracked(
        rocket::build()
            .manage("not-a-jwt".to_owned())
            .mount("/", rocket::routes![session, user]),
    )
    .await
    .unwrap();
    client.get("/session").dispatch().await;
    assert_eq!(
        client.get("/user").dispatch().await.status(),
        Status::Unauthorized
    );
}
#[rocket::async_test]
#[ignore = "Requires isolated TEST_DATABASE_URL with api_logs migration applied"]
async fn admin_reads_real_logs_endpoint_and_existing_limit_rules_remain() {
    let url = std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL");
    let config = rocket::Config::figment()
        .merge(("databases", json!({"postgres":{"url":url,"pool_size":1}})));
    let client = Client::tracked(
        rocket::custom(config)
            .manage(sign(&payload(json!(["admin"]))))
            .attach(FixtureJwks)
            .attach(DbConnection::fairing())
            .mount("/", rocket::routes![session, get_api_logs]),
    )
    .await
    .unwrap();
    assert_eq!(
        client.get("/api/logs?limit=10").dispatch().await.status(),
        Status::Unauthorized
    );
    assert_eq!(
        client
            .get("/api/logs?limit=10")
            .header(HttpHeader::new("Authorization", "Bearer secret-token"))
            .dispatch()
            .await
            .status(),
        Status::Unauthorized
    );
    client.get("/session").dispatch().await;
    let response = client.get("/api/logs?limit=10").dispatch().await;
    assert_eq!(response.status(), Status::Ok);
    assert!(response.into_json::<Value>().await.unwrap().is_array());
    for limit in [-1, 101] {
        assert_eq!(
            client
                .get(format!("/api/logs?limit={limit}"))
                .dispatch()
                .await
                .status(),
            Status::BadRequest
        );
    }
    for limit in [0, 100] {
        assert_eq!(
            client
                .get(format!("/api/logs?limit={limit}"))
                .dispatch()
                .await
                .status(),
            Status::Ok
        );
    }
}

#[rocket::async_test]
#[ignore = "Requires isolated TEST_DATABASE_URL"]
async fn real_logs_route_forbids_non_admin_and_wrong_namespace() {
    let url = std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL");
    let mut wrong_namespace = payload(json!([]));
    wrong_namespace
        .as_object_mut()
        .unwrap()
        .remove("https://rust-weather-api.com/roles");
    wrong_namespace["roles"] = json!(["admin"]);
    wrong_namespace["permissions"] = json!(["admin"]);
    let payloads = [
        payload(json!([])),
        payload(json!(["user"])),
        payload(json!(["superadmin"])),
        wrong_namespace,
    ];
    for claims in payloads {
        let config = rocket::Config::figment()
            .merge(("databases", json!({"postgres":{"url":url,"pool_size":1}})));
        let client = Client::tracked(
            rocket::custom(config)
                .manage(sign(&claims))
                .attach(FixtureJwks)
                .attach(DbConnection::fairing())
                .mount("/", rocket::routes![session, get_api_logs]),
        )
        .await
        .unwrap();
        client.get("/session").dispatch().await;
        assert_eq!(
            client.get("/api/logs?limit=10").dispatch().await.status(),
            Status::Forbidden
        );
    }
}
