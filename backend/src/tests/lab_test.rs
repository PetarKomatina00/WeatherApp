use crate::lab::LabState;
use deadpool_redis::{Config, Runtime};
use rocket::http::Status;
use shared::lab::CreateRun;
use uuid::Uuid;

#[rocket::async_test]
#[ignore = "Requires TEST_REDIS_URL"]
async fn run_is_private_and_rate_limited_across_instances() {
    let pool = Config::from_url(std::env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL"))
        .create_pool(Some(Runtime::Tokio1))
        .unwrap();
    let first = LabState::new(pool.clone(), "backend-1".into());
    let second = LabState::new(pool.clone(), "backend-2".into());
    let owner = format!("test-owner-{}", Uuid::new_v4());
    let input = CreateRun {
        cities: vec!["Belgrade".into()],
        requests: 10,
    };
    let run = first
        .create(&owner, input.clone())
        .await
        .expect("A valid run must be created");
    assert_eq!(second.owned(&owner, &run.id).await.unwrap(), run);
    assert_eq!(
        second.owned("another-user", &run.id).await,
        Err(Status::NotFound)
    );
    assert_eq!(
        second.create(&owner, input).await,
        Err(Status::TooManyRequests)
    );
    let mut con = pool.get().await.unwrap();
    let _: i64 = redis::cmd("DEL")
        .arg(format!("lab:run:{}", run.id))
        .arg(format!("lab:cooldown:{owner}"))
        .query_async(&mut con)
        .await
        .unwrap();
}

#[rocket::async_test]
async fn rejects_invalid_input_before_contacting_redis() {
    let pool = Config::from_url("redis://127.0.0.1:1/")
        .create_pool(Some(Runtime::Tokio1))
        .unwrap();
    let state = LabState::new(pool, "backend-1".into());
    for (city, requests) in [("", 10), ("Belgrade", 11), ("flight:weather:key", 20)] {
        assert_eq!(
            state
                .create(
                    "user",
                    CreateRun {
                        cities: vec![city.into()],
                        requests
                    }
                )
                .await,
            Err(Status::BadRequest)
        );
    }
}

#[rocket::async_test]
#[ignore = "Requires TEST_REDIS_URL"]
async fn real_events_show_one_leader_across_three_instances_and_cache_reuse() {
    use crate::redis_utility::distributed_weather::get_traced_weather;
    use shared::{lab::EventKind, WeatherData};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::Duration;
    let pool = Config::from_url(std::env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL"))
        .create_pool(Some(Runtime::Tokio1))
        .unwrap();
    let states: Vec<_> = (1..=3)
        .map(|i| Arc::new(LabState::new(pool.clone(), format!("backend-{i}"))))
        .collect();
    let owner = format!("test-events-{}", Uuid::new_v4());
    let unique: String = Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                (b'k' + c as u8 - b'0') as char
            } else {
                c
            }
        })
        .collect();
    let run = states[0]
        .create(
            &owner,
            CreateRun {
                cities: vec![format!("Lab{unique}")],
                requests: 40,
            },
        )
        .await
        .unwrap();
    let barrier = Arc::new(rocket::tokio::sync::Barrier::new(30));
    let calls = Arc::new(AtomicUsize::new(0));
    let mut tasks = Vec::new();
    for i in 1..=30 {
        let state = states[(i - 1) % 3].clone();
        let owner = owner.clone();
        let id = run.id.clone();
        let calls = calls.clone();
        let barrier = barrier.clone();
        tasks.push(rocket::tokio::spawn(async move {
            let (run, trace) = state.claim(&owner, &id, i as u32).await.unwrap();
            trace.emit(EventKind::Received).await.unwrap();
            barrier.wait().await;
            let weather = get_traced_weather(
                &state.pool,
                &run.cities[0],
                || async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    rocket::tokio::time::sleep(Duration::from_millis(150)).await;
                    Ok(WeatherData::default())
                },
                &trace,
            )
            .await
            .unwrap();
            trace.emit(EventKind::Completed).await.unwrap();
            weather
        }));
    }
    for task in tasks {
        assert_eq!(task.await.unwrap(), WeatherData::default());
    }
    let events = states[1].events(&run.id, 0).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    for (kind, count) in [
        (EventKind::Leader, 1),
        (EventKind::ProviderStarted, 1),
        (EventKind::ProviderFinished, 1),
        (EventKind::Published, 1),
        (EventKind::Completed, 30),
        (EventKind::Received, 30),
    ] {
        assert_eq!(
            events.iter().filter(|e| e.kind == kind).count(),
            count,
            "{kind:?}"
        );
    }
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == EventKind::Waiting)
            .count(),
        29
    );
    for (i, event) in events.iter().enumerate() {
        assert_eq!(event.sequence, i as u64 + 1);
    }
    assert!(events.windows(2).all(|pair| pair[0].at_ms <= pair[1].at_ms));
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == EventKind::Received)
            .map(|e| e.instance.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        3
    );
    assert!(matches!(
        states[1].claim(&owner, &run.id, 1).await,
        Err(status) if status == Status::Conflict
    ));
    assert!(matches!(
        states[1].claim(&owner, &run.id, 41).await,
        Err(status) if status == Status::BadRequest
    ));
    let (_, trace) = states[2].claim(&owner, &run.id, 31).await.unwrap();
    get_traced_weather(
        &pool,
        &run.cities[0],
        || async { panic!("Cache must prevent provider call") },
        &trace,
    )
    .await
    .unwrap();
    assert_eq!(
        states[0]
            .events(&run.id, events.len() as u64)
            .await
            .unwrap()[0]
            .kind,
        EventKind::CacheHit
    );
    let mut con = pool.get().await.unwrap();
    let mut cmd = redis::cmd("DEL");
    cmd.arg(format!("lab:run:{}", run.id))
        .arg(format!("lab:events:{}", run.id))
        .arg(format!("lab:cooldown:{owner}"))
        .arg(run.cities[0].to_ascii_lowercase());
    for i in 1..=40 {
        cmd.arg(format!("lab:claim:{}:{i}", run.id));
    }
    let _: i64 = cmd.query_async(&mut con).await.unwrap();
}

