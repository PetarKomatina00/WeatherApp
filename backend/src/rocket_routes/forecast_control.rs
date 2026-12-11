//! Forecast-only distributed admission control. No request URLs, credentials or bodies are logged.
use deadpool_redis::Pool;
use rocket::tokio::time::{sleep, timeout, timeout_at, Instant};
use sha2::{Digest, Sha256};
use std::{future::Future, time::Duration};
use uuid::Uuid;

const REDIS_TIMEOUT: Duration = Duration::from_secs(1);
const LEASE: Duration = Duration::from_secs(45);
const WAIT: Duration = Duration::from_secs(15);
const WORK_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ControlError {
    Unavailable,
    RateLimited(u64),
    NotConfigured,
    ProviderUnavailable,
    InvalidProviderData,
    StorageUnavailable,
}

#[derive(Clone)]
pub struct ForecastResources {
    pool: Pool,
    limit: Option<u32>,
}

impl ForecastResources {
    pub fn from_pool(pool: Pool) -> Self {
        let limit = match std::env::var("CAMPING_FORECAST_CALLS_PER_MINUTE") {
            Ok(value) => value.parse().ok().filter(|v| (1..=60).contains(v)),
            Err(_) => Some(30),
        };
        Self { pool, limit }
    }

    pub(super) fn cache_pool(&self) -> Pool {
        self.pool.clone()
    }

    pub(super) fn coordinator(&self, api_key: &str) -> Result<Coordinator, ControlError> {
        // Multiple keys belonging to one provider account must share the configured account ID.
        let identity = std::env::var("CAMPING_FORECAST_ACCOUNT_ID")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| api_key.to_owned());
        Ok(Coordinator {
            pool: self.pool.clone(),
            namespace: format!("camping:forecast:{:x}", Sha256::digest(identity.as_bytes())),
            limit: self.limit.ok_or(ControlError::Unavailable)?,
        })
    }
}

pub(super) struct Coordinator {
    pool: Pool,
    namespace: String,
    limit: u32,
}
struct Lease {
    key: String,
    token: String,
}

async fn bounded<T>(
    future: impl Future<Output = Result<T, impl Sized>>,
) -> Result<T, ControlError> {
    timeout(REDIS_TIMEOUT, future)
        .await
        .map_err(|_| ControlError::Unavailable)?
        .map_err(|_| ControlError::Unavailable)
}

impl Coordinator {
    async fn acquire(&self, camp: Uuid) -> Result<Option<Lease>, ControlError> {
        let key = format!("{}:lease:{camp}", self.namespace);
        let token = Uuid::new_v4().to_string();
        let acquired: Option<String> = bounded(async {
            let mut connection = self.pool.get().await.map_err(|_| ())?;
            redis::cmd("SET")
                .arg(&key)
                .arg(&token)
                .arg("NX")
                .arg("PX")
                .arg(LEASE.as_millis() as u64)
                .query_async(&mut connection)
                .await
                .map_err(|_| ())
        })
        .await?;
        Ok(acquired.map(|_| Lease { key, token }))
    }

    async fn release(&self, lease: &Lease) -> Result<(), ControlError> {
        bounded(async {
            let mut connection = self.pool.get().await.map_err(|_| ())?;
            let _: i64 = redis::Script::new("if redis.call('GET',KEYS[1]) == ARGV[1] then return redis.call('DEL',KEYS[1]) end return 0")
                .key(&lease.key).arg(&lease.token).invoke_async(&mut connection).await.map_err(|_| ())?;
            Ok::<_, ()>(())
        }).await
    }

