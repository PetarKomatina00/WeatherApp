//! OSM campsite catalog import. No database writes unless --apply is supplied.
use diesel::{
    connection::SimpleConnection,
    pg::PgConnection,
    prelude::*,
    sql_types::{Bool, Double, Nullable, Text},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    io::Read,
    time::Duration,
};
const LIMIT: u64 = 20 * 1024 * 1024;
const QUERY: &str = "[out:json][timeout:60];area[\"ISO3166-1\"=\"RS\"][admin_level=2]->.serbia;nwr[\"tourism\"=\"camp_site\"](area.serbia);out center tags;";
#[derive(Deserialize)]
struct Response {
    elements: Vec<serde_json::Value>,
    #[serde(default)]
    remark: Option<String>,
}
#[derive(Deserialize, Serialize)]
struct Element {
    #[serde(rename = "type")]
    kind: String,
    id: u64,
    lat: Option<f64>,
    lon: Option<f64>,
    center: Option<Center>,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}
#[derive(Deserialize, Serialize)]
struct Center {
    lat: f64,
    lon: f64,
}
#[derive(Debug)]
struct Camp {
    external: String,
    name: Option<String>,
    raw_element: serde_json::Value,
    lat: f64,
    lon: f64,
    fields: BTreeMap<String, String>,
    amenities: Vec<Option<bool>>,
}
fn boolean(value: Option<&String>) -> Option<bool> {
    match value.map(String::as_str) {
        Some("yes" | "designated" | "permissive") => Some(true),
        Some("no") => Some(false),
        _ => None,
    }
}
fn parse(bytes: &[u8]) -> Result<Vec<Camp>, Box<dyn Error>> {
    let response: Response = serde_json::from_slice(bytes)?;
    if response.remark.is_some() {
        return Err("Overpass returned a partial/error response".into());
    }
    let mut seen = HashSet::new();
    let mut camps = Vec::new();
    let mut skipped = 0;
    for raw_element in response.elements {
        let e: Element = serde_json::from_value(raw_element.clone())?;
        let t = &e.tags;
        let coords = e
            .lat
            .zip(e.lon)
            .or_else(|| e.center.as_ref().map(|c| (c.lat, c.lon)));
        let name = t.get("name").map(|s| s.trim()).filter(|s| !s.is_empty());
        if !matches!(e.kind.as_str(), "node" | "way" | "relation")
            || t.get("tourism").map(String::as_str) != Some("camp_site")
            || coords.is_none()
        {
            skipped += 1;
            continue;
        }
        let (lat, lon) = coords.unwrap();
        if !lat.is_finite()
            || !lon.is_finite()
            || !(-90.0..=90.0).contains(&lat)
            || !(-180.0..=180.0).contains(&lon)
        {
            skipped += 1;
            continue;
        }
        let external = format!("{}/{}", e.kind, e.id);
        if !seen.insert(external.clone()) {
            return Err("Duplicate source identity in input".into());
        }
        let mut fields = BTreeMap::new();
        for (field, keys) in [
            ("city", vec!["addr:city"]),
            ("region", vec!["addr:state"]),
            ("description", vec!["description"]),
            ("website", vec!["website", "contact:website"]),
        ] {
            if let Some(v) = keys
                .iter()
                .find_map(|k| t.get(*k))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                if field == "website" {
                    let Ok(url) = reqwest::Url::parse(v) else {
                        continue;
                    };
                    if !matches!(url.scheme(), "http" | "https")
                        || url.host_str().is_none()
                        || !url.username().is_empty()
                        || url.password().is_some()
                    {
                        continue;
                    }
                }
                fields.insert(field.into(), v.into());
            }
        }
        let amenities = [
            "toilets",
            "shower",
            "parking",
            "electricity",
            "internet_access",
            "refrigerator",
            "drinking_water",
            "pets",
        ]
        .iter()
        .map(|key| {
            if *key == "internet_access" {
                match t.get(*key).map(String::as_str) {
                    Some("wlan") => Some(true),
                    Some("no") => Some(false),
                    _ => None,
                }
            } else {
                boolean(t.get(*key))
            }
        })
        .collect();
        camps.push(Camp {
            external,
            name: name.map(str::to_owned),
            raw_element,
            lat,
            lon,
            fields,
            amenities,
        });
    }
    eprintln!(
        "Validated {} campsites; skipped {} invalid/non-campsite records",
        camps.len(),
        skipped
    );
    Ok(camps)
}
#[derive(QueryableByName)]
struct Identity {
    #[diesel(sql_type=Text)]
    campsite_id: String,
}
fn fingerprint(conn: &mut PgConnection, id: &str) -> QueryResult<Option<String>> {
    diesel::sql_query("SELECT ((to_jsonb(c)-'created_at'-'updated_at')::text || coalesce(to_jsonb(a)::text,'')) AS campsite_id FROM campsites c LEFT JOIN campsite_amenities a ON a.campsite_id=c.id WHERE c.id=$1::uuid")
 .bind::<Text,_>(id).get_result::<Identity>(conn).optional().map(|r|r.map(|v|v.campsite_id))
}
fn apply(conn: &mut PgConnection, camps: &[Camp]) -> QueryResult<()> {
    conn.transaction(|conn| apply_transaction(conn, camps))
}
fn apply_transaction(conn: &mut PgConnection, camps: &[Camp]) -> QueryResult<()> {
    conn.batch_execute("SELECT pg_advisory_xact_lock(687412009);")?;
    let (mut inserted, mut updated, mut unchanged) = (0, 0, 0);
    for c in camps {
        let existing=diesel::sql_query("SELECT campsite_id::text AS campsite_id FROM campsite_sources WHERE source='openstreetmap' AND external_id=$1").bind::<Text,_>(&c.external).get_result::<Identity>(conn).optional()?;
        let id = existing
            .map(|i| i.campsite_id)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let before = fingerprint(conn, &id)?;
        // JSON is passed as text and cast by PostgreSQL; no string interpolation of source data.
        let mut incoming = json!({"latitude":c.lat,"longitude":c.lon});
        if let Some(name) = &c.name {
            incoming["name"] = json!(name);
        }
        for (k, v) in &c.fields {
            incoming[k] = json!(v);
        }
        let mut provenance = json!({});
        for key in incoming.as_object().unwrap().keys() {
            provenance[key] = json!({"source":"openstreetmap","external_id":c.external,"checked_at":chrono::Utc::now().to_rfc3339()});
        }
        diesel::sql_query("INSERT INTO campsites(id,name,latitude,longitude) VALUES($1::uuid,$2,$3,$4) ON CONFLICT(id) DO NOTHING")
 .bind::<Text,_>(&id).bind::<Nullable<Text>,_>(&c.name).bind::<Double,_>(c.lat).bind::<Double,_>(c.lon).execute(conn)?;
        // Only update fields owned by this source (or missing in the catalog).
        for key in [
            "name",
            "latitude",
            "longitude",
            "city",
            "region",
            "description",
            "website",
        ] {
            if incoming.get(key).is_some() {
                let sql=format!("UPDATE campsites c SET {key}=($2::jsonb->>'{key}')::{cast}, updated_at=now() WHERE c.id=$1::uuid AND (c.{key} IS NULL OR NOT EXISTS (SELECT 1 FROM campsite_sources s WHERE s.campsite_id=c.id AND s.source<>'openstreetmap' AND s.field_provenance ? '{key}')) AND c.{key} IS DISTINCT FROM ($2::jsonb->>'{key}')::{cast}",cast=if matches!(key,"latitude"|"longitude"){ "double precision" }else{"text"});
                diesel::sql_query(sql)
                    .bind::<Text, _>(&id)
                    .bind::<Text, _>(incoming.to_string())
                    .execute(conn)?;
            }
        }
        diesel::sql_query(
            "INSERT INTO campsite_amenities(campsite_id) VALUES($1::uuid) ON CONFLICT DO NOTHING",
        )
        .bind::<Text, _>(&id)
        .execute(conn)?;
        for (key, value) in [
            "has_toilet",
            "has_shower",
            "has_parking",
            "has_electricity",
            "has_wifi",
            "has_refrigerator",
            "has_drinking_water",
            "is_pet_friendly",
        ]
        .iter()
        .zip(&c.amenities)
        {
            if value.is_some() {
                let sql=format!("UPDATE campsite_amenities a SET {key}=$2 WHERE campsite_id=$1::uuid AND (a.{key} IS NULL OR NOT EXISTS(SELECT 1 FROM campsite_sources s WHERE s.campsite_id=a.campsite_id AND s.source<>'openstreetmap' AND s.field_provenance ? '{key}'))");
                diesel::sql_query(sql)
                    .bind::<Text, _>(&id)
                    .bind::<Nullable<Bool>, _>(value)
                    .execute(conn)?;
                provenance[*key] = json!({"source":"openstreetmap","external_id":c.external,"checked_at":chrono::Utc::now().to_rfc3339()});
            }
        }
        diesel::sql_query("INSERT INTO campsite_sources(campsite_id,source,external_id,source_url,field_provenance,raw_element) VALUES($1::uuid,'openstreetmap',$2,$3,$4::jsonb,$5::jsonb) ON CONFLICT(source,external_id) DO UPDATE SET field_provenance=campsite_sources.field_provenance || EXCLUDED.field_provenance,checked_at=now(),raw_element=EXCLUDED.raw_element")
 .bind::<Text,_>(&id).bind::<Text,_>(&c.external).bind::<Text,_>(format!("https://www.openstreetmap.org/{}",c.external)).bind::<Text,_>(provenance.to_string()).bind::<Text,_>(c.raw_element.to_string()).execute(conn)?;
        let after = fingerprint(conn, &id)?;
        match before {
            None => inserted += 1,
            Some(ref b) if Some(b) == after.as_ref() => unchanged += 1,
            _ => updated += 1,
        }
    }
    println!("Transaction: new={inserted}, updated={updated}, unchanged={unchanged}");
    Ok(())
}
// Synchronization is explicit and only removes obsolete OpenStreetMap ownership.
fn synchronize(conn: &mut PgConnection, camps: &[Camp]) -> QueryResult<()> {
    conn.transaction(|conn| {
        apply_transaction(conn, camps)?; // Includes the shared transaction advisory lock.
        // Missing source-owned fields become unknown instead of retaining stale values.
        for c in camps {
            let mut absent = Vec::new();
            if c.name.is_none() { absent.push(("campsites", "name")); }
            for key in ["city", "region", "description", "website"] {
                if !c.fields.contains_key(key) { absent.push(("campsites", key)); }
            }
            for (key, value) in ["has_toilet", "has_shower", "has_parking", "has_electricity", "has_wifi", "has_refrigerator", "has_drinking_water", "is_pet_friendly"].iter().zip(&c.amenities) {
                if value.is_none() { absent.push(("campsite_amenities", *key)); }
            }
            for (table, key) in absent {
                let id_column = if table == "campsites" { "id" } else { "campsite_id" };
                diesel::sql_query(format!("UPDATE {table} c SET {key}=NULL WHERE c.{id_column}=(SELECT campsite_id FROM campsite_sources WHERE source='openstreetmap' AND external_id=$1) AND c.{key} IS NOT NULL AND NOT EXISTS (SELECT 1 FROM campsite_sources s WHERE s.campsite_id=c.{id_column} AND s.source<>'openstreetmap' AND s.field_provenance ? '{key}')"))
                    .bind::<Text, _>(&c.external).execute(conn)?;
            }
        }
        let ids: Vec<String> = camps.iter().map(|c| c.external.clone()).collect();
        conn.batch_execute("CREATE TEMP TABLE obsolete_catalog_sources ON COMMIT DROP AS SELECT id,campsite_id FROM campsite_sources WHERE false;")?;
        diesel::sql_query("INSERT INTO obsolete_catalog_sources SELECT id,campsite_id FROM campsite_sources WHERE source='openstreetmap' AND NOT (external_id = ANY($1))")
            .bind::<diesel::sql_types::Array<Text>, _>(&ids).execute(conn)?;
        for table in ["campsite_contacts", "campsite_prices", "campsite_rentals"] {
            diesel::sql_query(format!("DELETE FROM {table} WHERE source_id IN (SELECT id FROM obsolete_catalog_sources)")).execute(conn)?;
        }
        let removed = diesel::sql_query("DELETE FROM campsite_sources WHERE id IN (SELECT id FROM obsolete_catalog_sources)").execute(conn)?;
        conn.batch_execute("DELETE FROM campsite_amenities WHERE campsite_id IN (SELECT campsite_id FROM obsolete_catalog_sources) AND NOT EXISTS (SELECT 1 FROM campsite_sources s WHERE s.campsite_id=campsite_amenities.campsite_id);
            DELETE FROM campsites WHERE id IN (SELECT campsite_id FROM obsolete_catalog_sources) AND NOT EXISTS (SELECT 1 FROM campsite_sources s WHERE s.campsite_id=campsites.id);")?;
        println!("Synchronization: removed {removed} obsolete OSM sources");
        Ok(())
    })
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut endpoint = "https://overpass-api.de/api/interpreter".to_string();
    let mut input = None;
    let mut output = None;
    let mut write = false;
    let mut sync = false;
    let mut watch = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--endpoint" => endpoint = args.next().ok_or("--endpoint requires a URL")?,
            "--input" => input = Some(args.next().ok_or("--input requires a file")?),
            "--output" => output = Some(args.next().ok_or("--output requires a file")?),
            "--apply" => write = true,
            "--sync" => sync = true,
            "--watch" => watch = true,
            "--dry-run" => {}
            "--help" => {
                println!("import_campsites [--input FILE] [--output FILE] [--endpoint URL] [--apply]\n--sync removes missing OSM records; --watch checks the input every two seconds.\nDefault: validation only. DATABASE_URL is required only for --apply.");
                return Ok(());
            }
            _ => return Err("Unknown argument".into()),
        }
    }
    if (sync || watch) && (!write || input.is_none()) {
        return Err("--sync/--watch require --input and --apply".into());
    }
    let watch_input = input.clone();
    if watch {
        let _ = std::fs::remove_file("/tmp/weatherapp-catalog-ready");
    }
    if ![
        "https://overpass-api.de/api/interpreter",
        "https://overpass.kumi.systems/api/interpreter",
    ]
    .contains(&endpoint.as_str())
    {
        return Err("Unsupported Overpass endpoint".into());
    }
    let mut bytes = Vec::new();
    if let Some(path) = input {
        std::fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
    } else {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(90))
            .connect_timeout(Duration::from_secs(10))
            .user_agent("WeatherApp-CampsiteImport/1.0")
            .build()?;
        let mut attempt = 0;
        let response = loop {
            attempt += 1;
            match client.post(&endpoint).form(&[("data", QUERY)]).send() {
                Ok(r)
                    if (r.status().is_server_error() || r.status().as_u16() == 429)
                        && attempt < 3 =>
                {
                    std::thread::sleep(Duration::from_secs(2 * attempt))
                }
                Ok(r) => break r.error_for_status()?,
                Err(_) if attempt < 3 => std::thread::sleep(Duration::from_secs(2 * attempt)),
                Err(e) => return Err(e.into()),
            }
        };
        response.take(LIMIT + 1).read_to_end(&mut bytes)?;
    }
    if bytes.len() as u64 > LIMIT {
        return Err("Response exceeds 20 MiB".into());
    }
    let camps = parse(&bytes)?;
    // Offline files must be unmodified responses from the fixed Serbia query.
    if let Some(path) = output {
        std::fs::write(path, &bytes)?;
    }
    let mut possible = 0;
    for (i, a) in camps.iter().enumerate() {
        for b in &camps[..i] {
            if a.name
                .as_ref()
                .zip(b.name.as_ref())
                .map(|(a, b)| a.to_lowercase() == b.to_lowercase())
                .unwrap_or(false)
                && (a.lat - b.lat).abs() < 0.01
                && (a.lon - b.lon).abs() < 0.01
            {
                eprintln!("Possible duplicate: {} / {}", a.external, b.external);
                possible += 1;
            }
        }
    }
    println!(
        "Candidates: {}; possible duplicate pairs: {possible}",
        camps.len()
    );
    if write {
        let url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
        let mut conn = PgConnection::establish(&url)
            .map_err(|_| "Database connection failed (credentials omitted)")?;
        if sync {
            let response: Response = serde_json::from_slice(&bytes)?;
            if camps.is_empty() || camps.len() != response.elements.len() {
                return Err("Synchronization requires a nonempty fully valid catalog".into());
            }
            synchronize(&mut conn, &camps)?;
        } else {
            apply(&mut conn, &camps)?;
        }
        println!("Import committed: {} source records checked", camps.len());
    } else {
        println!("Dry run: no database connection or writes");
    }
    if watch {
        std::fs::write("/tmp/weatherapp-catalog-ready", b"ready")?;
        let path = watch_input.unwrap();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let mut current = Vec::new();
            let read = std::fs::File::open(&path)
                .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut current));
            if read.is_err() {
                eprintln!("Catalog temporarily unavailable; retaining the committed catalog and retrying.");
                continue;
            }
            if current != bytes {
                // Reuse the same validation and transactional import path.
                let status = std::process::Command::new(std::env::current_exe()?)
                    .args(["--input", &path, "--apply"])
                    .args(if sync { vec!["--sync"] } else { vec![] })
                    .status()?;
                if !status.success() {
                    eprintln!("Catalog update rejected; retaining the last committed catalog and retrying.");
                    continue;
                }
                bytes = current;
            }
        }
    }
    Ok(())
}
fn main() {
    if let Err(_error) = run() {
        eprintln!("Import failed; check input, connectivity and schema. Credentials and response bodies are omitted.");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identities_include_object_type_and_duplicate_identity_fails() {
        let mut element = json!({"type":"node","id":7,"lat":44,"lon":20,"tags":{"name":"Test fixture","tourism":"camp_site"}});
        let first = element.clone();
        element["type"] = json!("way");
        assert_eq!(
            parse(&serde_json::to_vec(&json!({"elements":[first.clone(),element]})).unwrap())
                .unwrap()
                .len(),
            2
        );
        assert!(
            parse(&serde_json::to_vec(&json!({"elements":[first.clone(),first]})).unwrap())
                .is_err()
        );
    }
    #[test]
    fn informal_sites_are_preserved_and_invalid_coordinates_are_skipped() {
        let base = json!({"type":"node","id":7,"lat":44,"lon":20,"tags":{"name":"Test fixture","tourism":"camp_site"}});
        for (key, value) in [
            ("informal", "yes"),
            ("backcountry", "yes"),
            ("camp_site", "basic"),
            ("access", "no"),
        ] {
            let mut e = base.clone();
            e["tags"][key] = json!(value);
            let records =
                parse(&serde_json::to_vec(&json!({"elements":[e.clone()]})).unwrap()).unwrap();
            assert_eq!(records.len(), 1);
            assert_eq!(records[0].raw_element["tags"], e["tags"]);
        }
        let mut e = base;
        e["lat"] = json!(100);
        assert!(
            parse(&serde_json::to_vec(&json!({"elements":[e]})).unwrap())
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn tri_state() {
        assert_eq!(boolean(Some(&"yes".into())), Some(true));
        assert_eq!(boolean(Some(&"no".into())), Some(false));
        assert_eq!(boolean(None), None);
        assert_eq!(boolean(Some(&"unknown".into())), None);
    }
    #[test]
    fn rejects_partial() {
        assert!(parse(br#"{"elements":[],"remark":"timeout"}"#).is_err());
    }
    #[test]
    fn accepts_center_and_preserves_unknown() {
        let c=parse(br#"{"elements":[{"type":"way","id":1,"center":{"lat":44,"lon":20},"tags":{"name":"Parser fixture","tourism":"camp_site","toilets":"no"}}]}"#).unwrap();
        assert_eq!(c[0].external, "way/1");
        assert_eq!(c[0].amenities[0], Some(false));
        assert_eq!(c[0].amenities[1], None);
    }
}
