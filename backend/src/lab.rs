//! Shared, bounded experiment metadata and real single-flight events.
use crate::{
    lab_auth::LabUser,
    redis_utility::{distributed_weather::get_traced_weather, utility::REDIS_POOL},
    repositories::weather_repository::WeatherRepository,
};
use deadpool_redis::Pool;
use rocket::response::stream::{Event, EventStream};
use rocket::serde::json::Json;
use rocket::{
    http::Status,
    request::{FromRequest, Outcome},
    Request, Shutdown, State,
};
use serde::{Deserialize, Serialize};
use shared::{
    lab::{CreateRun, EventKind, LabEvent, LabRun},
    WeatherData,
};
use std::time::Duration;

#[derive(Serialize, Deserialize)]
struct StoredRun {
    run: LabRun,
    owner: String,
    created_ms: u64,
}

pub struct LabState {
    pub pool: Pool,
    pub instance: String,
    streams: std::sync::Arc<rocket::tokio::sync::Semaphore>,
}

async fn bounded<T>(
    future: impl std::future::Future<Output = Result<T, impl std::fmt::Debug>>,
) -> Result<T, Status> {
    rocket::tokio::time::timeout(Duration::from_secs(1), future)
        .await
        .map_err(|_| Status::ServiceUnavailable)?
        .map_err(|_| Status::ServiceUnavailable)
}

impl LabState {
    pub fn new(pool: Pool, instance: String) -> Self {
        Self {
            pool,
            instance,
            streams: std::sync::Arc::new(rocket::tokio::sync::Semaphore::new(16)),
        }
    }

    pub async fn create(&self, owner: &str, input: CreateRun) -> Result<LabRun, Status> {
        let input = input.normalized().map_err(|_| Status::BadRequest)?;
        let run = LabRun {
            id: uuid::Uuid::new_v4().to_string(),
            cities: input.cities,
            requests: input.requests,
        };
        bounded(async {
            let mut con = self.pool.get().await.map_err(|_| ())?;
            let value = serde_json::to_string(&StoredRun {
                run: run.clone(),
                owner: owner.into(),
                created_ms: 0,
            })
            .map_err(|_| ())?;
            let result: i64 = redis::Script::new(
                r#"
                if redis.call('EXISTS', KEYS[1]) == 1 then return 0 end
                if tonumber(redis.call('GET', KEYS[2]) or '0') >= 10 then return 0 end
                local time = redis.call('TIME')
                local meta = cjson.decode(ARGV[1])
                meta.created_ms = tonumber(time[1])*1000 + math.floor(tonumber(time[2])/1000)
                redis.call('SET', KEYS[3], cjson.encode(meta), 'EX', 600)
                redis.call('SET', KEYS[1], '1', 'EX', 60)
                if redis.call('INCR', KEYS[2]) == 1 then redis.call('EXPIRE', KEYS[2], 60) end
                return 1
            "#,
            )
            .key(format!("lab:cooldown:{owner}"))
            .key("lab:global-budget")
            .key(format!("lab:run:{}", run.id))
            .arg(value)
            .invoke_async(&mut con)
            .await
            .map_err(|_| ())?;
            Ok::<_, ()>(result)
        })
        .await
        .and_then(|result| {
            if result == 1 {
                Ok(run)
            } else {
                Err(Status::TooManyRequests)
            }
        })
    }

    pub async fn owned(&self, owner: &str, id: &str) -> Result<LabRun, Status> {
        self.metadata(owner, id).await.map(|meta| meta.run)
    }

    async fn metadata(&self, owner: &str, id: &str) -> Result<StoredRun, Status> {
        if uuid::Uuid::parse_str(id).is_err() {
            return Err(Status::NotFound);
        }
        let value: Option<String> = bounded(async {
            let mut con = self.pool.get().await.map_err(|_| ())?;
            redis::cmd("GET")
                .arg(format!("lab:run:{id}"))
                .query_async(&mut con)
                .await
                .map_err(|_| ())
        })
        .await?;
        let meta: StoredRun = serde_json::from_str(&value.ok_or(Status::NotFound)?)
            .map_err(|_| Status::ServiceUnavailable)?;
        if meta.owner != owner {
            return Err(Status::NotFound);
        }
        Ok(meta)
    }

