//! Best-effort cache of durable normalized snapshots; no stay/user data is cached.
use super::{usable_snapshot, ForecastSlot, Location, Snapshot, SnapshotLocation, FRESH_MINUTES};
use chrono::{DateTime, Duration, Utc};
use deadpool_redis::Pool;
use rocket::tokio::time::timeout;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration as Timeout;
use uuid::Uuid;

const MAX_BYTES: usize = 512_000;
#[derive(Serialize, Deserialize)]
struct Entry {
    campsite_id: Uuid,
    fetched_at_ms: i64,
    snapshot: Snapshot,
}

pub(super) struct SnapshotCache {
    pool: Pool,
    key: String,
    camp: Uuid,
    location: SnapshotLocation,
}

pub(super) fn valid(
    snapshot: &Snapshot,
    location: &Location,
    now: DateTime<Utc>,
    minutes: i64,
) -> bool {
    snapshot.location
        == Some(SnapshotLocation {
            latitude: location.latitude,
            longitude: location.longitude,
        })
        && usable_snapshot(snapshot, now, minutes)
        && !snapshot.slots.is_empty()
        && snapshot.slots.len() <= 48
        && snapshot.slots.iter().all(|slot| {
            valid_slot(slot)
                && slot.timestamp >= snapshot.fetched_at
                && slot.timestamp <= snapshot.fetched_at + Duration::days(5) + Duration::minutes(5)
        })
        && snapshot
            .slots
            .windows(2)
            .all(|pair| pair[0].timestamp < pair[1].timestamp)
}
fn valid_slot(slot: &ForecastSlot) -> bool {
    slot.temperature_c.is_finite()
        && (-100.0..=70.0).contains(&slot.temperature_c)
        && slot.wind_m_s.is_finite()
        && slot.wind_m_s >= 0.0
        && slot.gust_m_s.is_none_or(|v| v.is_finite() && v >= 0.0)
        && slot.rain_mm_3h.is_finite()
        && slot.rain_mm_3h >= 0.0
        && slot.snow_mm_3h.is_finite()
        && slot.snow_mm_3h >= 0.0
        && slot.precipitation_probability.is_finite()
        && (0.0..=1.0).contains(&slot.precipitation_probability)
        && slot.description.len() <= 1000
        && !slot.weather_ids.is_empty()
        && slot.thunderstorm == slot.weather_ids.iter().any(|id| (200..300).contains(id))
}
impl SnapshotCache {
    pub(super) fn new(pool: Pool, camp: Uuid, location: &Location) -> Self {
        let hash = Sha256::digest(
            format!("{:.15}:{:.15}", location.latitude, location.longitude).as_bytes(),
        );
        Self {
            pool,
            camp,
            location: SnapshotLocation {
                latitude: location.latitude,
                longitude: location.longitude,
            },
            key: format!("camping:forecast:snapshot:v1:{camp}:{hash:x}"),
        }
    }
    fn location(&self) -> Location {
        Location {
            latitude: self.location.latitude,
            longitude: self.location.longitude,
        }
    }
    pub(super) async fn load(&self) -> Option<Snapshot> {
        timeout(Timeout::from_secs(1), async {
            let mut connection = self.pool.get().await.ok()?;
            // Reject oversized values atomically on the server before transferring them.
            let bytes: Option<Vec<u8>> = redis::Script::new("if redis.call('STRLEN',KEYS[1]) > tonumber(ARGV[1]) then redis.call('DEL',KEYS[1]); return false end return redis.call('GET',KEYS[1])")
                .key(&self.key).arg(MAX_BYTES).invoke_async(&mut connection).await.ok()?;
            let bytes = bytes?;
            let entry = serde_json::from_slice::<Entry>(&bytes).ok().filter(|entry|
                entry.campsite_id == self.camp
                && entry.fetched_at_ms == entry.snapshot.fetched_at.timestamp_millis()
                && valid(&entry.snapshot,&self.location(),Utc::now(),FRESH_MINUTES));
            if let Some(entry) = entry {return Some(entry.snapshot);}
            // A corrupt value must not poison future publication. Compare exact bytes so
            // cleanup never deletes a newer valid snapshot published during validation.
            let _: Result<i64, _> = redis::Script::new("if redis.call('GET',KEYS[1]) == ARGV[1] then return redis.call('DEL',KEYS[1]) end return 0")
                .key(&self.key).arg(bytes).invoke_async(&mut connection).await;
            None
        }).await.ok().flatten()
    }
    pub(super) async fn store(&self, snapshot: &Snapshot) {
        if !valid(snapshot, &self.location(), Utc::now(), FRESH_MINUTES) {
            return;
        }
        let Ok(document) = serde_json::to_vec(&Entry {
            campsite_id: self.camp,
            fetched_at_ms: snapshot.fetched_at.timestamp_millis(),
            snapshot: snapshot.clone(),
        }) else {
            return;
        };
        if document.len() > MAX_BYTES {
            return;
        }
        // Millisecond absolute expiry and monotonic publication. An older slow writer cannot
        // replace a newer fetch or extend its expiry. No separate metadata keys can drift.
        let _ = timeout(Timeout::from_secs(1), async {
            let mut connection = self.pool.get().await.map_err(|_| ())?;
            redis::Script::new(r#"
                local old = false
                if redis.call('STRLEN',KEYS[1]) <= 512000 then old = redis.call('GET',KEYS[1]) end
                if old then
                    local ok, entry = pcall(cjson.decode,old)
                    if ok and type(entry) == 'table' and type(entry.fetched_at_ms) == 'number' then
                        if entry.fetched_at_ms >= tonumber(ARGV[2]) then return 0 end
                    end
                end
                local clock = redis.call('TIME')
                if tonumber(ARGV[3]) <= clock[1] * 1000 + math.floor(clock[2] / 1000) then return 0 end
                redis.call('SET',KEYS[1],ARGV[1],'PXAT',ARGV[3])
                return 1
            "#).key(&self.key).arg(document).arg(snapshot.fetched_at.timestamp_millis())
                .arg((snapshot.fetched_at + Duration::minutes(FRESH_MINUTES)).timestamp_millis())
                .invoke_async::<i64>(&mut connection).await.map_err(|_| ())
        }).await;
    }
    #[cfg(test)]
    pub(super) async fn clear(&self) {
        let mut connection = self.pool.get().await.unwrap();
        let _: i64 = redis::cmd("DEL")
            .arg(&self.key)
            .query_async(&mut connection)
            .await
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(now: DateTime<Utc>, location: &Location) -> Snapshot {
        Snapshot {
            fetched_at: now - Duration::minutes(10),
            location: Some(SnapshotLocation {
                latitude: location.latitude,
                longitude: location.longitude,
            }),
            slots: vec![ForecastSlot {
                timestamp: now + Duration::hours(2),
                temperature_c: 20.0,
                weather_ids: vec![800],
                description: "Clear".into(),
                rain_mm_3h: 0.0,
                snow_mm_3h: 0.0,
                precipitation_probability: 0.0,
                wind_m_s: 2.0,
                gust_m_s: None,
                thunderstorm: false,
            }],
        }
    }
    #[test]
    fn location_and_age_must_be_verifiable() {
        let now = Utc::now();
        let location = Location {
            latitude: 44.8,
            longitude: 20.4,
        };
        let mut snapshot = fixture(now, &location);
        assert!(valid(&snapshot, &location, now, FRESH_MINUTES));
        assert!(!valid(
            &snapshot,
            &Location {
                latitude: 44.9,
                longitude: 20.4
            },
            now,
            FRESH_MINUTES
        ));
        snapshot.location = None;
        assert!(!valid(&snapshot, &location, now, 60));
        snapshot = fixture(now, &location);
        snapshot.fetched_at = now - Duration::minutes(16);
        assert!(!valid(&snapshot, &location, now, FRESH_MINUTES));
        assert!(valid(&snapshot, &location, now, 60));
        snapshot.slots[0].rain_mm_3h = -1.0;
        assert!(!valid(&snapshot, &location, now, 60));
    }
    #[rocket::async_test]
    #[ignore = "requires isolated TEST_FORECAST_REDIS_URL"]
    async fn absolute_expiry_isolation_corruption_and_monotonic_publish() {
        let pool =
            deadpool_redis::Config::from_url(std::env::var("TEST_FORECAST_REDIS_URL").unwrap())
                .create_pool(Some(deadpool_redis::Runtime::Tokio1))
                .unwrap();
        let now = Utc::now();
        let location = Location {
            latitude: 44.8,
            longitude: 20.4,
        };
        let id = Uuid::new_v4();
        let cache = SnapshotCache::new(pool.clone(), id, &location);
        let mut snapshot = fixture(now, &location);
        cache.store(&snapshot).await;
        assert!(cache.load().await.is_some());
        let mut connection = pool.get().await.unwrap();
        let ttl: i64 = redis::cmd("PTTL")
            .arg(&cache.key)
            .query_async(&mut connection)
            .await
            .unwrap();
        assert!((295_000..=300_000).contains(&ttl), "remaining TTL {ttl}");
        assert!(SnapshotCache::new(pool.clone(), Uuid::new_v4(), &location)
            .load()
            .await
            .is_none());
        assert!(SnapshotCache::new(
            pool.clone(),
            id,
            &Location {
                latitude: 44.9,
                longitude: 20.4
            }
        )
        .load()
        .await
        .is_none());
        let old = snapshot.clone();
        snapshot.fetched_at = now - Duration::minutes(5);
        cache.store(&snapshot).await;
        cache.store(&old).await;
        assert_eq!(cache.load().await.unwrap().fetched_at, snapshot.fetched_at);
        let _: () = redis::cmd("SET")
            .arg(&cache.key)
            .arg("bad json")
            .query_async(&mut connection)
            .await
            .unwrap();
        assert!(cache.load().await.is_none());
        cache.store(&snapshot).await;
        assert!(cache.load().await.is_some());
        let _: () = redis::cmd("SET")
            .arg(&cache.key)
            .arg(vec![b'x'; MAX_BYTES + 1])
            .query_async(&mut connection)
            .await
            .unwrap();
        assert!(cache.load().await.is_none());
        for corruption in 0..3 {
            let mut entry = serde_json::to_value(Entry {
                campsite_id: id,
                fetched_at_ms: snapshot.fetched_at.timestamp_millis(),
                snapshot: snapshot.clone(),
            })
            .unwrap();
            match corruption {
                0 => entry["campsite_id"] = serde_json::json!(Uuid::new_v4()),
                1 => entry["fetched_at_ms"] = serde_json::json!(i64::MAX),
                _ => {
                    entry["snapshot"]["slots"][0]["timestamp"] =
                        serde_json::json!(now + Duration::days(100))
                }
            }
            let _: () = redis::cmd("SET")
                .arg(&cache.key)
                .arg(entry.to_string())
                .query_async(&mut connection)
                .await
                .unwrap();
            assert!(cache.load().await.is_none());
            cache.store(&snapshot).await;
            assert!(cache.load().await.is_some());
        }
        cache.clear().await;
    }
}
