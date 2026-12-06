use serde_json::Value;

use crate::{
    jwt::jwt_guards::AdminGuard, repositories::api_logs_repository::ApiLogsRepository, DbConnection,
};
use rocket::{http::Status, response::status::Custom, serde::json::serde_json::json};

#[get("/api/logs?<limit>")]
pub async fn get_api_logs(
    _admin: AdminGuard,
    connection: DbConnection,
    limit: i64,
) -> Result<Value, Custom<Value>> {
    if limit < 0 || limit > 100 {
        return Err(Custom(
            Status::BadRequest,
            json!("Limit must be between 0 and 100"),
        ));
    }
    connection
        .run(move |c| {
            ApiLogsRepository::find_multiple_api_logs(c, limit)
                .map(|api_log: Vec<crate::models::ApiLogs>| json!(api_log))
                .map_err(|_e| Custom(Status::InternalServerError, json!("Something went wrong")))
        })
        .await
}