    async fn reserve(&self) -> Result<(), ControlError> {
        let retry_ms: i64 = bounded(async {
            let mut connection = self.pool.get().await.map_err(|_| ())?;
            redis::Script::new(
                r#"
                local clock = redis.call('TIME')
                local now = clock[1] * 1000 + math.floor(clock[2] / 1000)
                redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', now - 60000)
                if redis.call('ZCARD', KEYS[1]) >= tonumber(ARGV[1]) then
                    local oldest = redis.call('ZRANGE', KEYS[1], 0, 0, 'WITHSCORES')
                    return math.max(1, tonumber(oldest[2]) + 60000 - now)
                end
                redis.call('ZADD', KEYS[1], now, ARGV[2])
                redis.call('PEXPIRE', KEYS[1], 60000)
                return 0
            "#,
            )
            .key(format!("{}:budget", self.namespace))
            .arg(self.limit)
            .arg(Uuid::new_v4().to_string())
            .invoke_async(&mut connection)
            .await
            .map_err(|_| ())
        })
        .await?;
        if retry_ms > 0 {
            Err(ControlError::RateLimited((retry_ms as u64).div_ceil(1000)))
        } else {
            Ok(())
        }
    }

    /// Load(true) must check durable storage after lease acquisition, even when follower
    /// Load(false) calls throttle durable reads. Fetch must persist before completing.
    /// No Redis connection is held while a follower sleeps. The calling Rocket guard
    /// retains its database pool slot until the request ends, including bounded waiting.
    pub(super) async fn get_or_fetch<T, Load, LoadFuture, Fetch, FetchFuture>(
        &self,
        camp: Uuid,
        mut load: Load,
        fetch: Fetch,
    ) -> Result<T, ControlError>
    where
        Load: FnMut(bool) -> LoadFuture,
        LoadFuture: Future<Output = Result<Option<T>, ControlError>>,
        Fetch: FnOnce() -> FetchFuture,
        FetchFuture: Future<Output = Result<T, ControlError>>,
    {
        let deadline = Instant::now() + WAIT;
        let lease = loop {
            if let Some(value) =
                timeout_at(deadline.min(Instant::now() + REDIS_TIMEOUT), load(false))
                    .await
                    .map_err(|_| ControlError::Unavailable)??
            {
                return Ok(value);
            }
            if let Some(lease) = timeout_at(deadline, self.acquire(camp))
                .await
                .map_err(|_| ControlError::Unavailable)??
            {
                break lease;
            }
            if Instant::now() >= deadline {
                return Err(ControlError::Unavailable);
            }
            sleep(Duration::from_millis(250)).await;
        };
        let result = timeout(WORK_TIMEOUT, async {
            // Another replica can have saved between the first cache read and acquisition.
            if let Some(value) = load(true).await? {
                return Ok(value);
            }
            self.reserve().await?;
            fetch().await
        })
        .await
        .unwrap_or(Err(ControlError::Unavailable));
        // A crashed/cancelled owner is recovered by expiry. Never delete a replacement lease.
        let _ = self.release(&lease).await;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };

    fn pool(url: &str) -> Pool {
        deadpool_redis::Config::from_url(url)
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .unwrap()
    }
    fn coordinator(pool: Pool, namespace: &str, limit: u32) -> Coordinator {
        Coordinator {
            pool,
            namespace: namespace.to_owned(),
            limit,
        }
    }
    async fn cleanup(control: &Coordinator, camps: &[Uuid]) {
        let mut connection = control.pool.get().await.unwrap();
        let mut command = redis::cmd("DEL");
        command.arg(format!("{}:budget", control.namespace));
        for camp in camps {
            command.arg(format!("{}:lease:{camp}", control.namespace));
        }
        let _: i64 = command.query_async(&mut connection).await.unwrap();
    }