    pub async fn claim(
        &self,
        owner: &str,
        id: &str,
        index: u32,
    ) -> Result<(LabRun, Trace), Status> {
        let meta = self.metadata(owner, id).await?;
        if index == 0 || index > meta.run.requests {
            return Err(Status::BadRequest);
        }
        let accepted: i64 = bounded(async {
            let mut con = self.pool.get().await.map_err(|_| ())?;
            redis::Script::new(
                r#"
                local now = redis.call('TIME')
                local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
                if ms - tonumber(ARGV[1]) > 60000 then return -1 end
                if not redis.call('SET', KEYS[1], '1', 'NX', 'EX', 600) then return 0 end
                return 1
            "#,
            )
            .key(format!("lab:claim:{id}:{index}"))
            .arg(meta.created_ms)
            .invoke_async(&mut con)
            .await
            .map_err(|_| ())
        })
        .await?;
        if accepted != 1 {
            return Err(if accepted == 0 {
                Status::Conflict
            } else {
                Status::Gone
            });
        }
        Ok((
            meta.run,
            Trace {
                pool: self.pool.clone(),
                run_id: id.into(),
                request_id: index,
                instance: self.instance.clone(),
            },
        ))
    }

    pub async fn events(&self, id: &str, offset: u64) -> Result<Vec<LabEvent>, Status> {
        let values: Vec<String> = bounded(async {
            let mut con = self.pool.get().await.map_err(|_| ())?;
            redis::cmd("LRANGE")
                .arg(format!("lab:events:{id}"))
                .arg(offset)
                .arg(-1)
                .query_async(&mut con)
                .await
                .map_err(|_| ())
        })
        .await?;
        values
            .into_iter()
            .map(|value| serde_json::from_str(&value).map_err(|_| Status::ServiceUnavailable))
            .collect()
    }
}

pub struct Trace {
    pool: Pool,
    run_id: String,
    request_id: u32,
    instance: String,
}
impl Trace {
    pub async fn emit(&self, kind: EventKind) -> Result<(), String> {
        let event = LabEvent {
            sequence: 0,
            at_ms: 0,
            request_id: self.request_id,
            instance: self.instance.clone(),
            kind,
        };
        bounded(async {
            let mut con = self.pool.get().await.map_err(|_| ())?;
            let value = serde_json::to_string(&event).map_err(|_| ())?;
            let result:i64 = redis::Script::new(r#"
                local raw = redis.call('GET', KEYS[1])
                if not raw then return 0 end
                local length = redis.call('LLEN', KEYS[2])
                if length >= 2048 then return 0 end
                local now = redis.call('TIME')
                local event = cjson.decode(ARGV[1])
                local meta = cjson.decode(raw)
                event.sequence = length + 1
                event.at_ms = math.max(0, tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000) - meta.created_ms)
                local previous = redis.call('LINDEX', KEYS[2], -1)
                if previous then event.at_ms = math.max(event.at_ms, cjson.decode(previous).at_ms) end
                redis.call('RPUSH', KEYS[2], cjson.encode(event))
                redis.call('EXPIRE', KEYS[2], 600)
                return 1
            "#).key(format!("lab:run:{}", self.run_id)).key(format!("lab:events:{}", self.run_id))
                .arg(value).invoke_async(&mut con).await.map_err(|_| ())?;
            if result == 1 { Ok(()) } else { Err(()) }
        }).await.map_err(|_| "Experiment telemetry unavailable".to_owned())
    }
}

pub struct LabWrite;
#[rocket::async_trait]
impl<'r> FromRequest<'r> for LabWrite {
    type Error = ();
    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, ()> {
        match req.guard::<crate::web_security::BrowserWrite>().await {
            Outcome::Success(_) => Outcome::Success(Self),
            Outcome::Error(error) => Outcome::Error(error),
            Outcome::Forward(status) => Outcome::Error((status, ())),
        }
    }
}

