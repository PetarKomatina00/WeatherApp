//! Admin authorization for every private lab endpoint, using the shared User guard.
use crate::jwt::jwt_guards::User;
use rocket::{
    http::Status,
    request::{FromRequest, Outcome, Request},
};

/// Preserve the verified subject used to isolate each admin's runs.
pub struct LabUser(pub String);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for LabUser {
    type Error = ();
    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, ()> {
        match request.guard::<User>().await {
            Outcome::Success(User(claims)) if claims.is_admin() => {
                Outcome::Success(Self(claims.sub))
            }
            Outcome::Success(_) => Outcome::Error((Status::Forbidden, ())),
            Outcome::Error(error) => Outcome::Error(error),
            Outcome::Forward(status) => Outcome::Error((status, ())),
        }
    }
}
