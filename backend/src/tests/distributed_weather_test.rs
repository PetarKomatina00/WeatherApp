use crate::redis_utility::distributed_weather::get_or_fetch_weather;
use deadpool_redis::{Config, Pool, Runtime};
use shared::WeatherData;
use std::{
    env,
    sync::atomic::{AtomicUsize, Ordering},
};
use uuid::Uuid;

fn test_pool(url: &str) -> Pool {
    Config::from_url(url)
        .create_pool(Some(Runtime::Tokio1))
        .expect("Failed to create test Redis pool")
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn three_independent_clients_share_one_provider_call() {
    use std::{sync::Arc, time::Duration};
    let url = env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL");
    let pools = [test_pool(&url), test_pool(&url), test_pool(&url)];
    let city = format!("test-weather-{}", Uuid::new_v4());
    let calls = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(rocket::tokio::sync::Barrier::new(30));
    let mut tasks = Vec::new();
    for index in 0..30 {
        let pool = pools[index % 3].clone();
        let city = city.clone();
        let calls = calls.clone();
        let barrier = barrier.clone();
        tasks.push(rocket::tokio::spawn(async move {
            barrier.wait().await;
            get_or_fetch_weather(&pool, &city, || async {
                calls.fetch_add(1, Ordering::SeqCst);
                rocket::tokio::time::sleep(Duration::from_millis(150)).await;
                Ok(WeatherData {
                    name: "Shared result".into(),
                    ..WeatherData::default()
                })
            })
            .await
        }));
    }
    let mut results = Vec::new();
    for task in tasks {
        results.push(task.await.unwrap());
    }
    let mut connection = pools[0].get().await.unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(&city)
        .arg(format!("flight:weather:{city}"))
        .arg(format!("flight:weather:error:{city}"))
        .query_async(&mut connection)
        .await
        .unwrap();
    for result in results {
        assert_eq!(result.unwrap().name, "Shared result");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn cache_hit_returns_cached_weather_without_calling_provider() {
    let url = env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL before running this test");

    let pool = test_pool(&url);
    let city = format!("test-weather-{}", Uuid::new_v4());

    let expected = WeatherData {
        name: "Cached London".to_owned(),
        ..WeatherData::default()
    };

    let mut connection = pool.get().await.expect("Test Redis must be reachable");

    let _: String = redis::cmd("SET")
        .arg(&city)
        .arg(serde_json::to_string(&expected).unwrap())
        .arg("PX")
        .arg(30_000_i64)
        .query_async(&mut connection)
        .await
        .expect("Failed to populate the test cache");

    let provider_calls = AtomicUsize::new(0);

    let result = get_or_fetch_weather(&pool, &city, || async {
        provider_calls.fetch_add(1, Ordering::Relaxed);
        Ok(WeatherData::default())
    })
    .await;

    // Remove only this test's unique cache key.
    let _: usize = redis::cmd("DEL")
        .arg(&city)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test cache");

    assert_eq!(
        result.expect("Cache lookup failed"),
        expected,
        "The response must contain the cached weather"
    );

    assert_eq!(
        provider_calls.load(Ordering::Relaxed),
        0,
        "A cache hit must not call the provider"
    );
}

use crate::redis_utility::{
    distributed_weather::{get_with_options, WeatherOptions},
    redis_lease::RedisLease,
};
use rocket::tokio::sync::{Barrier, Notify};
use std::{sync::Arc, time::Duration};

async fn clean(pool: &Pool, city: &str) {
    let mut connection = pool.get().await.unwrap();
    let _: usize = redis::cmd("DEL")
        .arg(city)
        .arg(format!("flight:weather:{city}"))
        .arg(format!("flight:weather:error:{city}"))
        .query_async(&mut connection)
        .await
        .unwrap();
}

fn fast_options() -> WeatherOptions {
    WeatherOptions {
        lease: Duration::from_millis(400),
        provider_timeout: Duration::from_millis(200),
        request_timeout: Duration::from_secs(2),
        poll_interval: Duration::from_millis(5),
        ..WeatherOptions::default()
    }
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn followers_wait_for_publication_and_normalize_city_names() {
    let url = env::var("TEST_REDIS_URL").unwrap();
    let pool = test_pool(&url);
    let city = format!("test-weather-{}", Uuid::new_v4());
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let leader = {
        let (pool, city, entered, release) =
            (pool.clone(), city.clone(), entered.clone(), release.clone());
        rocket::tokio::spawn(async move {
            get_or_fetch_weather(&pool, &city, || async {
                entered.notify_one();
                release.notified().await;
                Ok(WeatherData::default())
            })
            .await
        })
    };
    entered.notified().await;
    let mut followers = Vec::new();
    for variant in [city.to_uppercase(), format!(" {city} ")] {
        let pool = test_pool(&url);
        followers.push(rocket::tokio::spawn(async move {
            get_or_fetch_weather(&pool, &variant, || async {
                panic!("Follower must not call its provider")
            })
            .await
        }));
    }
    rocket::tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(followers.iter().all(|task| !task.is_finished()));
    release.notify_one();
    assert_eq!(leader.await.unwrap().unwrap(), WeatherData::default());
    for task in followers {
        assert_eq!(task.await.unwrap().unwrap(), WeatherData::default());
    }
    clean(&pool, &city).await;
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn different_cities_fetch_concurrently() {
    let url = env::var("TEST_REDIS_URL").unwrap();
    let pool = test_pool(&url);
    let city_a = format!("test-weather-{}", Uuid::new_v4());
    let city_b = format!("test-weather-{}", Uuid::new_v4());
    let barrier = Barrier::new(2);
    let results = rocket::tokio::time::timeout(Duration::from_secs(2), async {
        rocket::tokio::join!(
            get_or_fetch_weather(&pool, &city_a, || async {
                barrier.wait().await;
                Ok(WeatherData::default())
            }),
            get_or_fetch_weather(&pool, &city_b, || async {
                barrier.wait().await;
                Ok(WeatherData::default())
            }),
        )
    })
    .await;
    clean(&pool, &city_a).await;
    clean(&pool, &city_b).await;
    let (a, b) = results.expect("Different cities must not serialize behind one global lock");
    assert!(a.is_ok() && b.is_ok());
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn provider_failure_is_shared_without_a_retry_stampede() {
    let url = env::var("TEST_REDIS_URL").unwrap();
    let pool = test_pool(&url);
    let city = format!("test-weather-{}", Uuid::new_v4());
    let calls = AtomicUsize::new(0);
    let fetch = || async {
        calls.fetch_add(1, Ordering::SeqCst);
        rocket::tokio::time::sleep(Duration::from_millis(50)).await;
        Err("Mock provider failed".to_owned())
    };
    let (a, b, c) = rocket::tokio::join!(
        get_or_fetch_weather(&pool, &city, fetch),
        get_or_fetch_weather(&pool, &city, fetch),
        get_or_fetch_weather(&pool, &city, fetch),
    );
    clean(&pool, &city).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    for result in [a, b, c] {
        assert_eq!(result.unwrap_err(), "Mock provider failed");
    }
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn provider_timeout_is_shared_and_unlocks() {
    let pool = test_pool(&env::var("TEST_REDIS_URL").unwrap());
    let city = format!("test-weather-{}", Uuid::new_v4());
    let result = get_with_options(
        &pool,
        &city,
        || std::future::pending::<Result<WeatherData, String>>(),
        fast_options(),
    )
    .await;
    let mut connection = pool.get().await.unwrap();
    let exists: bool = redis::cmd("EXISTS")
        .arg(format!("flight:weather:{city}"))
        .query_async(&mut connection)
        .await
        .unwrap();
    clean(&pool, &city).await;
    assert_eq!(result.unwrap_err(), "Weather provider timed out");
    assert!(!exists);
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn waiting_has_a_single_bounded_deadline() {
    let pool = test_pool(&env::var("TEST_REDIS_URL").unwrap());
    let city = format!("test-weather-{}", Uuid::new_v4());
    let lease = RedisLease::try_acquire(
        &pool,
        &format!("flight:weather:{city}"),
        Duration::from_secs(30),
    )
    .await
    .unwrap()
    .unwrap();
    let result = get_with_options(
        &pool,
        &city,
        || async { panic!("A follower must not call its provider") },
        WeatherOptions {
            request_timeout: Duration::from_millis(80),
            ..fast_options()
        },
    )
    .await;
    lease.release(&pool).await.unwrap();
    clean(&pool, &city).await;
    assert_eq!(result.unwrap_err(), "Weather request timed out");
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn cancelled_leader_expires_and_follower_can_take_over() {
    let pool = test_pool(&env::var("TEST_REDIS_URL").unwrap());
    let city = format!("test-weather-{}", Uuid::new_v4());
    let entered = Arc::new(Notify::new());
    let task = {
        let (pool, city, entered) = (pool.clone(), city.clone(), entered.clone());
        rocket::tokio::spawn(async move {
            get_with_options(
                &pool,
                &city,
                || async {
                    entered.notify_one();
                    std::future::pending::<Result<WeatherData, String>>().await
                },
                fast_options(),
            )
            .await
        })
    };
    entered.notified().await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let result = get_with_options(
        &pool,
        &city,
        || async { Ok(WeatherData::default()) },
        fast_options(),
    )
    .await;
    clean(&pool, &city).await;
    assert_eq!(result.unwrap(), WeatherData::default());
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn stale_leader_cannot_publish_or_delete_new_owners_lock() {
    let pool = test_pool(&env::var("TEST_REDIS_URL").unwrap());
    let city = format!("test-weather-{}", Uuid::new_v4());
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let task = {
        let (pool, city, entered, release) =
            (pool.clone(), city.clone(), entered.clone(), release.clone());
        rocket::tokio::spawn(async move {
            get_or_fetch_weather(&pool, &city, || async {
                entered.notify_one();
                release.notified().await;
                Ok(WeatherData::default())
            })
            .await
        })
    };
    entered.notified().await;
    let mut connection = pool.get().await.unwrap();
    let lock_key = format!("flight:weather:{city}");
    let _: String = redis::cmd("SET")
        .arg(&lock_key)
        .arg("new-owner")
        .arg("PX")
        .arg(30_000)
        .query_async(&mut connection)
        .await
        .unwrap();
    release.notify_one();
    let result = task.await.unwrap();
    let owner: Option<String> = redis::cmd("GET")
        .arg(&lock_key)
        .query_async(&mut connection)
        .await
        .unwrap();
    let cached: Option<String> = redis::cmd("GET")
        .arg(&city)
        .query_async(&mut connection)
        .await
        .unwrap();
    clean(&pool, &city).await;
    assert_eq!(result.unwrap_err(), "Weather lease ownership was lost");
    assert_eq!(owner.as_deref(), Some("new-owner"));
    assert!(cached.is_none());
}

#[rocket::async_test]
async fn redis_failure_does_not_call_provider() {
    let pool = test_pool("redis://127.0.0.1:1/");
    pool.close();
    let result = get_or_fetch_weather(&pool, "london", || async {
        panic!("Redis failure must not fall back to provider")
    })
    .await;
    assert_eq!(result.unwrap_err(), "Redis unavailable");
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn corrupt_cache_does_not_call_provider() {
    let pool = test_pool(&env::var("TEST_REDIS_URL").unwrap());
    let city = format!("test-weather-{}", Uuid::new_v4());
    let mut connection = pool.get().await.unwrap();
    let _: String = redis::cmd("SET")
        .arg(&city)
        .arg("not-json")
        .arg("PX")
        .arg(30_000)
        .query_async(&mut connection)
        .await
        .unwrap();
    let result = get_or_fetch_weather(&pool, &city, || async {
        panic!("Invalid cache must fail closed")
    })
    .await;
    clean(&pool, &city).await;
    assert_eq!(result.unwrap_err(), "Invalid cached weather data");
}

/// A counted HTTP server; no real provider, credentials, database, or Docker needed.
struct MockProvider {
    endpoint: String,
    calls: Arc<AtomicUsize>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl MockProvider {
    fn start(status: u16) -> Self {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::atomic::AtomicBool,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/weather", listener.local_addr().unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (count, done) = (calls.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(2)))
                            .unwrap();
                        let mut request = Vec::new();
                        let mut buffer = [0; 1024];
                        while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                            match stream.read(&mut buffer) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => request.extend_from_slice(&buffer[..n]),
                            }
                            if request.len() > 8192 {
                                break;
                            }
                        }
                        count.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(100));
                        let body = serde_json::to_string(&WeatherData {
                            name: "Counted HTTP provider".into(),
                            ..WeatherData::default()
                        })
                        .unwrap();
                        let response = format!("HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                        let _ = stream.write_all(response.as_bytes());
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2))
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            endpoint,
            calls,
            stop,
            thread: Some(thread),
        }
    }
}
impl Drop for MockProvider {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

#[rocket::async_test]
async fn real_http_adapter_does_not_return_default_weather_on_provider_error() {
    use crate::repositories::weather_repository::WeatherRepository;
    let provider = MockProvider::start(503);
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let error =
        WeatherRepository::fetch_from_url(&client, &provider.endpoint, "dummy-test-key", "london")
            .await
            .unwrap_err();
    assert_eq!(error, "Weather provider rejected request");
    assert!(!error.contains("dummy-test-key"));
    assert_eq!(provider.calls.load(Ordering::SeqCst), 1);
}

#[rocket::async_test]
#[ignore = "Subprocess helper; invoked by three_os_processes_share_one_http_provider_call"]
async fn independent_process_worker() {
    use crate::repositories::weather_repository::WeatherRepository;
    if env::var("TEST_WEATHER_WORKER").is_err() {
        return;
    }
    let pool = test_pool(&env::var("TEST_REDIS_URL").unwrap());
    let city = env::var("TEST_WEATHER_CITY").unwrap();
    let endpoint = env::var("TEST_WEATHER_ENDPOINT").unwrap();
    let gate = std::path::PathBuf::from(env::var("TEST_WEATHER_GATE").unwrap());
    let index = env::var("TEST_WEATHER_WORKER").unwrap();
    std::fs::write(gate.join(format!("ready-{index}")), "").unwrap();
    rocket::tokio::time::timeout(Duration::from_secs(10), async {
        while !gate.join("start").exists() {
            rocket::tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("Parent did not release the process barrier");
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let result = get_or_fetch_weather(&pool, &city, || {
        WeatherRepository::fetch_from_url(&client, &endpoint, "dummy-test-key", &city)
    })
    .await
    .unwrap();
    assert_eq!(result.name, "Counted HTTP provider");
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn three_os_processes_share_one_http_provider_call() {
    use std::process::{Command, Stdio};
    let redis_url = env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL");
    let pool = test_pool(&redis_url);
    let city = format!("test-weather-{}", Uuid::new_v4());
    let provider = MockProvider::start(200);
    let gate = std::env::temp_dir().join(format!("weather-flight-{}", Uuid::new_v4()));
    std::fs::create_dir(&gate).unwrap();
    let mut children = Vec::new();
    for index in 0..3 {
        children.push(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::distributed_weather_test::independent_process_worker",
                    "--ignored",
                ])
                .env("TEST_REDIS_URL", &redis_url)
                .env("TEST_WEATHER_CITY", &city)
                .env("TEST_WEATHER_ENDPOINT", &provider.endpoint)
                .env("TEST_WEATHER_GATE", &gate)
                .env("TEST_WEATHER_WORKER", index.to_string())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }
    let ready = rocket::tokio::time::timeout(Duration::from_secs(8), async {
        while !(0..3).all(|index| gate.join(format!("ready-{index}")).exists()) {
            rocket::tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    if ready.is_err() {
        for child in &mut children {
            let _ = child.kill();
        }
    }
    std::fs::write(gate.join("start"), "").unwrap();
    let mut outputs = Vec::new();
    for mut child in children {
        let deadline = std::time::Instant::now() + Duration::from_secs(25);
        while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
            rocket::tokio::time::sleep(Duration::from_millis(10)).await;
        }
        if child.try_wait().unwrap().is_none() {
            let _ = child.kill();
        }
        outputs.push(child.wait_with_output().unwrap());
    }
    clean(&pool, &city).await;
    std::fs::remove_dir_all(gate).unwrap();
    assert!(ready.is_ok(), "Worker processes did not become ready");
    for output in outputs {
        assert!(
            output.status.success(),
            "Worker failed: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        1,
        "Three independent OS processes must share one provider request"
    );
}
