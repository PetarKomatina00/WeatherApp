use deadpool_redis::Pool;
use std::time::Duration;
use uuid::Uuid;

pub struct RedisLease {
    key: String,
    token: String,
}

impl RedisLease {
    /// Publish and unlock atomically, only while this lease is ours.
    pub async fn publish(
        &self,
        pool: &Pool,
        target_key: &str,
        value: &str,
        clear_key: &str,
        ttl: Duration,
    ) -> Result<bool, String> {
        let ttl_ms = i64::try_from(ttl.as_millis())
            .map_err(|_| "Result duration is too large".to_owned())?;
        if ttl_ms == 0 {
            return Err("Result duration must be positive".into());
        }
        let mut connection = pool
            .get()
            .await
            .map_err(|_| "Redis unavailable".to_owned())?;
        let published: i64 = redis::Script::new(
            r#"
            if redis.call('GET', KEYS[1]) ~= ARGV[1] then return 0 end
            redis.call('SET', KEYS[2], ARGV[2], 'PX', ARGV[3])
            redis.call('DEL', KEYS[3])
            redis.call('DEL', KEYS[1])
            return 1
        "#,
        )
        .key(&self.key)
        .key(target_key)
        .key(clear_key)
        .arg(&self.token)
        .arg(value)
        .arg(ttl_ms)
        .invoke_async(&mut connection)
        .await
        .map_err(|_| "Redis publication failed".to_owned())?;
        Ok(published == 1)
    }

    pub async fn try_acquire(
        pool: &Pool,
        key: &str,
        ttl: Duration,
    ) -> Result<Option<Self>, String> {
        let ttl_ms =
            i64::try_from(ttl.as_millis()).map_err(|_| "Lease duration is too large".to_owned())?;

        if ttl_ms == 0 {
            return Err("Lease duration must be at least one millisecond".to_owned());
        }
        let mut connection = pool
            .get()
            .await
            .map_err(|error| format!("Failed to get Redis connection: {error}"))?;

        // Ownership belongs to this acquisition, not permanently to a server.
        // After expiry, the same city may have a new owner with a different token.
        let token = Uuid::new_v4().to_string();

        //NX: Only set the key if it does not already exist.
        //PX: Set the specified expire time, in milliseconds.
        let acquired: Option<String> = redis::cmd("SET")
            .arg(key)
            .arg(&token)
            .arg("NX")
            .arg("PX")
            .arg(ttl_ms)
            .query_async(&mut connection)
            .await
            .map_err(|error| format!("Failed to acquire Redis lease: {error}"))?;

        Ok(acquired.map(|_| Self {
            key: key.to_owned(),
            token,
        }))
    }
    pub async fn release(&self, pool: &Pool) -> Result<bool, String> {
        let mut connection = pool
            .get()
            .await
            .map_err(|error| format!("Failed to get Redis connection: {error}"))?;

        // Compare-and-delete must be atomic. Separate GET and DEL commands could
        // delete a replacement owner's lease if ours expires between commands.
        let script = redis::Script::new(
            r#"
            if redis.call("GET", KEYS[1]) == ARGV[1] then
                return redis.call("DEL", KEYS[1])
            end
            return 0
            "#,
        );

        let deleted: i64 = script
            .key(&self.key)
            .arg(&self.token)
            .invoke_async(&mut connection)
            .await
            .map_err(|error| format!("Failed to release Redis lease: {error}"))?;

        Ok(deleted == 1)
    }
}
