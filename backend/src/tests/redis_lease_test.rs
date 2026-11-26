use crate::redis_utility::redis_lease::RedisLease;
use deadpool_redis::{Config, Pool, Runtime};
use std::{env, time::Duration};
use uuid::Uuid;

fn test_pool(url: &str) -> Pool {
    Config::from_url(url)
        .create_pool(Some(Runtime::Tokio1))
        .expect("Failed to create test Redis pool")
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn concurrent_attempts_for_same_key_have_one_owner() {
    let url = env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL before running this test");

    let first_pool = test_pool(&url);
    let second_pool = test_pool(&url);

    let key = format!("test:weather-flight:{}", Uuid::new_v4());
    let ttl = Duration::from_secs(30);

    let mut connection = first_pool
        .get()
        .await
        .expect("Test Redis must be reachable");

    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .expect("Test Redis must respond before testing lease behavior");

    assert_eq!(pong, "PONG");

    let (first, second) = rocket::tokio::join!(
        RedisLease::try_acquire(&first_pool, &key, ttl),
        RedisLease::try_acquire(&second_pool, &key, ttl),
    );

    // Remove only the unique key created for this test.
    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test key");

    let first = first.expect("First acquisition attempt failed");
    let second = second.expect("Second acquisition attempt failed");

    let owners = usize::from(first.is_some()) + usize::from(second.is_some());

    assert_eq!(owners, 1, "Exactly one attempt must acquire the lease");
}

#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn stale_owner_cannot_release_another_owners_lease() {
    let url = env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL before running this test");

    let pool = test_pool(&url);
    let key = format!("test:weather-flight:{}", Uuid::new_v4());
    let ttl = Duration::from_secs(30);

    let old_lease = RedisLease::try_acquire(&pool, &key, ttl)
        .await
        .expect("Failed to acquire the original lease")
        .expect("The unique test key should be available");

    let mut connection = pool.get().await.expect("Test Redis must be reachable");

    let new_owner_token = Uuid::new_v4().to_string();

    // Simulate a new owner replacing an expired lease.
    let _: String = redis::cmd("SET")
        .arg(&key)
        .arg(&new_owner_token)
        .arg("PX")
        .arg(30_000_u64)
        .query_async(&mut connection)
        .await
        .expect("Failed to simulate the new owner");

    let release_result = old_lease.release(&pool).await;

    let stored_token: Option<String> = redis::cmd("GET")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to read the current owner");

    // Clean up only this test's unique key.
    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test key");

    assert!(
        !release_result.expect("Release operation failed"),
        "The stale owner must not report a successful release"
    );

    assert_eq!(
        stored_token.as_deref(),
        Some(new_owner_token.as_str()),
        "The new owner's lease must remain unchanged"
    );
}
#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn owner_releases_lease_and_second_release_returns_false() {
    let url = env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL before running this test");

    let pool = test_pool(&url);
    let key = format!("test:weather-flight:{}", Uuid::new_v4());

    let lease = RedisLease::try_acquire(&pool, &key, Duration::from_secs(30))
        .await
        .expect("Failed to acquire lease")
        .expect("The unique test key should be available");

    let first_release = lease.release(&pool).await;

    let mut connection = pool.get().await.expect("Test Redis must be reachable");

    let stored_token: Option<String> = redis::cmd("GET")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to inspect the lease key");

    let second_release = lease.release(&pool).await;

    // Clean up even if an incorrect implementation left the key behind.
    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test key");

    assert!(
        first_release.expect("First release operation failed"),
        "The owner must successfully release its lease"
    );
    assert!(
        stored_token.is_none(),
        "The released lease key must be absent"
    );
    assert!(
        !second_release.expect("Second release operation failed"),
        "Releasing an absent lease must return false"
    );
}
#[rocket::async_test]
async fn rejects_lease_duration_below_one_millisecond() {
    // No Redis connection is needed: validation must happen first.
    let pool = test_pool("redis://127.0.0.1:1/");

    for ttl in [Duration::ZERO, Duration::from_micros(500)] {
        let result =
            RedisLease::try_acquire(&pool, "test:weather-flight:invalid-duration", ttl).await;

        assert!(
            matches!(
                result,
                Err(ref message)
                    if message == "Lease duration must be at least one millisecond"
            ),
            "Invalid duration must be rejected before accessing Redis"
        );
    }
}
#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn accepts_a_positive_subsecond_duration() {
    let url = env::var("TEST_REDIS_URL")
        .expect("Set TEST_REDIS_URL before running this test");

    let pool = test_pool(&url);
    let key = format!("test:weather-flight:{}", Uuid::new_v4());

    let result = RedisLease::try_acquire(
        &pool,
        &key,
        Duration::from_millis(500),
    )
    .await;

    let mut connection = pool.get().await.unwrap();

    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test key");

    assert!(
        result
            .expect("A positive subsecond duration must be accepted")
            .is_some(),
        "The unique test key must be acquired"
    );
}
#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn different_keys_can_have_owners_at_the_same_time() {
    let url = env::var("TEST_REDIS_URL")
        .expect("Set TEST_REDIS_URL before running this test");

    let first_pool = test_pool(&url);
    let second_pool = test_pool(&url);

    let prefix = format!("test:weather-flight:{}", Uuid::new_v4());
    let first_key = format!("{prefix}:london");
    let second_key = format!("{prefix}:belgrade");
    let ttl = Duration::from_secs(30);

    let (first, second) = rocket::tokio::join!(
        RedisLease::try_acquire(&first_pool, &first_key, ttl),
        RedisLease::try_acquire(&second_pool, &second_key, ttl),
    );

    let mut connection = first_pool.get().await.unwrap();

    let _: usize = redis::cmd("DEL")
        .arg(&first_key)
        .arg(&second_key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up test keys");

    assert!(
        first.expect("First acquisition failed").is_some(),
        "The first city must have an owner"
    );
    assert!(
        second.expect("Second acquisition failed").is_some(),
        "The second city must have an independent owner"
    );
}
#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn lease_expires_and_allows_a_new_owner() {
    let url = env::var("TEST_REDIS_URL")
        .expect("Set TEST_REDIS_URL before running this test");

    let pool = test_pool(&url);
    let key = format!("test:weather-flight:{}", Uuid::new_v4());
    let ttl = Duration::from_secs(30);

    let old_lease = RedisLease::try_acquire(&pool, &key, ttl)
        .await
        .expect("Original acquisition failed")
        .expect("The unique test key must be available");

    let blocked = RedisLease::try_acquire(&pool, &key, ttl)
        .await
        .expect("Competing acquisition failed");

    assert!(blocked.is_none(), "An active lease must block another owner");

    let mut connection = pool.get().await.unwrap();

    let ttl_ms: i64 = redis::cmd("PTTL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to inspect expiration");

    assert!(
        ttl_ms > 0 && ttl_ms <= 30_000,
        "Acquisition must set a finite expiration"
    );

    // Shorten this test key's real expiration.
    let updated: bool = redis::cmd("PEXPIRE")
        .arg(&key)
        .arg(50_u64)
        .query_async(&mut connection)
        .await
        .expect("Failed to shorten expiration");

    assert!(updated);

    rocket::tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let exists: bool = redis::cmd("EXISTS")
                .arg(&key)
                .query_async(&mut connection)
                .await
                .expect("Failed to check expiration");

            if !exists {
                break;
            }

            rocket::tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("The lease did not expire within the deadline");

    let expired_release = old_lease.release(&pool).await;

    let new_owner = RedisLease::try_acquire(&pool, &key, ttl).await;

    // Cleanup happens before assertions that could fail.
    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test key");

    assert!(
        !expired_release.expect("Expired release failed"),
        "Releasing an expired lease must return false"
    );

    assert!(
        new_owner.expect("Acquisition after expiration failed").is_some(),
        "A new owner must acquire the expired lease"
    );
}
#[rocket::async_test]
async fn acquisition_returns_error_when_pool_is_closed() {
    let pool = test_pool("redis://127.0.0.1:6379/");
    pool.close();

    let result = RedisLease::try_acquire(
        &pool,
        "test:weather-flight:closed-pool",
        Duration::from_secs(30),
    )
    .await;

    assert!(
        result.is_err(),
        "Pool failure must be an error, not a lost leadership attempt"
    );
}
#[rocket::async_test]
#[ignore = "Requires a running Redis and TEST_REDIS_URL"]
async fn release_returns_error_when_pool_is_closed() {
    let url = env::var("TEST_REDIS_URL")
        .expect("Set TEST_REDIS_URL before running this test");

    let pool = test_pool(&url);
    let inspection_pool = test_pool(&url);
    let key = format!("test:weather-flight:{}", Uuid::new_v4());

    let lease = RedisLease::try_acquire(
        &pool,
        &key,
        Duration::from_secs(30),
    )
    .await
    .expect("Acquisition failed")
    .expect("The unique test key must be available");

    pool.close();

    let release_result = lease.release(&pool).await;

    let mut connection = inspection_pool.get().await.unwrap();

    let stored_token: Option<String> = redis::cmd("GET")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to inspect the lease");

    let _: usize = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut connection)
        .await
        .expect("Failed to clean up the test key");

    assert!(
        release_result.is_err(),
        "Pool failure must be reported as an error"
    );
    assert!(
        stored_token.is_some(),
        "A failed release must leave the lease to expire"
    );
}
#[rocket::async_test]
async fn rejects_duration_that_exceeds_supported_milliseconds() {
    let pool = test_pool("redis://127.0.0.1:6379/");
    pool.close();

    let result = RedisLease::try_acquire(
        &pool,
        "test:weather-flight:oversized-duration",
        Duration::MAX,
    )
    .await;

    assert!(
        matches!(
            result,
            Err(ref message) if message == "Lease duration is too large"
        ),
        "Oversized duration must be rejected before accessing Redis"
    );
}