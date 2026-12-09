use rocket::serde::json::Json;

use crate::models::{Claims, Profile};

use super::jwt_guards::{User, UserProfile};

#[derive(serde::Serialize)]
pub struct UserClaimsResponse {
    #[serde(flatten)]
    claims: Claims,
    is_admin: bool,
}

#[get("/get/user/claim")]
pub fn get_user_claim(user: User) -> Json<UserClaimsResponse> {
    Json(UserClaimsResponse {
        is_admin: user.0.is_admin(),
        claims: user.0,
    })
}

#[get("/whoami")]
pub async fn who_am_i(user_profile: UserProfile) -> Json<Profile> {
    //println!("Times called");
    Json(user_profile.0)
}
