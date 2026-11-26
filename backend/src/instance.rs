use std::env;

use rocket::{
    fairing::{Fairing, Info, Kind},
    Request, Response,
};

/// Identifies the process that produced a response, independently of the proxy.
pub struct InstanceIdentity {
    id: String,
}

impl InstanceIdentity {
    pub fn from_env() -> Result<Self, &'static str> {
        let id = match env::var("INSTANCE_ID") {
            Ok(id) => id,
            Err(env::VarError::NotPresent) => "backend-local".to_owned(),
            Err(env::VarError::NotUnicode(_)) => return Err("INSTANCE_ID must be ASCII"),
        };
        Self::new(id)
    }

    fn new(id: String) -> Result<Self, &'static str> {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(
                "INSTANCE_ID must contain 1-64 ASCII letters, digits, hyphens or underscores",
            );
        }
        Ok(Self { id })
    }
}

#[rocket::async_trait]
impl Fairing for InstanceIdentity {
    fn info(&self) -> Info {
        Info {
            name: "Backend instance identity",
            kind: Kind::Response,
        }
    }

    async fn on_response<'r>(&self, _request: &'r Request<'_>, response: &mut Response<'r>) {
        response.set_raw_header("X-Backend-Instance", self.id.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::InstanceIdentity;
    use rocket::{http::Status, local::asynchronous::Client};

    #[get("/probe")]
    fn probe() -> &'static str {
        "ok"
    }

    #[post("/probe", data = "<body>")]
    fn echo(body: String) -> String {
        body
    }

    #[test]
    fn rejects_invalid_header_identifiers() {
        for id in ["", "backend 1", "backend\r\nInjected: value", "čvor"] {
            assert!(InstanceIdentity::new(id.to_owned()).is_err());
        }
        assert!(InstanceIdentity::new("a".repeat(65)).is_err());
        assert!(InstanceIdentity::new("backend-1_local".to_owned()).is_ok());
    }

    #[rocket::async_test]
    async fn identifies_success_and_error_responses_without_changing_bodies() {
        let client = Client::tracked(
            rocket::build()
                .attach(InstanceIdentity::new("backend-2".to_owned()).unwrap())
                .mount("/", routes![probe, echo]),
        )
        .await
        .unwrap();

        let response = client.get("/probe").dispatch().await;
        assert_eq!(response.status(), Status::Ok);
        assert_eq!(
            response.headers().get_one("X-Backend-Instance"),
            Some("backend-2")
        );
        assert_eq!(response.into_string().await.as_deref(), Some("ok"));

        let response = client
            .post("/probe")
            .body("unchanged body")
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        assert_eq!(
            response.headers().get_one("X-Backend-Instance"),
            Some("backend-2")
        );
        assert_eq!(
            response.into_string().await.as_deref(),
            Some("unchanged body")
        );

        let response = client.get("/missing").dispatch().await;
        assert_eq!(response.status(), Status::NotFound);
        assert_eq!(
            response.headers().get_one("X-Backend-Instance"),
            Some("backend-2")
        );
    }
}