#[rocket::async_test]
async fn lab_routes_reject_unauthenticated_calls_and_legacy_bypass() {
    use rocket::{http::Header, local::asynchronous::Client};
    let pool = Config::from_url("redis://127.0.0.1:1/")
        .create_pool(Some(Runtime::Tokio1))
        .unwrap();
    let client = Client::tracked(
        rocket::build()
            .manage(LabState::new(pool, "backend-1".into()))
            .attach(crate::lab::LabHeaders)
            .mount(
                "/backend",
                routes![
                    crate::lab::session,
                    crate::lab::create_run,
                    crate::lab::run_request,
                    crate::lab::events
                ],
            ),
    )
    .await
    .unwrap();
    for method in [rocket::http::Method::Get, rocket::http::Method::Post] {
        let path = if method == rocket::http::Method::Get {
            "/backend/lab/session"
        } else {
            "/backend/lab/runs"
        };
        let response = client
            .req(method, path)
            .header(Header::new("Authorization", "Bearer secret-token"))
            .header(rocket::http::ContentType::JSON)
            .body("{\"cities\":[\"Belgrade\"],\"requests\":10}")
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Unauthorized);
        assert_eq!(
            response.headers().get_one("Cache-Control"),
            Some("private, no-store")
        );
    }
}

#[rocket::async_test]
#[ignore = "Requires TEST_REDIS_URL"]
async fn multi_city_runs_have_one_cold_result_per_uncached_city() {
    use crate::redis_utility::distributed_weather::get_traced_weather;
    use shared::{
        lab::{request_outcomes, EventKind, RequestResult},
        WeatherData,
    };
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };
    let pool = Config::from_url(std::env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL"))
        .create_pool(Some(Runtime::Tokio1))
        .unwrap();
    for (city_count, warm_first) in [(2, false), (3, false), (3, true)] {
        let states: Vec<_> = (1..=3)
            .map(|i| Arc::new(LabState::new(pool.clone(), format!("backend-{i}"))))
            .collect();
        let owner = format!("test-multi-{}", Uuid::new_v4());
        let unique: String = Uuid::new_v4()
            .simple()
            .to_string()
            .chars()
            .map(|c| {
                if c.is_ascii_digit() {
                    (b'k' + c as u8 - b'0') as char
                } else {
                    c
                }
            })
            .collect();
        let cities: Vec<_> = (0..city_count)
            .map(|i| format!("Lab{unique}{}", (b'A' + i as u8) as char))
            .collect();
        if warm_first {
            let mut con = pool.get().await.unwrap();
            let _: () = redis::cmd("SET")
                .arg(cities[0].to_ascii_lowercase())
                .arg(serde_json::to_string(&WeatherData::default()).unwrap())
                .arg("EX")
                .arg(60)
                .query_async(&mut con)
                .await
                .unwrap();
        }
        let run = states[0]
            .create(
                &owner,
                CreateRun {
                    cities: cities.clone(),
                    requests: 60,
                },
            )
            .await
            .unwrap();
        let calls = Arc::new(Mutex::new(HashMap::<String, u32>::new()));
        let barrier = Arc::new(rocket::tokio::sync::Barrier::new(60));
        let mut tasks = vec![];
        for index in 1..=60 {
            let state = states[((index - 1) / city_count) % 3].clone();
            let id = run.id.clone();
            let owner = owner.clone();
            let calls = calls.clone();
            let barrier = barrier.clone();
            tasks.push(rocket::tokio::spawn(async move {
                let (run, trace) = state.claim(&owner, &id, index as u32).await.unwrap();
                let city = run.city_for(index as u32).unwrap();
                trace.emit(EventKind::Received).await.unwrap();
                barrier.wait().await;
                get_traced_weather(
                    &state.pool,
                    city,
                    || async {
                        *calls.lock().unwrap().entry(city.to_owned()).or_default() += 1;
                        rocket::tokio::time::sleep(Duration::from_millis(100)).await;
                        Ok(WeatherData::default())
                    },
                    &trace,
                )
                .await
                .unwrap();
                trace.emit(EventKind::Completed).await.unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        let events = states[2].events(&run.id, 0).await.unwrap();
        let rows = request_outcomes(&events);
        assert_eq!(rows.len(), 60);
        let expected_cold = city_count - usize::from(warm_first);
        assert_eq!(
            rows.iter()
                .filter(|row| row.outcome == RequestResult::ColdCache)
                .count(),
            expected_cold
        );
        assert_eq!(
            rows.iter()
                .filter(|row| row.outcome == RequestResult::CacheHit)
                .count(),
            60 - expected_cold
        );
        for (position, city) in cities.iter().enumerate() {
            let city_rows: Vec<_> = rows
                .iter()
                .filter(|row| run.city_for(row.request_id) == Some(city.as_str()))
                .collect();
            assert_eq!(city_rows.len(), 60 / city_count);
            let expected = usize::from(!(warm_first && position == 0));
            assert_eq!(
                city_rows
                    .iter()
                    .filter(|row| row.outcome == RequestResult::ColdCache)
                    .count(),
                expected
            );
            assert_eq!(
                *calls.lock().unwrap().get(city).unwrap_or(&0),
                expected as u32
            );
            assert_eq!(
                city_rows
                    .iter()
                    .map(|row| row.instance.as_str())
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                3
            );
        }
        let mut con = pool.get().await.unwrap();
        let mut cleanup = redis::cmd("DEL");
        cleanup
            .arg(format!("lab:run:{}", run.id))
            .arg(format!("lab:events:{}", run.id))
            .arg(format!("lab:cooldown:{owner}"));
        for city in cities {
            cleanup.arg(city.to_ascii_lowercase());
        }
        for index in 1..=60 {
            cleanup.arg(format!("lab:claim:{}:{index}", run.id));
        }
        let _: i64 = cleanup.query_async(&mut con).await.unwrap();
    }
}