#[get("/lab/session")]
pub fn session(_user: LabUser) -> Status {
    Status::Ok
}

#[post("/lab/runs", format = "json", data = "<input>")]
pub async fn create_run(
    user: LabUser,
    _write: LabWrite,
    state: &State<LabState>,
    input: Json<CreateRun>,
) -> Result<rocket::response::status::Created<Json<LabRun>>, Status> {
    let run = state.create(&user.0, input.into_inner()).await?;
    Ok(
        rocket::response::status::Created::new(format!("/backend/lab/runs/{}", run.id))
            .body(Json(run)),
    )
}

#[post("/lab/runs/<id>/requests/<index>")]
pub async fn run_request(
    user: LabUser,
    _write: LabWrite,
    state: &State<LabState>,
    id: &str,
    index: u32,
) -> Result<Json<WeatherData>, Status> {
    let (run, trace) = state.claim(&user.0, id, index).await?;
    trace
        .emit(EventKind::Received)
        .await
        .map_err(|_| Status::ServiceUnavailable)?;
    let city = run.city_for(index).ok_or(Status::BadRequest)?;
    let result = get_traced_weather(
        &state.pool,
        city,
        || WeatherRepository::fetch_data_weather_api(city),
        &trace,
    )
    .await;
    let final_kind = if result.is_ok() {
        EventKind::Completed
    } else {
        EventKind::Failed
    };
    trace
        .emit(final_kind)
        .await
        .map_err(|_| Status::ServiceUnavailable)?;
    result.map(Json).map_err(|error| {
        if error.contains("timed out") {
            Status::GatewayTimeout
        } else {
            Status::ServiceUnavailable
        }
    })
}

#[get("/lab/runs/<id>/events")]
pub async fn events(
    user: LabUser,
    state: &State<LabState>,
    id: String,
    mut shutdown: Shutdown,
) -> Result<EventStream![], Status> {
    let run = state.owned(&user.0, &id).await?;
    let permit = state
        .streams
        .clone()
        .try_acquire_owned()
        .map_err(|_| Status::TooManyRequests)?;
    let pool = state.pool.clone();
    let instance = state.instance.clone();
    Ok(EventStream! {
        let _permit = permit;
        let state = LabState::new(pool,instance);
        let until = rocket::tokio::time::sleep(Duration::from_secs(45));
        rocket::tokio::pin!(until);
        let mut offset=0;
        let mut done=std::collections::HashSet::new();
        loop {
            let batch = match state.events(&id,offset).await { Ok(batch)=>batch, Err(_)=>break };
            for event in batch {
                offset=event.sequence;
                if matches!(event.kind,EventKind::Completed|EventKind::Failed) { done.insert(event.request_id); }
                yield Event::json(&event).id(event.sequence.to_string());
            }
            if done.len() == run.requests as usize { break; }
            rocket::tokio::select! {
                _ = &mut shutdown => break,
                _ = &mut until => break,
                _ = rocket::tokio::time::sleep(Duration::from_millis(150)) => {},
            }
        }
    })
}

pub struct LabHeaders;
#[rocket::async_trait]
impl rocket::fairing::Fairing for LabHeaders {
    fn info(&self) -> rocket::fairing::Info {
        rocket::fairing::Info {
            name: "Private lab responses",
            kind: rocket::fairing::Kind::Response,
        }
    }
    async fn on_response<'r>(&self, request: &'r Request<'_>, response: &mut rocket::Response<'r>) {
        if request.uri().path().as_str().starts_with("/backend/lab/") {
            response.set_raw_header("Cache-Control", "private, no-store");
            response.set_raw_header("X-Accel-Buffering", "no");
        }
    }
}

pub fn state_from_env() -> LabState {
    LabState::new(
        REDIS_POOL.clone(),
        std::env::var("INSTANCE_ID").unwrap_or_else(|_| "backend-local".into()),
    )
}
