use super::jwt_utility::{get_user_info, validate_token};
use crate::models::{Claims, Profile};
use rocket::request::Request;
use rocket::{
    http::Status,
    request::{FromRequest, Outcome},
};
pub struct User(pub Claims);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for User {
    type Error = ();

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, ()> {
        let Some(cookie) = req.cookies().get_private("access_token") else {
            return Outcome::Error((Status::Unauthorized, ()));
        };
        // Cache only the verified result within this request, never across users.
        let verified = req
            .local_cache_async(async {
                VerifiedUser(
                    validate_token(cookie.value())
                        .await
                        .map_err(|_| Status::Unauthorized),
                )
            })
            .await;
        match &verified.0 {
            Ok(claims) => {
                req.local_cache(|| claims.sub.clone());
                Outcome::Success(User(claims.clone()))
            }
            Err(status) => Outcome::Error((*status, ())),
        }
    }
}

pub(crate) struct VerifiedUser(pub Result<Claims, Status>);

/// Authorization after authentication: only the exact namespaced admin role grants access.
pub struct AdminGuard;

#[rocket::async_trait]
impl<'r> FromRequest<'r> for AdminGuard {
    type Error = ();

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, ()> {
        match req.guard::<User>().await {
            Outcome::Success(User(claims)) if claims.is_admin() => Outcome::Success(Self),
            Outcome::Success(_) => Outcome::Error((Status::Forbidden, ())),
            Outcome::Error(error) => Outcome::Error(error),
            Outcome::Forward(status) => Outcome::Error((status, ())),
        }
    }
}

pub struct UserProfile(pub Profile);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for UserProfile {
    type Error = ();

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, ()> {
        let jar = req.cookies();
        //println!("From request started again");
        //println!("UserProfile Guard");
        if let Some(cookie) = jar.get_private("access_token") {
            let jwt_from_auth0_callback = cookie.value();
            //println!("JWT from auth0: {}", jwt_from_auth0_callback);
            match get_user_info(&jwt_from_auth0_callback).await {
                Ok(profile) => Outcome::Success(UserProfile(profile)),
                Err(_) => Outcome::Forward(Status::Unauthorized),
            }
        } else {
            Outcome::Forward(Status::Unauthorized)
        }
    }
}
