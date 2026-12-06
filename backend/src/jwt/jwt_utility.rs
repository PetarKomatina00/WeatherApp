use std::{env, time::Duration};

use crate::models::{Claims, JsonWebKey, Profile, TokenRequest, VecJsonWebKey};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};

pub async fn validate_token(access_token: &str) -> Result<Claims, String> {
    let header = decode_header(access_token).map_err(|_| "Invalid access token")?;
    if header.alg != Algorithm::RS256 {
        return Err("Invalid signing algorithm".into());
    }
    let kid = header
        .kid
        .filter(|kid| !kid.is_empty() && kid.len() <= 256)
        .ok_or("Invalid signing key identifier")?;
    dotenv::dotenv().ok();
    let domain = env::var("AUTH0_DOMAIN").map_err(|_| "Authentication is not configured")?;
    let audience = env::var("AUDIENCE").map_err(|_| "Authentication is not configured")?;
    let json_web_key = get_concrete_web_key(&domain, &kid).await?;
    let key = DecodingKey::from_rsa_components(&json_web_key.n, &json_web_key.e)
        .map_err(|_| "Invalid authentication key")?;
    validate_token_with_key(access_token, &key, &domain, &audience)
}

/// Signature and claims validation is identical for Auth0 keys and local RSA fixtures.
pub(crate) fn validate_token_with_key(
    token: &str,
    key: &DecodingKey,
    domain: &str,
    audience: &str,
) -> Result<Claims, String> {
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[audience]);
    validation.set_issuer(&[format!("https://{domain}/")]);
    validation.set_required_spec_claims(&["exp", "sub", "iss", "aud"]);
    validation.leeway = 0;
    let claims = decode::<Claims>(token, key, &validation)
        .map_err(|_| "Invalid access token")?
        .claims;
    if claims.sub.trim().is_empty() {
        return Err("Invalid token subject".into());
    }
    Ok(claims)
}

async fn get_concrete_web_key(domain: &str, kid: &str) -> Result<JsonWebKey, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Authentication unavailable")?;
    let mut response = client
        .get(format!("https://{domain}/.well-known/jwks.json"))
        .send()
        .await
        .map_err(|_| "Authentication unavailable")?
        .error_for_status()
        .map_err(|_| "Authentication unavailable")?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Authentication unavailable")?
    {
        if bytes.len() + chunk.len() > 65_536 {
            return Err("Authentication keys too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let keys: VecJsonWebKey =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid authentication keys")?;
    keys.jwk_vec
        .into_iter()
        .find(|key| key.kid == kid)
        .ok_or("Unknown signing key".into())
}

pub async fn get_access_token(_decoded_jwe: &str) -> Result<String, String> {
    dotenv::dotenv().ok();

    let client_id = env::var("CLIENT_ID").expect("Cannot get client id");
    let client_secret = env::var("CLIENT_SECRET").expect("Cannot get client secret");
    let audience = env::var("AUDIENCE").expect("Cannot get audience");

    let BACKEND_KUBER_URL: String =
        env::var("BACKEND_KUBER_URL").expect("Could not get backend prod url");
    let client = reqwest::Client::builder()
        .cookie_store(true)
        .build()
        .expect("Could not create client to send HTTP");

    let backend_dev_url = env::var("BACKEND_DEV_URL").expect("Could not get backend dev url");

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "Accept",
        "application/x-www-form-urlencoded"
            .parse()
            .expect("Could not parse http"),
    );

    let redirect_uri = format!("{}/auth0/callback", backend_dev_url);
    let body = TokenRequest {
        grant_type: "client_credentials",
        client_id: client_id.as_str(),
        client_secret: client_secret.as_str(),
        audience: audience.as_str(),
        redirect_uri: redirect_uri.as_str(),
    };
    // println!("Code: {}", decoded_jwe);
    let request = client
        .request(
            reqwest::Method::POST,
            "https://dev-kr7vi67c2vo4vs3w.eu.auth0.com/oauth/token",
        )
        .header("content-type", "application/x-www-form-urlencoded")
        .form(&body);
    let response = request.send().await.expect("Could not send HTTP");

    println!("Response  Status: {:?}", &response.status());
    println!("Body: {:?}", &response.text().await.unwrap());

    //let token_response: TokenResponse = response.json().await.expect("Trouble converting Token Response");
    //println!("Access Token: {:?}", token_response.access_token);
    Ok(String::from("a"))
}

pub async fn get_user_info(access_token: &str) -> Result<Profile, String> {
    dotenv::dotenv().ok();
    let tenant = env::var("AUTH0_DOMAIN").expect("Cannot get Tenant");
    //let url: String = format!("https://{}/api/v2/users", tenant);
    let url: String = format!("https://{}/userinfo", tenant);

    //let access_token = get_access_token_private().await.expect("Something went wrong with the access token");

    let client = reqwest::Client::new();
    let response = client
        .get(&url)
        .header("Accept", "application/json")
        .bearer_auth(access_token)
        .send()
        .await
        .expect("Error");
    //println!("Response: {:?}", response);

    match response.status().is_success() {
        true => {
            let body: Profile = response
                .json::<Profile>()
                .await
                .expect("Could not convert into UserProfile");
            Ok(body)
        }
        false => Err(String::from("Something went wrong with the get user info")),
    }
}
