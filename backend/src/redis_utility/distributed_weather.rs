use super::redis_lease::RedisLease;
use crate::lab::Trace;
use deadpool_redis::Pool;
use rocket::tokio::time::{sleep, timeout};
use shared::lab::EventKind;
use shared::WeatherData;
use std::{future::Future, time::Duration};

#[derive(Clone, Copy)]
pub(crate) struct WeatherOptions {
    pub lease: Duration,
    pub provider_timeout: Duration,
    pub request_timeout: Duration,
    pub redis_timeout: Duration,
    pub poll_interval: Duration,
    pub cache_ttl: Duration,
    pub error_ttl: Duration,
}

impl Default for WeatherOptions {
    fn default() -> Self {
        Self {
            lease: Duration::from_secs(15),
            provider_timeout: Duration::from_secs(8),
            request_timeout: Duration::from_secs(20),
            redis_timeout: Duration::from_secs(1),
            poll_interval: Duration::from_millis(25),
            cache_ttl: Duration::from_secs(600),
            error_ttl: Duration::from_secs(1),
        }
    }
}

pub async fn get_or_fetch_weather<F, Fut>(
    pool: &Pool,
    city: &str,
    fetch: F,
) -> Result<WeatherData, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<WeatherData, String>>,
{
    get_with_options(pool, city, fetch, WeatherOptions::default()).await
}

async fn redis_io<T, E>(
    duration: Duration,
    operation: impl Future<Output = Result<T, E>>,
) -> Result<T, String> {
    timeout(duration, operation)
        .await
        .map_err(|_| "Redis unavailable".to_owned())?
        .map_err(|_| "Redis unavailable".to_owned())
}

async fn read_outcome(
    pool: &Pool,
    key: &str,
    error_key: &str,
    duration: Duration,
) -> Result<Option<Result<WeatherData, String>>, String> {
    redis_io(duration, async {
        let mut connection = pool.get().await.map_err(|_| ())?;
        let (cached, error): (Option<String>, Option<String>) = redis::pipe()
            .cmd("GET")
            .arg(key)
            .cmd("GET")
            .arg(error_key)
            .query_async(&mut connection)
            .await
            .map_err(|_| ())?;
        Ok::<_, ()>((cached, error))
    })
    .await
    .and_then(|(cached, error)| {
        if let Some(json) = cached {
            let weather = serde_json::from_str(&json)
                .map_err(|_| "Invalid cached weather data".to_owned())?;
            Ok(Some(Ok(weather)))
        } else {
            Ok(error.map(Err))
        }
    })
}

pub(crate) async fn get_with_options<F, Fut>(
    pool: &Pool,
    city: &str,
    fetch: F,
    options: WeatherOptions,
) -> Result<WeatherData, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<WeatherData, String>>,
{
    get_observed(pool, city, fetch, options, None).await
}

pub async fn get_traced_weather<F, Fut>(
    pool: &Pool,
    city: &str,
    fetch: F,
    trace: &Trace,
) -> Result<WeatherData, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<WeatherData, String>>,
{
    get_observed(pool, city, fetch, WeatherOptions::default(), Some(trace)).await
}

async fn record(trace: Option<&Trace>, kind: EventKind) -> Result<(), String> {
    if let Some(trace) = trace {
        trace.emit(kind).await?;
    }
    Ok(())
}

async fn get_observed<F, Fut>(
    pool: &Pool,
    city: &str,
    fetch: F,
    options: WeatherOptions,
    trace: Option<&Trace>,
) -> Result<WeatherData, String>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<WeatherData, String>>,
{
    // Coordination is per normalized city, across every process using this Redis.
    // For example, " Belgrade " and "belgrade" compete for the same lease;
    // "Nis" uses a different lease and can fetch concurrently.
    let key = city.trim().to_ascii_lowercase();
    if key.is_empty() {
        return Err("City must not be empty".into());
    }
    if options.provider_timeout >= options.lease {
        return Err("Provider timeout must be shorter than lease".into());
    }
    let lease_key = format!("flight:weather:{key}");
    let error_key = format!("flight:weather:error:{key}");
    let mut fetch = Some(fetch);
    let mut waiting = false;
    timeout(options.request_timeout, async {
        loop {
            if let Some(result) =
                read_outcome(pool, &key, &error_key, options.redis_timeout).await?
            {
                if !waiting && result.is_ok() {
                    record(trace, EventKind::CacheHit).await?;
                }
                return result;
            }
            // This is the election: Redis SET NX PX admits one current owner.
            // NGINX chooses a backend; it does not choose the lease owner.
            let lease = redis_io(
                options.redis_timeout,
                RedisLease::try_acquire(pool, &lease_key, options.lease),
            )
            .await?;
            if let Some(lease) = lease {
                let result = async {
                    // Recheck after acquisition: another leader may just have completed
                    // between our first cache read and this successful acquisition.
                    // Without this read, we could make an unnecessary provider call.
                    if let Some(result) =
                        read_outcome(pool, &key, &error_key, options.redis_timeout).await?
                    {
                        if result.is_ok() {
                            record(trace, EventKind::CacheHit).await?;
                        }
                        return result;
                    }
                    record(trace, EventKind::Leader).await?;
                    // The UI uses this event, rather than the backend number, to
                    // identify the actual provider caller for this request's city.
                    record(trace, EventKind::ProviderStarted).await?;
                    let result =
                        match timeout(options.provider_timeout, fetch.take().unwrap()()).await {
                            Ok(result) => result,
                            Err(_) => Err("Weather provider timed out".into()),
                        };
                    record(trace, EventKind::ProviderFinished).await?;
                    let (target, clear, value, ttl) = match &result {
                        Ok(weather) => (
                            &key,
                            &error_key,
                            serde_json::to_string(weather)
                                .map_err(|_| "Invalid weather data".to_owned())?,
                            options.cache_ttl,
                        ),
                        Err(error) => (&error_key, &key, error.clone(), options.error_ttl),
                    };
                    // Publication checks our token, writes the result and deletes
                    // the lease atomically. An expired owner cannot overwrite a
                    // newer owner's result. Errors are briefly shared too, so
                    // followers do not all retry a failing provider immediately.
                    if !redis_io(
                        options.redis_timeout,
                        lease.publish(pool, target, &value, clear, ttl),
                    )
                    .await?
                    {
                        return Err("Weather lease ownership was lost".into());
                    }
                    record(trace, EventKind::Published).await?;
                    result
                }
                .await;
                // Also release after cache recheck/errors. Successful publication already unlocks.
                let _ = redis_io(options.redis_timeout, lease.release(pool)).await;
                return result;
            }
            if !waiting {
                record(trace, EventKind::Waiting).await?;
                waiting = true;
            }
            // Followers hold no Redis connection while sleeping. Small random
            // delays spread their reads; the outer timeout bounds total waiting.
            let jitter = uuid::Uuid::new_v4().as_bytes()[0] as u64 % 11;
            sleep(options.poll_interval + Duration::from_millis(jitter)).await;
        }
    })
    .await
    .map_err(|_| "Weather request timed out".to_owned())?
}