    #[rocket::async_test]
    async fn cache_hit_needs_no_redis_and_does_not_call_provider() {
        let control = coordinator(pool("redis://127.0.0.1:1/"), "unreachable", 1);
        let calls = AtomicUsize::new(0);
        let value = control
            .get_or_fetch(
                Uuid::new_v4(),
                |_| async { Ok(Some(42)) },
                || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(0)
                },
            )
            .await
            .unwrap();
        assert_eq!(value, 42);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[rocket::async_test]
    async fn unavailable_coordination_is_bounded_and_never_calls_provider() {
        let control = coordinator(pool("redis://127.0.0.1:1/"), "unreachable", 1);
        let calls = AtomicUsize::new(0);
        let started = Instant::now();
        let result = control
            .get_or_fetch(
                Uuid::new_v4(),
                |_| async { Ok(None::<u32>) },
                || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(42)
                },
            )
            .await;
        assert_eq!(result, Err(ControlError::Unavailable));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_FORECAST_REDIS_URL"]
    async fn independent_replica_pools_share_one_provider_call() {
        let url = std::env::var("TEST_FORECAST_REDIS_URL").expect("Set isolated Redis URL");
        let pools = [pool(&url), pool(&url), pool(&url)];
        let namespace = format!("test:camping:{}", Uuid::new_v4());
        let camp = Uuid::new_v4();
        let cache = Arc::new(Mutex::new(None::<u32>));
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(rocket::tokio::sync::Barrier::new(18));
        let mut tasks = Vec::new();
        for index in 0..18 {
            let control = coordinator(pools[index % 3].clone(), &namespace, 1);
            let read_cache = cache.clone();
            let write_cache = cache.clone();
            let calls = calls.clone();
            let barrier = barrier.clone();
            tasks.push(rocket::tokio::spawn(async move {
                barrier.wait().await;
                control
                    .get_or_fetch(
                        camp,
                        |_| {
                            let cache = read_cache.clone();
                            async move { Ok(*cache.lock().unwrap()) }
                        },
                        || async move {
                            calls.fetch_add(1, Ordering::SeqCst);
                            sleep(Duration::from_millis(150)).await;
                            *write_cache.lock().unwrap() = Some(42);
                            Ok(42)
                        },
                    )
                    .await
            }));
        }
        let mut results = Vec::new();
        for task in tasks {
            results.push(task.await.unwrap());
        }
        cleanup(&coordinator(pools[0].clone(), &namespace, 1), &[camp]).await;
        assert!(results.iter().all(|value| *value == Ok(42)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_FORECAST_REDIS_URL"]
    async fn failed_cache_publication_still_rechecks_durable_data_after_acquiring_lease() {
        let url = std::env::var("TEST_FORECAST_REDIS_URL").expect("Set isolated Redis URL");
        let pools = [pool(&url), pool(&url), pool(&url)];
        let namespace = format!("test:camping:{}", Uuid::new_v4());
        let camp = Uuid::new_v4();
        let cache = Arc::new(Mutex::new(None::<u32>));
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(rocket::tokio::sync::Barrier::new(18));
        let mut tasks = Vec::new();
        for index in 0..18 {
            let control = coordinator(pools[index % 3].clone(), &namespace, 1);
            let read_cache = cache.clone();
            let write_cache = cache.clone();
            let calls = calls.clone();
            let barrier = barrier.clone();
            tasks.push(rocket::tokio::spawn(async move {
                barrier.wait().await;
                control
                    .get_or_fetch(
                        camp,
                        |force_durable| {
                            let cache = read_cache.clone();
                            // Simulate failed Redis cache publication and a follower's
                            // one-second durable-read throttle. Only an owner's forced
                            // recheck can observe the persisted result during this race.
                            async move {
                                Ok(if force_durable {
                                    *cache.lock().unwrap()
                                } else {
                                    None
                                })
                            }
                        },
                        || async move {
                            calls.fetch_add(1, Ordering::SeqCst);
                            sleep(Duration::from_millis(10)).await;
                            *write_cache.lock().unwrap() = Some(42);
                            Ok(42)
                        },
                    )
                    .await
            }));
        }
        let mut results = Vec::new();
        for task in tasks {
            results.push(task.await.unwrap());
        }
        cleanup(&coordinator(pools[0].clone(), &namespace, 1), &[camp]).await;
        assert!(results.iter().all(|value| *value == Ok(42)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_FORECAST_REDIS_URL"]
    async fn shared_budget_blocks_other_camps_but_not_cache_hits() {
        let url = std::env::var("TEST_FORECAST_REDIS_URL").expect("Set isolated Redis URL");
        let namespace = format!("test:camping:{}", Uuid::new_v4());
        let first = coordinator(pool(&url), &namespace, 1);
        let replica = coordinator(pool(&url), &namespace, 1);
        let camps = [Uuid::new_v4(), Uuid::new_v4()];
        let calls = AtomicUsize::new(0);
        let result = first
            .get_or_fetch(
                camps[0],
                |_| async { Ok(None::<u32>) },
                || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(42)
                },
            )
            .await;
        let denied = replica
            .get_or_fetch(
                camps[1],
                |_| async { Ok(None::<u32>) },
                || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(0)
                },
            )
            .await;
        let cached = replica
            .get_or_fetch(
                camps[0],
                |_| async { Ok(Some(42)) },
                || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(0)
                },
            )
            .await;
        cleanup(&first, &camps).await;
        assert_eq!(result, Ok(42));
        assert!(matches!(denied, Err(ControlError::RateLimited(1..=60))));
        assert_eq!(cached, Ok(42));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_FORECAST_REDIS_URL"]
    async fn concurrent_camps_never_exceed_shared_account_budget() {
        let url = std::env::var("TEST_FORECAST_REDIS_URL").expect("Set isolated Redis URL");
        let namespace = format!("test:camping:{}", Uuid::new_v4());
        let pools = [pool(&url), pool(&url), pool(&url)];
        let calls = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(rocket::tokio::sync::Barrier::new(24));
        let camps: Vec<_> = (0..24).map(|_| Uuid::new_v4()).collect();
        let mut tasks = Vec::new();
        for (index, camp) in camps.iter().copied().enumerate() {
            let control = coordinator(pools[index % 3].clone(), &namespace, 5);
            let calls = calls.clone();
            let barrier = barrier.clone();
            tasks.push(rocket::tokio::spawn(async move {
                barrier.wait().await;
                control
                    .get_or_fetch(
                        camp,
                        |_| async { Ok(None::<u32>) },
                        || async move {
                            calls.fetch_add(1, Ordering::SeqCst);
                            Ok(42)
                        },
                    )
                    .await
            }));
        }
        let mut results = Vec::new();
        for task in tasks {
            results.push(task.await.unwrap());
        }
        cleanup(&coordinator(pools[0].clone(), &namespace, 5), &camps).await;
        assert_eq!(calls.load(Ordering::SeqCst), 5);
        assert_eq!(
            results.iter().filter(|result| **result == Ok(42)).count(),
            5
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(ControlError::RateLimited(1..=60))))
                .count(),
            19
        );
    }

    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_FORECAST_REDIS_URL"]
    async fn expired_owner_cannot_release_replacement_and_failures_unlock() {
        let url = std::env::var("TEST_FORECAST_REDIS_URL").expect("Set isolated Redis URL");
        let namespace = format!("test:camping:{}", Uuid::new_v4());
        let control = coordinator(pool(&url), &namespace, 5);
        let camp = Uuid::new_v4();
        let old = control.acquire(camp).await.unwrap().unwrap();
        let mut connection = control.pool.get().await.unwrap();
        let _: i64 = redis::cmd("PEXPIRE")
            .arg(&old.key)
            .arg(1)
            .query_async(&mut connection)
            .await
            .unwrap();
        drop(connection);
        sleep(Duration::from_millis(20)).await;
        let replacement = control.acquire(camp).await.unwrap().unwrap();
        control.release(&old).await.unwrap();
        assert!(control.acquire(camp).await.unwrap().is_none());
        control.release(&replacement).await.unwrap();
        let failed = control
            .get_or_fetch(
                camp,
                |_| async { Ok(None::<u32>) },
                || async { Err(ControlError::Unavailable) },
            )
            .await;
        let next = control.acquire(camp).await.unwrap();
        cleanup(&control, &[camp]).await;
        assert_eq!(failed, Err(ControlError::Unavailable));
        assert!(next.is_some());
    }
}
