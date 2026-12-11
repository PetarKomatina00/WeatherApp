//! Scheduled retention for forecast snapshots only. Preview is the safe default.
use diesel::{
    connection::SimpleConnection,
    prelude::*,
    sql_types::{BigInt, Bool},
};
use std::{env, time::Duration};

const LOCK_ID: i64 = 0x5745415448455234;

#[derive(Debug, PartialEq)]
struct Options {
    apply: bool,
    watch: bool,
    retention_hours: i64,
    interval_seconds: u64,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, &'static str> {
    let mut options = Options {
        apply: false,
        watch: false,
        retention_hours: 48,
        interval_seconds: 900,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--apply" => options.apply = true,
            "--watch" => options.watch = true,
            "--retention-hours" => options.retention_hours = args.next().and_then(|v| v.parse().ok()).filter(|v| (2..=87600).contains(v)).ok_or("Retention must be between 2 and 87600 hours.")?,
            "--interval-seconds" => options.interval_seconds = args.next().and_then(|v| v.parse().ok()).filter(|v| (1..=86400).contains(v)).ok_or("Interval must be between 1 and 86400 seconds.")?,
            _ => return Err("Usage: forecast_cleanup [--apply [--watch]] [--retention-hours 48] [--interval-seconds 900]"),
        }
    }
    if options.watch && !options.apply {
        return Err("--watch requires --apply; preview is one-shot.");
    }
    Ok(options)
}

#[derive(diesel::QueryableByName)]
struct Acquired {
    #[diesel(sql_type = Bool)]
    acquired: bool,
}
#[derive(diesel::QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    count: i64,
}

fn bounded_database_url(database_url: &str) -> Result<String, ()> {
    let mut url = reqwest::Url::parse(database_url).map_err(|_| ())?;
    if !matches!(url.scheme(), "postgres" | "postgresql") {
        return Err(());
    }
    // libpq URI parameters are percent-encoded, not form-encoded: '+' is literal.
    // Preserve existing raw parameters (including options) rather than converting
    // spaces to '+' through Url::query_pairs_mut(). Only override connect_timeout.
    let mut parameters: Vec<&str> = url
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            percent_encoding::percent_decode_str(pair.split('=').next().unwrap_or_default())
                .decode_utf8_lossy()
                != "connect_timeout"
        })
        .collect();
    parameters.push("connect_timeout=3");
    let query = parameters.join("&");
    url.set_query(Some(&query));
    Ok(url.into())
}

fn cleanup(database_url: &str, options: &Options) -> Result<Option<i64>, ()> {
    let url = bounded_database_url(database_url)?;
    let mut connection = PgConnection::establish(&url).map_err(|_| ())?;
    connection.transaction::<_, diesel::result::Error, _>(|connection| {
        connection.batch_execute("SET LOCAL statement_timeout = '5s'; SET LOCAL lock_timeout = '1s';")?;
        let lock: Acquired = diesel::sql_query("SELECT pg_try_advisory_xact_lock($1) AS acquired").bind::<BigInt,_>(LOCK_ID).get_result(connection)?;
        if !lock.acquired { return Ok(None); }
        // PostgreSQL now() is stable within this transaction; exact cutoff is retained.
        let query = if options.apply {
            "WITH removed AS (DELETE FROM public.campsite_forecast_snapshots WHERE fetched_at < now() - ($1 * interval '1 hour') RETURNING 1) SELECT count(*)::bigint AS count FROM removed"
        } else {
            "SELECT count(*)::bigint AS count FROM public.campsite_forecast_snapshots WHERE fetched_at < now() - ($1 * interval '1 hour')"
        };
        let result: Count = diesel::sql_query(query).bind::<BigInt,_>(options.retention_hours).get_result(connection)?;
        Ok(Some(result.count))
    }).map_err(|_| ())
}

#[rocket::main]
async fn main() {
    let options = match parse(env::args().skip(1)) {
        Ok(value) => value,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let database_url = match env::var("DATABASE_URL") {
        Ok(value) if !value.is_empty() => value,
        _ => {
            eprintln!("DATABASE_URL is required; credentials are never printed.");
            std::process::exit(2);
        }
    };
    #[cfg(unix)]
    let mut terminate =
        rocket::tokio::signal::unix::signal(rocket::tokio::signal::unix::SignalKind::terminate())
            .expect("Cannot register termination signal");
    loop {
        let result = cleanup(&database_url, &options);
        let timestamp = chrono::Utc::now().to_rfc3339();
        match result {
            Ok(Some(count)) => println!("{timestamp} forecast retention: {}={count}, retention_hours={}", if options.apply { "deleted" } else { "eligible" }, options.retention_hours),
            Ok(None) => println!("{timestamp} forecast retention: skipped; another cleanup owns the lock"),
            Err(()) => eprintln!("{timestamp} forecast retention failed; check database connectivity, permissions and migrations. Credentials and database responses are omitted."),
        }
        if !options.watch {
            if result.is_err() {
                std::process::exit(1);
            }
            return;
        }
        #[cfg(unix)]
        rocket::tokio::select! {
            _ = rocket::tokio::time::sleep(Duration::from_secs(options.interval_seconds)) => {},
            _ = rocket::tokio::signal::ctrl_c() => return,
            _ = terminate.recv() => return,
        }
        #[cfg(not(unix))]
        rocket::tokio::select! {
            _ = rocket::tokio::time::sleep(Duration::from_secs(options.interval_seconds)) => {},
            _ = rocket::tokio::signal::ctrl_c() => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Result<Options, &'static str> {
        parse(values.iter().map(|v| v.to_string()))
    }
    #[test]
    fn libpq_parameters_preserve_percent_spaces_and_literal_plus() {
        let actual = bounded_database_url("postgres://user:pass@localhost/db?options=-c%20application_name=a+b&connect_timeout=999").unwrap();
        assert!(actual.contains("options=-c%20application_name=a+b"));
        assert!(!actual.contains("options=-c+"));
        assert!(actual.ends_with("&connect_timeout=3"));
        assert!(!actual.contains("999"));
        let encoded_key =
            bounded_database_url("postgres://user@localhost/db?%63onnect_timeout=99").unwrap();
        assert!(encoded_key.ends_with("?connect_timeout=3"));
    }
    #[test]
    fn preview_defaults_are_safe() {
        assert_eq!(
            args(&[]).unwrap(),
            Options {
                apply: false,
                watch: false,
                retention_hours: 48,
                interval_seconds: 900
            }
        );
    }
    #[test]
    fn watch_requires_explicit_deletion() {
        assert!(args(&["--watch"]).is_err());
        assert!(args(&["--apply", "--watch"]).unwrap().watch);
    }
    #[test]
    fn rejects_unsafe_or_invalid_settings() {
        for values in [
            vec!["--retention-hours", "1"],
            vec!["--retention-hours", "-1"],
            vec!["--interval-seconds", "0"],
            vec!["--interval-seconds"],
            vec!["--unknown"],
        ] {
            assert!(args(&values).is_err());
        }
    }
    #[test]
    fn isolated_watch_can_use_short_interval() {
        assert_eq!(
            args(&["--apply", "--watch", "--interval-seconds", "1"])
                .unwrap()
                .interval_seconds,
            1
        );
    }
}
