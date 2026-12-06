use crate::web_security::{BrowserWrite, WebSecurity};
use rocket::{
    http::{CookieJar, Status},
    response::Redirect,
    serde::json::Json,
    State,
};
use rocket_oauth2::{OAuth2, TokenResponse};
pub struct Auth0;

#[get("/login")]
pub fn login(
    oauth2: OAuth2<Auth0>,
    jar: &CookieJar<'_>,
    config: &State<WebSecurity>,
) -> Result<Redirect, Status> {
    let redirect = oauth2
        .get_redirect_extras(
            jar,
            &["openid", "profile", "email"],
            &[
                ("prompt", "login"),
                ("screen_hint", "signup"),
                ("audience", &config.audience),
            ],
        )
        .map_err(|_| Status::ServiceUnavailable)?;
    // The library creates/verifies state; apply explicit proxy-aware cookie policy.
    let state = jar
        .get_pending("rocket_oauth2_state")
        .ok_or(Status::ServiceUnavailable)?;
    config.set_cookie(jar, "rocket_oauth2_state", state.value().to_owned(), 600);
    Ok(redirect)
}

#[get("/callback")]
pub fn callback(
    token: TokenResponse<Auth0>,
    jar: &CookieJar<'_>,
    config: &State<WebSecurity>,
) -> Redirect {
    // TokenResponse verifies OAuth state and exchanges the code before we run.
    // Never print the request URI, code, token, or cookie jar.
    config.set_cookie(
        jar,
        "access_token",
        token.access_token().to_owned(),
        token.expires_in().unwrap_or(3600),
    );
    Redirect::to(config.frontend_url.clone())
}

#[derive(rocket::serde::Serialize)]
#[serde(crate = "rocket::serde")]
pub struct LogoutResponse {
    pub redirect_url: String,
}

#[post("/logout")]
pub fn logout(
    _write: BrowserWrite,
    jar: &CookieJar<'_>,
    config: &State<WebSecurity>,
) -> Json<LogoutResponse> {
    config.clear_session(jar);
    // The frontend navigates after the protected POST, avoiding cross-origin fetch redirects.
    Json(LogoutResponse {
        redirect_url: config.logout_url().to_owned(),
    })
}
