//! Geographic discovery and evidence-based ranking, never a booking availability claim.
use crate::DbConnection;
use chrono::NaiveDate;
use diesel::{
    prelude::*,
    sql_types::{Double, Nullable, Text},
};
use rocket::{http::Status, response::status::Custom, serde::json::Json};
use shared::camping::*;

type Failure = Custom<Json<serde_json::Value>>;
/// Verify the existing User guard before acquiring a catalog connection.
pub struct SearchAccess(DbConnection);
#[rocket::async_trait]
impl<'r> rocket::request::FromRequest<'r> for SearchAccess {
    type Error = Status;
    async fn from_request(
        request: &'r rocket::Request<'_>,
    ) -> rocket::request::Outcome<Self, Status> {
        use rocket::request::Outcome;
        if !matches!(
            request.guard::<crate::jwt::jwt_guards::User>().await,
            Outcome::Success(_)
        ) {
            return Outcome::Error((Status::Unauthorized, Status::Unauthorized));
        }
        match request.guard::<DbConnection>().await {
            Outcome::Success(db) => Outcome::Success(Self(db)),
            _ => Outcome::Error((Status::ServiceUnavailable, Status::ServiceUnavailable)),
        }
    }
}
const AMENITIES: [(&str, &str); 8] = [
    ("has_toilet", "Toalet"),
    ("has_shower", "Tuš"),
    ("has_parking", "Parking"),
    ("has_electricity", "Struja"),
    ("has_wifi", "Wi-Fi"),
    ("has_refrigerator", "Frižider"),
    ("has_drinking_water", "Pijaća voda"),
    ("is_pet_friendly", "Ljubimci"),
];
fn failure(status: Status, message: &str) -> Failure {
    Custom(status, Json(serde_json::json!({"error":message})))
}
/// GeoNames city and municipal/district seats; source/license in backend/data/README.md.
pub fn cities() -> Vec<CampingCity> {
    serde_json::from_str(include_str!("../../data/serbian-cities.json"))
        .expect("Validated bundled city catalog")
}
#[derive(QueryableByName)]
struct Today {
    #[diesel(sql_type=Text)]
    today: String,
}
fn today(conn: &mut PgConnection) -> QueryResult<String> {
    diesel::sql_query(
        "SELECT (CURRENT_TIMESTAMP AT TIME ZONE 'Europe/Belgrade')::date::text AS today",
    )
    .get_result::<Today>(conn)
    .map(|d| d.today)
}
fn validate(input: &CampsiteSearchRequest, current: &str) -> Result<CampingCity, &'static str> {
    let city = cities()
        .into_iter()
        .find(|c| c.id == input.city_id)
        .ok_or("Izaberite podržani grad.")?;
    if !input.radius_km.is_finite() || input.radius_km < 1.0 || input.radius_km > 200.0 {
        return Err("Radijus mora biti od 1 do 200 km.");
    }
    if input
        .preferences
        .keys()
        .any(|key| !AMENITIES.iter().any(|(supported, _)| key == supported))
    {
        return Err("Izabrana pogodnost nije podržana.");
    }
    if input.arrival != current {
        return Err("Dolazak mora biti današnji datum. Osvežite stranicu.");
    }
    let arrival = NaiveDate::parse_from_str(&input.arrival, "%Y-%m-%d")
        .map_err(|_| "Neispravan datum dolaska.")?;
    let departure = NaiveDate::parse_from_str(&input.departure, "%Y-%m-%d")
        .map_err(|_| "Neispravan datum odlaska.")?;
    if departure <= arrival {
        return Err("Odlazak mora biti posle dolaska.");
    }
    Ok(city)
}
pub fn distance_km(lat: f64, lon: f64, other_lat: f64, other_lon: f64) -> f64 {
    let dlat = (other_lat - lat).to_radians();
    let dlon = (other_lon - lon).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat.to_radians().cos() * other_lat.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.clamp(0.0, 1.0).sqrt().asin()
}
#[derive(QueryableByName)]
struct CatalogRow {
    #[diesel(sql_type=Text)]
    id: String,
    #[diesel(sql_type=Nullable<Text>)]
    name: Option<String>,
    #[diesel(sql_type=Double)]
    latitude: f64,
    #[diesel(sql_type=Double)]
    longitude: f64,
    #[diesel(sql_type=Nullable<Text>)]
    source_url: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    tags: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    city: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    region: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    description: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    website: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    amenities: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    contacts: Option<String>,
}
fn safe_website(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return None;
    }
    let normalized = if value.starts_with("//") {
        format!("https:{value}")
    } else if value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    };
    let url = reqwest::Url::parse(&normalized).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    if !value.contains("://") && !url.host_str()?.contains('.') {
        return None;
    }
    Some(url.to_string())
}
fn social_platform(value: &str) -> Option<&'static str> {
    let url = reqwest::Url::parse(value).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    for (platform, domains) in [
        ("instagram", &["instagram.com", "instagr.am"][..]),
        ("facebook", &["facebook.com", "fb.com", "fb.me"][..]),
        ("youtube", &["youtube.com", "youtu.be"][..]),
        ("tiktok", &["tiktok.com"][..]),
        ("x", &["twitter.com", "x.com"][..]),
        ("linkedin", &["linkedin.com"][..]),
    ] {
        if domains
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
        {
            return Some(platform);
        }
    }
    None
}
fn card_links(
    website: Option<&str>,
    tags: &serde_json::Value,
) -> (Option<String>, Vec<CampsiteSocialLink>) {
    let mut official = None;
    let mut socials = Vec::new();
    let mut candidates: Vec<(String, Option<&str>)> = Vec::new();
    for value in [
        website,
        tags["website"].as_str(),
        tags["contact:website"].as_str(),
    ]
    .into_iter()
    .flatten()
    {
        candidates.extend(value.split(';').map(|value| (value.trim().into(), None)));
    }
    for (platform, keys) in [
        ("instagram", &["instagram", "contact:instagram"][..]),
        ("facebook", &["facebook", "contact:facebook"][..]),
        ("x", &["twitter", "contact:twitter"][..]),
        ("tiktok", &["tiktok", "contact:tiktok"][..]),
        ("youtube", &["youtube", "contact:youtube"][..]),
    ] {
        for value in keys.iter().filter_map(|key| tags[*key].as_str()) {
            candidates.extend(
                value
                    .split(';')
                    .map(|value| (value.trim().into(), Some(platform))),
            );
        }
    }
    for (value, hinted) in candidates {
        let handle = value.trim_start_matches('@');
        let normalized = if matches!(hinted, Some("instagram" | "facebook"))
            && !handle.is_empty()
            && handle
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
            && !handle.ends_with(".com")
        {
            format!("https://www.{}.com/{handle}/", hinted.unwrap())
        } else {
            value
        };
        let Some(url) = safe_website(&normalized) else {
            continue;
        };
        if let Some(platform) = social_platform(&url) {
            if !socials
                .iter()
                .any(|link: &CampsiteSocialLink| link.url == url)
            {
                socials.push(CampsiteSocialLink {
                    platform: platform.into(),
                    url,
                });
            }
        } else if hinted.is_none() && official.is_none() {
            official = Some(url);
        }
    }
    (official, socials)
}
fn card_amenities(value: Option<&str>) -> Vec<CampsiteAmenity> {
    let fields: serde_json::Value = value
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default();
    AMENITIES
        .into_iter()
        .map(|(key, label)| CampsiteAmenity {
            key: key.into(),
            label: label.into(),
            available: fields[key].as_bool(),
        })
        .collect()
}
fn contact_key(contact: &CampsiteContact) -> String {
    if contact.kind == "phone" {
        let digits: String = contact.value.chars().filter(char::is_ascii_digit).collect();
        format!("phone:{}", digits.strip_prefix("00").unwrap_or(&digits))
    } else {
        format!("email:{}", contact.value.trim().to_lowercase())
    }
}
fn unique_contacts(contacts: Vec<CampsiteContact>) -> Vec<CampsiteContact> {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for contact in contacts {
        if !matches!(contact.kind.as_str(), "phone" | "email") {
            continue;
        }
        for value in contact
            .value
            .split(';')
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            let item = CampsiteContact {
                kind: contact.kind.clone(),
                value: value.into(),
            };
            if item.kind == "phone" && !item.value.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            if seen.insert(contact_key(&item)) {
                result.push(item);
            }
        }
    }
    result
}
fn card_contacts(value: Option<&str>, tags: &serde_json::Value) -> Vec<CampsiteContact> {
    let mut contacts: Vec<CampsiteContact> = value
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default();
    for (kind, keys) in [
        (
            "phone",
            vec!["phone", "contact:phone", "mobile", "contact:mobile"],
        ),
        ("email", vec!["email", "contact:email"]),
    ] {
        for key in keys {
            if let Some(value) = tags[key].as_str() {
                contacts.push(CampsiteContact {
                    kind: kind.into(),
                    value: value.into(),
                });
            }
        }
    }
    unique_contacts(contacts)
}
fn normalized_name(value: &str) -> String {
    let cyrillic = "абвгдђежзијклљмнњопрстћуфхцчџш";
    let latin = [
        "a", "b", "v", "g", "d", "dj", "e", "z", "z", "i", "j", "k", "l", "lj", "m", "n", "nj",
        "o", "p", "r", "s", "t", "c", "u", "f", "h", "c", "c", "dz", "s",
    ];
    let mut result = String::new();
    for c in value.to_lowercase().chars() {
        if let Some(index) = cyrillic.chars().position(|item| item == c) {
            result.push_str(latin[index]);
        } else {
            match c {
                'č' | 'ć' => result.push('c'),
                'š' => result.push('s'),
                'ž' => result.push('z'),
                'đ' => result.push_str("dj"),
                _ if c.is_alphanumeric() => result.push(c),
                _ => {}
            }
        }
    }
    result
}
struct DiscoveryCandidate {
    card: NearbyCampsite,
    names: Vec<String>,
    operator: Option<String>,
    excluded: bool,
}
fn same_campsite(a: &DiscoveryCandidate, b: &DiscoveryCandidate) -> bool {
    if distance_km(
        a.card.latitude,
        a.card.longitude,
        b.card.latitude,
        b.card.longitude,
    ) > 0.25
    {
        return false;
    }
    if !a
        .names
        .iter()
        .any(|name| !name.is_empty() && b.names.contains(name))
    {
        return false;
    }
    let host = |site: &Option<String>| {
        site.as_deref()
            .filter(|value| social_platform(value).is_none())
            .and_then(|s| reqwest::Url::parse(s).ok())
            .and_then(|url| {
                url.host_str()
                    .map(|host| host.trim_start_matches("www.").to_lowercase())
            })
    };
    let website = host(&a.card.website)
        .zip(host(&b.card.website))
        .is_some_and(|(a, b)| a == b);
    let contact = a.card.contacts.iter().any(|a| {
        if a.kind == "phone" && !a.value.chars().any(|c| c.is_ascii_digit()) {
            return false;
        }
        b.card
            .contacts
            .iter()
            .any(|b| contact_key(a) == contact_key(b))
    });
    let operator = a
        .operator
        .as_ref()
        .zip(b.operator.as_ref())
        .is_some_and(|(a, b)| !a.is_empty() && a == b);
    website || contact || operator
}
fn combine_cards(primary: &mut NearbyCampsite, other: NearbyCampsite) {
    if let Some(other_enrichment) = other.enrichment {
        match &mut primary.enrichment {
            Some(existing) => super::camping_enrichment::merge(existing, other_enrichment),
            None => primary.enrichment = Some(other_enrichment),
        }
    }
    for link in other.social_links {
        if !primary.social_links.contains(&link) {
            primary.social_links.push(link);
        }
    }
    for key in other.conflicting_amenities {
        if !primary.conflicting_amenities.contains(&key) {
            primary.conflicting_amenities.push(key);
        }
    }
    if primary.description.is_none() {
        primary.description = other.description;
    }
    if primary.city.is_none() {
        primary.city = other.city;
    }
    if primary.region.is_none() {
        primary.region = other.region;
    }
    if primary.website.is_none() {
        primary.website = other.website;
    }
    primary.contacts.extend(other.contacts);
    primary.contacts = unique_contacts(std::mem::take(&mut primary.contacts));
    for amenity in &mut primary.amenities {
        if let Some(other) = other.amenities.iter().find(|a| a.key == amenity.key) {
            amenity.available = match (amenity.available, other.available) {
                (Some(a), Some(b)) if a != b => None,
                (None, value) => value,
                (value, _) => value,
            };
        }
    }
    for restriction in other.restrictions {
        if !primary.restrictions.contains(&restriction) {
            primary.restrictions.push(restriction);
        }
    }
    for source in other.source_urls {
        if !primary.source_urls.contains(&source) {
            primary.source_urls.push(source);
        }
    }
}
fn deduplicate(mut candidates: Vec<DiscoveryCandidate>) -> Vec<NearbyCampsite> {
    // Prefer an area representation, then stable ID. Match all group members to
    // avoid joining a chain of nearby but distinct campsites through one record.
    candidates.sort_by(|a, b| {
        let area = |c: &DiscoveryCandidate| {
            c.card
                .source_url
                .as_deref()
                .is_some_and(|s| s.contains("/way/") || s.contains("/relation/"))
        };
        area(b).cmp(&area(a)).then(a.card.id.cmp(&b.card.id))
    });
    let mut groups: Vec<Vec<DiscoveryCandidate>> = Vec::new();
    for candidate in candidates {
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.iter().all(|member| same_campsite(member, &candidate)))
        {
            group.push(candidate);
        } else {
            groups.push(vec![candidate]);
        }
    }
    let mut cards = Vec::new();
    for group in groups {
        // A second OSM representation must not bypass an explicit prohibition.
        if group.iter().any(|candidate| candidate.excluded) {
            continue;
        }
        let conflicts: std::collections::HashSet<String> = group
            .iter()
            .flat_map(|candidate| candidate.card.amenities.iter().map(|a| a.key.clone()))
            .filter(|key| {
                let values: std::collections::HashSet<bool> = group
                    .iter()
                    .filter_map(|candidate| {
                        candidate
                            .card
                            .amenities
                            .iter()
                            .find(|a| &a.key == key)
                            .and_then(|a| a.available)
                    })
                    .collect();
                values.len() > 1
            })
            .collect();
        let mut members = group.into_iter();
        let mut primary = members.next().unwrap().card;
        for member in members {
            combine_cards(&mut primary, member.card);
        }
        for key in &conflicts {
            if !primary.conflicting_amenities.contains(key) {
                primary.conflicting_amenities.push(key.clone());
            }
        }
        for amenity in &mut primary.amenities {
            if primary.conflicting_amenities.contains(&amenity.key) {
                amenity.available = None;
            }
        }
        primary.conflicting_amenities.sort();
        primary.conflicting_amenities.dedup();
        cards.push(primary);
    }
    cards.sort_by(|a, b| {
        a.distance_km
            .total_cmp(&b.distance_km)
            .then(a.id.cmp(&b.id))
    });
    cards
}
fn excluded_from_recommendations(tags: &serde_json::Value) -> bool {
    let tag = |key: &str| tags[key].as_str().unwrap_or("").trim().to_ascii_lowercase();
    matches!(tag("access").as_str(), "no" | "private")
        || tag("informal") == "yes"
        || tag("backcountry") == "yes"
}
/// Explicit disagreement between sources stays unknown; absence is never a negative.
fn evidence_values(camp: &NearbyCampsite, key: &str) -> std::collections::HashSet<bool> {
    let mut values: std::collections::HashSet<bool> = camp
        .amenities
        .iter()
        .filter(|amenity| amenity.key == key)
        .filter_map(|amenity| amenity.available)
        .collect();
    if let Some(enrichment) = &camp.enrichment {
        values.extend(
            enrichment
                .facts
                .iter()
                .filter(|fact| fact.key == key)
                .filter_map(|fact| fact.confirmed),
        );
    }
    values
}
fn confirmed_value(camp: &NearbyCampsite, key: &str) -> Option<bool> {
    if camp
        .conflicting_amenities
        .iter()
        .any(|conflict| conflict == key)
    {
        return None;
    }
    let values = evidence_values(camp, key);
    if values.len() == 1 {
        values.into_iter().next()
    } else {
        None
    }
}

fn rank_campsites(
    mut campsites: Vec<NearbyCampsite>,
    input: &CampsiteSearchRequest,
) -> Vec<NearbyCampsite> {
    let has_criteria =
        input.preferences.values().any(|selected| *selected) || input.tent_mode == TentMode::Rent;
    for camp in &mut campsites {
        // Preserve disagreements before replacing raw values with resolved display states.
        for (key, _) in AMENITIES {
            if evidence_values(camp, key).len() > 1
                && !camp.conflicting_amenities.iter().any(|k| k == key)
            {
                camp.conflicting_amenities.push(key.into());
            }
        }
        let resolved: Vec<_> = AMENITIES
            .iter()
            .map(|(key, _)| (*key, confirmed_value(camp, key)))
            .collect();
        for amenity in &mut camp.amenities {
            if let Some((_, value)) = resolved.iter().find(|(key, _)| *key == amenity.key) {
                amenity.available = *value;
            }
        }
        let mut conditions = Vec::new();
        for (key, label) in AMENITIES {
            if input.preferences.get(key) == Some(&true) {
                conditions.push(CampsiteCondition {
                    key: key.into(),
                    label: label.into(),
                    requirement: RequirementLevel::Required,
                    status: match resolved
                        .iter()
                        .find(|(resolved_key, _)| *resolved_key == key)
                        .and_then(|(_, value)| *value)
                    {
                        Some(true) => "confirmed",
                        Some(false) => "unmet",
                        None => "unknown",
                    }
                    .into(),
                });
            }
        }
        if input.tent_mode == TentMode::Rent {
            conditions.push(CampsiteCondition {
                key: "tent_rental".into(),
                label: "Iznajmljivanje šatora".into(),
                requirement: RequirementLevel::Required,
                status: match confirmed_value(camp, "tent_rental") {
                    Some(true) => "confirmed",
                    Some(false) => "unmet",
                    None => "unknown",
                }
                .into(),
            });
        }
        // Every selected checkbox is a required positive condition; false is ignored.
        let exact = conditions
            .iter()
            .all(|condition| condition.status == "confirmed");
        let max_score = conditions.len() as u32;
        let score = conditions
            .iter()
            .filter(|condition| condition.status == "confirmed")
            .count() as u32;
        camp.recommendation = Some(CampsiteRecommendation {
            status: if exact { "confirmed" } else { "approximate" }.into(),
            is_recommended: false,
            score,
            max_score,
            conditions,
        });
    }
    campsites.sort_by(|a, b| {
        let a_rank = a.recommendation.as_ref().unwrap();
        let b_rank = b.recommendation.as_ref().unwrap();
        (b_rank.status == "confirmed")
            .cmp(&(a_rank.status == "confirmed"))
            .then(b_rank.score.cmp(&a_rank.score))
            .then(a.distance_km.total_cmp(&b.distance_km))
            .then(a.id.cmp(&b.id))
    });
    if has_criteria {
        if let Some(first) = campsites.first_mut() {
            let recommendation = first.recommendation.as_mut().unwrap();
            recommendation.is_recommended = recommendation.status == "confirmed"
                && recommendation
                    .conditions
                    .iter()
                    .any(|condition| condition.status == "confirmed");
        }
    }
    campsites
}
fn nearby(
    conn: &mut PgConnection,
    city: &CampingCity,
    radius: f64,
) -> QueryResult<Vec<NearbyCampsite>> {
    // The small imported catalog is evaluated once per explicit search. No provider calls.
    let rows=diesel::sql_query("SELECT c.id::text,c.name,c.latitude,c.longitude,c.city,c.region,c.description,c.website,s.source_url,(s.raw_element->'tags')::text AS tags,to_jsonb(a)::text AS amenities,(SELECT jsonb_agg(jsonb_build_object('kind',contact_type,'value',value) ORDER BY contact_type,value)::text FROM campsite_contacts WHERE campsite_id=c.id) AS contacts FROM campsites c LEFT JOIN campsite_amenities a ON a.campsite_id=c.id LEFT JOIN LATERAL (SELECT source_url,raw_element FROM campsite_sources WHERE campsite_id=c.id AND source='openstreetmap' ORDER BY external_id LIMIT 1) s ON true").load::<CatalogRow>(conn)?;
    let mut enrichments = super::camping_enrichment::load(conn)?;
    let mut found = Vec::new();
    for row in rows {
        let distance = distance_km(city.latitude, city.longitude, row.latitude, row.longitude);
        if distance > radius {
            continue;
        }
        let tags: serde_json::Value = row
            .tags
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let excluded = excluded_from_recommendations(&tags);
        let mut restrictions = Vec::new();
        if let Some(access) = tags["access"].as_str() {
            restrictions.push(match access {
                "no" => "Pristup zabranjen".into(),
                "private" => "Privatan pristup".into(),
                "customers" => "Pristup za goste".into(),
                other => format!("Pristup (OSM): {other}"),
            });
        }
        if tags["informal"] == "yes" {
            restrictions.push("Neformalno kamp mesto".into());
        }
        if tags["backcountry"] == "yes" {
            restrictions.push("Kamp u prirodi / udaljeno područje".into());
        }
        if let Some(kind) = tags["camp_site"].as_str() {
            restrictions.push(format!("Tip kampa (OSM): {kind}"));
        }
        let names = ["name", "name:sr", "name:sr-Latn", "name:en", "int_name"]
            .iter()
            .filter_map(|key| tags[*key].as_str())
            .map(normalized_name)
            .chain(row.name.as_deref().map(normalized_name))
            .collect();
        let operator = tags["operator"].as_str().map(normalized_name);
        let (website, social_links) = card_links(row.website.as_deref(), &tags);
        found.push(DiscoveryCandidate {
            names,
            operator,
            excluded,
            card: NearbyCampsite {
                enrichment: enrichments.remove(&row.id),
                recommendation: None,
                id: row.id,
                name: row.name,
                latitude: row.latitude,
                longitude: row.longitude,
                distance_km: distance,
                city: row.city,
                region: row.region,
                description: row.description,
                website,
                social_links,
                conflicting_amenities: Vec::new(),
                amenities: card_amenities(row.amenities.as_deref()),
                contacts: card_contacts(row.contacts.as_deref(), &tags),
                restrictions,
                source_urls: row.source_url.iter().cloned().collect(),
                source_url: row.source_url,
            },
        });
    }
    Ok(deduplicate(found))
}
#[utoipa::path(get,path="/camping/options",responses((status=200,body=CampingSearchOptions)))]
#[get("/camping/options")]
pub async fn options(db: DbConnection) -> Result<Json<CampingSearchOptions>, Failure> {
    let date = db.run(today).await.map_err(|_| {
        failure(
            Status::ServiceUnavailable,
            "Katalog trenutno nije dostupan.",
        )
    })?;
    Ok(Json(CampingSearchOptions {
        today: date,
        cities: cities(),
    }))
}
#[utoipa::path(post,path="/camping/search",request_body=CampsiteSearchRequest,responses((status=200,body=CampsiteSearchResponse),(status=400,description="Invalid search"),(status=401,description="Login required")))]
#[post("/camping/search", format = "json", data = "<input>")]
pub async fn search(
    access: Result<SearchAccess, Status>,
    input: Result<Json<CampsiteSearchRequest>, rocket::serde::json::Error<'_>>,
) -> Result<Json<CampsiteSearchResponse>, Failure> {
    let SearchAccess(db) = access.map_err(|status| {
        failure(
            status,
            if status == Status::Unauthorized {
                "Prijavite se da biste pronašli kampove."
            } else {
                "Pretraga trenutno nije dostupna."
            },
        )
    })?;
    let input = input.map_err(|_| {
        failure(
            Status::BadRequest,
            "Izabrani podaci nisu prihvaćeni. Osvežite stranicu i pokušajte ponovo.",
        )
    })?;
    db.run(move |conn| {
        let date = today(conn).map_err(|_| {
            failure(
                Status::ServiceUnavailable,
                "Katalog trenutno nije dostupan.",
            )
        })?;
        let city = validate(&input, &date).map_err(|m| failure(Status::BadRequest, m))?;
        let campsites = nearby(conn, &city, input.radius_km).map_err(|_| {
            failure(
                Status::ServiceUnavailable,
                "Pretraga trenutno nije dostupna.",
            )
        })?;
        Ok(Json(CampsiteSearchResponse {
            city,
            radius_km: input.radius_km,
            arrival: input.arrival.clone(),
            departure: input.departure.clone(),
            campsites: rank_campsites(campsites, &input),
        }))
    })
    .await
}
#[cfg(test)]
pub(crate) mod test_auth {
    use rocket::fairing::{Fairing, Info, Kind};
    pub struct Identity;
    #[rocket::async_trait]
    impl Fairing for Identity {
        fn info(&self) -> Info {
            Info {
                name: "Test-only camping identity",
                kind: Kind::Request,
            }
        }
        async fn on_request(&self, request: &mut rocket::Request<'_>, _: &mut rocket::Data<'_>) {
            request.local_cache(|| {
                let mut claims = crate::models::Claims::default();
                claims.sub = "camping-search-test".into();
                crate::jwt::jwt_guards::VerifiedUser(Ok(claims))
            });
        }
    }
    #[rocket::get("/test-camping-session")]
    pub fn session(cookies: &rocket::http::CookieJar<'_>) {
        cookies.add_private(rocket::http::Cookie::new("access_token", "test-only"));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[rocket::async_test]
    async fn search_requires_login_before_accessing_the_database() {
        use rocket::{
            http::{ContentType, Cookie},
            local::asynchronous::Client,
        };
        let client = Client::tracked(rocket::build().mount("/backend", routes![search]))
            .await
            .unwrap();
        for body in ["{}", "not-json"] {
            let result = client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .cookie(Cookie::new("access_token", "unverified"))
                .body(body)
                .dispatch()
                .await;
            assert_eq!(result.status(), Status::Unauthorized);
            assert_eq!(
                result.into_json::<serde_json::Value>().await.unwrap()["error"],
                "Prijavite se da biste pronašli kampove."
            );
        }
    }
    fn request() -> CampsiteSearchRequest {
        CampsiteSearchRequest {
            city_id: "beograd".into(),
            radius_km: 25.0,
            arrival: "2026-12-08".into(),
            departure: "2026-12-09".into(),
            preferences: Default::default(),
            tent_mode: TentMode::Own,
        }
    }
    fn candidate(name: &str, lon: f64, site: Option<&str>, source: &str) -> DiscoveryCandidate {
        DiscoveryCandidate {
            names: vec![normalized_name(name)],
            operator: None,
            excluded: false,
            card: NearbyCampsite {
                id: source.into(),
                name: Some(name.into()),
                latitude: 44.878,
                longitude: lon,
                distance_km: 10.0,
                city: None,
                region: None,
                description: None,
                website: site.map(str::to_owned),
                amenities: card_amenities(None),
                contacts: vec![],
                restrictions: vec![],
                source_url: Some(source.into()),
                source_urls: vec![source.into()],
                enrichment: None,
                social_links: Vec::new(),
                conflicting_amenities: Vec::new(),
                recommendation: None,
            },
        }
    }
    fn ranked_card(
        id: &str,
        distance: f64,
        shower: Option<bool>,
        wifi: Option<bool>,
    ) -> NearbyCampsite {
        let mut card = candidate(id, 20.0, None, id).card;
        card.distance_km = distance;
        card.amenities
            .iter_mut()
            .find(|a| a.key == "has_shower")
            .unwrap()
            .available = shower;
        card.amenities
            .iter_mut()
            .find(|a| a.key == "has_wifi")
            .unwrap()
            .available = wifi;
        card
    }
    fn enrichment(facts: &[(&str, Option<bool>)]) -> CampsiteEnrichment {
        CampsiteEnrichment {
            fetched_at: "2026-12-08T12:00:00Z".into(),
            sources: vec!["https://example.invalid/services".into()],
            prices: vec![],
            facts: facts
                .iter()
                .map(|(key, confirmed)| CampsiteWebsiteFact {
                    key: (*key).into(),
                    label: (*key).into(),
                    value: "Explicit site statement".into(),
                    confirmed: *confirmed,
                    source_url: "https://example.invalid/services".into(),
                    evidence: "Explicit site statement".into(),
                    fetched_at: "2026-12-08T12:00:00Z".into(),
                })
                .collect(),
        }
    }
    #[test]
    fn excluded_duplicate_cannot_reappear_through_an_unrestricted_record() {
        let mut blocked = candidate(
            "Камп Дунав",
            20.3558,
            Some("https://campdunav.com"),
            "blocked",
        );
        blocked.excluded = true;
        let allowed = candidate(
            "Kamp Dunav",
            20.3551,
            Some("https://campdunav.com"),
            "allowed",
        );
        let independent = candidate("Other campsite", 20.4, None, "independent");
        let cards = deduplicate(vec![allowed, blocked, independent]);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id, "independent");
    }

    #[test]
    fn placeholder_phone_numbers_do_not_merge_distinct_campsites() {
        let contacts = card_contacts(
            None,
            &serde_json::json!({"phone":"-; unknown; +381 11 123456"}),
        );
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].value, "+381 11 123456");
        let mut a = candidate("Camping", 20.3558, None, "a");
        let mut b = candidate("Camping", 20.3551, None, "b");
        a.card.contacts.push(CampsiteContact {
            kind: "phone".into(),
            value: "-".into(),
        });
        b.card.contacts.push(CampsiteContact {
            kind: "phone".into(),
            value: "unknown".into(),
        });
        assert!(!same_campsite(&a, &b));
        assert_eq!(deduplicate(vec![a, b]).len(), 2);
    }

    #[test]
    fn selected_conditions_are_required_before_match_count_and_distance() {
        let mut q = request();
        q.preferences.insert("has_shower".into(), true);
        q.preferences.insert("has_wifi".into(), true);
        let cards = rank_campsites(
            vec![
                ranked_card("unmet", 0.2, Some(false), Some(true)),
                ranked_card("unknown", 0.1, None, Some(true)),
                ranked_card("near-no-wifi", 1.0, Some(true), Some(false)),
                ranked_card("far-wifi", 10.0, Some(true), Some(true)),
                ranked_card("closer-wifi", 8.0, Some(true), Some(true)),
            ],
            &q,
        );
        assert_eq!(
            cards
                .iter()
                .map(|card| card.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "closer-wifi",
                "far-wifi",
                "unknown",
                "unmet",
                "near-no-wifi"
            ]
        );
        assert_eq!(
            cards
                .iter()
                .filter(|c| c.recommendation.as_ref().unwrap().is_recommended)
                .count(),
            1
        );
        assert!(cards[0].recommendation.as_ref().unwrap().is_recommended);
        assert_eq!(cards[0].recommendation.as_ref().unwrap().score, 2);
        assert_eq!(cards[0].recommendation.as_ref().unwrap().max_score, 2);
        for (card, status) in [(&cards[2], "unknown"), (&cards[3], "unmet")] {
            let recommendation = card.recommendation.as_ref().unwrap();
            assert_eq!(recommendation.status, "approximate");
            assert!(!recommendation.is_recommended);
            assert_eq!(recommendation.conditions.len(), 2);
            assert_eq!(
                recommendation
                    .conditions
                    .iter()
                    .find(|c| c.key == "has_shower")
                    .unwrap()
                    .status,
                status
            );
        }
    }
    #[test]
    fn unchecked_preferences_do_not_filter_or_mean_forbidden() {
        let mut query = request();
        query.preferences.insert("has_wifi".into(), false);
        let cards = rank_campsites(
            vec![
                ranked_card("with-wifi", 1.0, None, Some(true)),
                ranked_card("without-wifi", 2.0, None, Some(false)),
            ],
            &query,
        );
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().all(|card| {
            let result = card.recommendation.as_ref().unwrap();
            result.status == "confirmed" && result.conditions.is_empty() && !result.is_recommended
        }));
        let raw = serde_json::to_value(&query).unwrap();
        assert_eq!(raw["preferences"]["has_wifi"], false);
        let mut invalid = raw;
        invalid["preferences"]["has_wifi"] = serde_json::json!("preferred");
        assert!(serde_json::from_value::<CampsiteSearchRequest>(invalid).is_err());
    }
    #[test]
    fn enrichment_conflicts_stay_unknown_and_only_explicit_rental_can_pass() {
        let mut q = request();
        q.preferences.insert("has_shower".into(), true);
        let mut conflict = ranked_card("conflict", 1.0, Some(false), None);
        conflict.enrichment = Some(enrichment(&[("has_shower", Some(true))]));
        let mut supplement = ranked_card("supplement", 2.0, None, None);
        supplement.enrichment = Some(enrichment(&[("has_shower", Some(true))]));
        let mut site_conflict = ranked_card("site-conflict", 3.0, None, None);
        site_conflict.enrichment = Some(enrichment(&[
            ("has_shower", Some(true)),
            ("has_shower", Some(false)),
        ]));
        let cards = rank_campsites(vec![conflict, supplement, site_conflict], &q);
        assert_eq!(cards[0].id, "supplement");
        for card in &cards[1..] {
            assert_eq!(
                card.amenities
                    .iter()
                    .find(|a| a.key == "has_shower")
                    .unwrap()
                    .available,
                None
            );
            assert_eq!(card.recommendation.as_ref().unwrap().status, "approximate");
            assert_eq!(
                card.recommendation.as_ref().unwrap().conditions[0].status,
                "unknown"
            );
        }
        q.preferences.clear();
        q.tent_mode = TentMode::Rent;
        let mut pitches = ranked_card("tent-pitches", 1.0, None, None);
        pitches.enrichment = Some(enrichment(&[("tent_pitches", Some(true))]));
        pitches
            .enrichment
            .as_mut()
            .unwrap()
            .prices
            .push(CampsiteWebsitePrice {
                description: "Tent pitch".into(),
                amount: Some(10.0),
                currency: Some("EUR".into()),
                charging_unit: Some("night".into()),
                source_url: "https://example.invalid/prices".into(),
                evidence: "Tent pitch 10 EUR".into(),
                fetched_at: "2026-12-08T12:00:00Z".into(),
            });
        let mut rental = ranked_card("rental", 2.0, None, None);
        rental.enrichment = Some(enrichment(&[("tent_rental", Some(true))]));
        let cards = rank_campsites(vec![pitches, rental], &q);
        assert_eq!(cards[0].id, "rental");
        assert!(cards[0].recommendation.as_ref().unwrap().is_recommended);
        assert_eq!(
            cards[1].recommendation.as_ref().unwrap().conditions[0].status,
            "unknown"
        );
        assert_eq!(
            cards[1].recommendation.as_ref().unwrap().status,
            "approximate"
        );
    }
    #[test]
    fn no_requested_confirmation_means_no_recommendation_and_only_explicit_exclusions_apply() {
        let mut q = request();
        let cards = rank_campsites(vec![ranked_card("plain", 1.0, Some(true), Some(true))], &q);
        assert!(!cards[0].recommendation.as_ref().unwrap().is_recommended);
        q.preferences.insert("has_wifi".into(), true);
        let cards = rank_campsites(
            vec![
                ranked_card("unknown", 1.0, None, None),
                ranked_card("no", 2.0, None, Some(false)),
            ],
            &q,
        );
        assert!(cards
            .iter()
            .all(|card| !card.recommendation.as_ref().unwrap().is_recommended));
        q.preferences.insert("has_shower".into(), true);
        let cards = rank_campsites(
            vec![ranked_card("approximate-only", 1.0, None, Some(true))],
            &q,
        );
        assert!(!cards[0].recommendation.as_ref().unwrap().is_recommended);
        for tags in [
            serde_json::json!({"access":"no"}),
            serde_json::json!({"access":" Private "}),
            serde_json::json!({"informal":"yes"}),
            serde_json::json!({"backcountry":"yes"}),
        ] {
            assert!(excluded_from_recommendations(&tags));
        }
        for tags in [
            serde_json::json!({}),
            serde_json::json!({"camp_site":"basic"}),
            serde_json::json!({"access":"customers","informal":"no"}),
        ] {
            assert!(!excluded_from_recommendations(&tags));
        }
        q.preferences.insert("invented".into(), true);
        assert!(validate(&q, "2026-12-08").is_err());
    }
    #[test]
    fn duplicate_scripts_merge_contacts_and_sources_without_merging_distinct_sites() {
        let mut area = candidate(
            "Камп Дунав",
            20.3558,
            Some("https://www.campdunav.com/"),
            "https://www.openstreetmap.org/way/1",
        );
        let mut node = candidate(
            "Kamp Dunav",
            20.3551,
            Some("https://campdunav.com/"),
            "https://www.openstreetmap.org/node/2",
        );
        area.card.contacts = card_contacts(
            None,
            &serde_json::json!({"phone":"+381 69 8701 878; +381 11 2199072"}),
        );
        node.card.contacts = card_contacts(
            None,
            &serde_json::json!({"mobile":"+381698701878","email":"reception@campdunav.com"}),
        );
        assert!(same_campsite(&area, &node));
        let distant = candidate(
            "Kamp Dunav",
            21.0,
            Some("https://campdunav.com/"),
            "distant",
        );
        assert!(!same_campsite(&area, &distant));
        let unrelated = candidate(
            "Drugi kamp",
            20.3558,
            Some("https://campdunav.com/"),
            "different-name",
        );
        assert!(!same_campsite(&area, &unrelated));
        let no_evidence = candidate("Kamp Dunav", 20.3558, None, "no-evidence");
        assert!(!same_campsite(&area, &no_evidence));
        let cards = deduplicate(vec![node, area]);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].contacts.len(), 3);
        assert_eq!(cards[0].source_urls.len(), 2);
        assert!(cards[0].source_url.as_deref().unwrap().contains("/way/"));
    }
    #[test]
    fn links_distinguish_websites_social_profiles_and_bare_handles() {
        let tags = serde_json::json!({"website":"https://instagram.com/camp/","contact:website":"www.camp.example","contact:instagram":"camp.profile","contact:facebook":"CampPage"});
        let (website, socials) = card_links(Some("https://facebook.com/CampPage"), &tags);
        assert_eq!(website.as_deref(), Some("https://www.camp.example/"));
        assert!(socials.iter().any(|link| link.platform == "instagram"
            && link.url == "https://www.instagram.com/camp.profile/"));
        assert!(socials
            .iter()
            .any(|link| link.platform == "facebook"
                && link.url == "https://www.facebook.com/CampPage/"));
        let (website, socials) = card_links(
            Some("https://www.facebook.com/only-social"),
            &serde_json::json!({}),
        );
        assert!(website.is_none());
        assert_eq!(socials[0].platform, "facebook");
        assert_eq!(
            safe_website("www.longtour.org").as_deref(),
            Some("https://www.longtour.org/")
        );
        for value in [
            "javascript:alert(1)",
            "wordpress@campkalinovac.com",
            "https://user:pass@example.com",
        ] {
            assert!(safe_website(value).is_none());
        }
        assert_eq!(
            social_platform("https://instagram.com.evil.example/camp"),
            None
        );
        let a = candidate("Same camp", 20.0, Some("https://instagram.com/first"), "a");
        let b = candidate(
            "Same camp",
            20.0001,
            Some("https://instagram.com/second"),
            "b",
        );
        assert!(!same_campsite(&a, &b));
    }
    #[test]
    fn duplicate_merge_keeps_all_evidence_and_conflicts_through_ranking() {
        let mut a = candidate("Kamp", 20.0, Some("https://camp.example"), "a");
        let mut b = candidate("Kamp", 20.0001, Some("https://camp.example"), "b");
        a.card
            .amenities
            .iter_mut()
            .find(|v| v.key == "has_shower")
            .unwrap()
            .available = Some(false);
        b.card
            .amenities
            .iter_mut()
            .find(|v| v.key == "has_shower")
            .unwrap()
            .available = Some(true);
        a.card.enrichment = Some(enrichment(&[("has_shower", Some(true))]));
        b.card.enrichment = Some(enrichment(&[("has_wifi", Some(true))]));
        b.card.social_links.push(CampsiteSocialLink {
            platform: "instagram".into(),
            url: "https://instagram.com/camp".into(),
        });
        let merged = deduplicate(vec![a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].enrichment.as_ref().unwrap().facts.len(), 2);
        assert_eq!(merged[0].social_links.len(), 1);
        let mut query = request();
        query.preferences.insert("has_shower".into(), true);
        let ranked = rank_campsites(merged, &query);
        assert_eq!(
            ranked[0].recommendation.as_ref().unwrap().status,
            "approximate"
        );
        assert_eq!(
            ranked[0].recommendation.as_ref().unwrap().conditions[0].status,
            "unknown"
        );
        let ranked_again = rank_campsites(ranked, &query);
        assert_eq!(
            ranked_again[0].recommendation.as_ref().unwrap().status,
            "approximate"
        );
    }
    #[test]
    fn card_details_preserve_unknowns_contacts_and_safe_websites() {
        let amenities = card_amenities(Some(r#"{"has_toilet":true,"has_shower":false}"#));
        assert_eq!(amenities.len(), 8);
        assert_eq!(amenities[0].available, Some(true));
        assert_eq!(amenities[1].available, Some(false));
        assert_eq!(amenities[2].available, None);
        assert!(safe_website("javascript:alert(1)").is_none());
        assert!(safe_website("https://user:secret@example.com").is_none());
        assert_eq!(
            safe_website(" https://example.com ").as_deref(),
            Some("https://example.com/")
        );
        let tags =
            serde_json::json!({"phone":"123","contact:phone":"123","email":"camp@example.invalid"});
        let contacts = card_contacts(Some(r#"[{"kind":"phone","value":"123"}]"#), &tags);
        assert_eq!(contacts.len(), 2);
    }
    #[test]
    fn city_catalog_covers_municipal_centers_with_unique_valid_coordinates() {
        let list = cities();
        assert!(list.len() > 150);
        let ids: std::collections::HashSet<_> = list.iter().map(|city| city.id.as_str()).collect();
        assert_eq!(ids.len(), list.len());
        for city in &list {
            assert!(!city.name.is_empty());
            assert!((40.0..=47.0).contains(&city.latitude));
            assert!((18.0..=24.0).contains(&city.longitude));
        }
        for name in [
            "Prokuplje",
            "Kikinda",
            "Čajetina",
            "Sremski Karlovci",
            "Knjaževac",
        ] {
            assert!(list.iter().any(|city| city.name == name), "Missing {name}");
        }
        assert_eq!(list.iter().filter(|city| city.name == "Beograd").count(), 1);
    }
    #[test]
    fn validates_dates_city_and_radius() {
        let mut q = request();
        assert!(validate(&q, "2026-12-08").is_ok());
        for radius in [0.0, 200.001, f64::NAN, f64::INFINITY] {
            q.radius_km = radius;
            assert!(validate(&q, "2026-12-08").is_err());
        }
        q = request();
        assert!(validate(&q, "2026-12-09").is_err());
        q.departure = q.arrival.clone();
        assert!(validate(&q, "2026-12-08").is_err());
        q = request();
        q.city_id = "unknown".into();
        assert!(validate(&q, "2026-12-08").is_err());
    }
    #[test]
    fn spherical_distance_and_boundary() {
        assert_eq!(distance_km(44.0, 20.0, 44.0, 20.0), 0.0);
        let latitude = (25.0 / 6371.0_f64).to_degrees();
        assert!((distance_km(0.0, 0.0, latitude, 0.0) - 25.0).abs() < 1e-10);
        assert!(distance_km(0.0, 0.0, latitude + 0.0001, 0.0) > 25.0);
    }
    #[rocket::async_test]
    #[ignore = "Requires isolated TEST_CAMPING_DATABASE_URL with imported catalog"]
    async fn postgres_http_search() {
        use rocket::{http::ContentType, local::asynchronous::Client};
        let url =
            std::env::var("TEST_CAMPING_DATABASE_URL").expect("Set isolated test database URL");
        let figment = rocket::Config::figment().merge((
            "databases",
            serde_json::json!({"postgres":{"url":url,"pool_size":2}}),
        ));
        let client = Client::tracked(
            rocket::custom(figment)
                .attach(DbConnection::fairing())
                .attach(test_auth::Identity)
                .mount("/backend", routes![options, search, test_auth::session]),
        )
        .await
        .unwrap();
        client.get("/backend/test-camping-session").dispatch().await;
        let response = client.get("/backend/camping/options").dispatch().await;
        assert_eq!(response.status(), Status::Ok);
        let options: CampingSearchOptions = response.into_json().await.unwrap();
        assert_eq!(options.cities.len(), cities().len());
        let date = NaiveDate::parse_from_str(&options.today, "%Y-%m-%d").unwrap();
        let mut q = request();
        q.arrival = options.today;
        q.departure = date.succ_opt().unwrap().to_string();
        q.radius_km = 200.0;
        let response = client
            .post("/backend/camping/search")
            .header(ContentType::JSON)
            .body(serde_json::to_string(&q).unwrap())
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        let payload: CampsiteSearchResponse = response.into_json().await.unwrap();
        assert!(!payload.campsites.is_empty());
        assert!(payload
            .campsites
            .windows(2)
            .all(|pair| pair[0].distance_km <= pair[1].distance_km));
        assert!(payload
            .campsites
            .iter()
            .all(|camp| camp.distance_km <= 200.0));
        assert!(payload.campsites.iter().any(|camp| camp.name.is_none()));
        assert!(payload
            .campsites
            .iter()
            .all(|camp| camp.amenities.len() == 8));
        assert!(payload.campsites.iter().any(|camp| camp.website.is_some()));
        let kazalo = payload
            .campsites
            .iter()
            .find(|camp| {
                camp.source_url.as_deref() == Some("https://www.openstreetmap.org/way/1526695453")
            })
            .unwrap();
        assert_eq!(kazalo.website.as_deref(), Some("https://kampkazalo.rs/sr"));
        assert!(kazalo.contacts.iter().any(
            |contact| contact.kind == "email" && contact.value == "kampzalogorovanje@gmail.com"
        ));
        assert_eq!(
            kazalo
                .amenities
                .iter()
                .find(|a| a.key == "has_shower")
                .unwrap()
                .available,
            Some(true)
        );
        let mut local = q.clone();
        local.radius_km = 25.0;
        let local_response = client
            .post("/backend/camping/search")
            .header(ContentType::JSON)
            .body(serde_json::to_string(&local).unwrap())
            .dispatch()
            .await;
        assert_eq!(local_response.status(), Status::Ok);
        let local_payload: CampsiteSearchResponse = local_response.into_json().await.unwrap();
        let dunav: Vec<_> = local_payload
            .campsites
            .iter()
            .filter(|camp| {
                camp.name
                    .as_deref()
                    .is_some_and(|name| normalized_name(name) == "kampdunav")
            })
            .collect();
        assert_eq!(dunav.len(), 1);
        assert_eq!(dunav[0].source_urls.len(), 1);
        assert_eq!(
            dunav[0].website.as_deref(),
            Some("https://www.campdunav.com/")
        );
        assert_eq!(
            dunav[0]
                .contacts
                .iter()
                .filter(|contact| contact.kind == "phone")
                .count(),
            3
        );
        assert!(dunav[0]
            .contacts
            .iter()
            .any(|contact| contact.value == "campdunav@amkjedinstvo.rs"));
        for invalid in [0.0, 200.1] {
            q.radius_km = invalid;
            let response = client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(serde_json::to_string(&q).unwrap())
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::BadRequest);
        }
        q.radius_km = 25.0;
        q.arrival = "2000-01-01".into();
        assert_eq!(
            client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(serde_json::to_string(&q).unwrap())
                .dispatch()
                .await
                .status(),
            Status::BadRequest
        );
        assert_eq!(
            client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body("{}")
                .dispatch()
                .await
                .status(),
            Status::UnprocessableEntity
        );
        q.arrival = date.to_string();
        q.departure = q.arrival.clone();
        assert_eq!(
            client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(serde_json::to_string(&q).unwrap())
                .dispatch()
                .await
                .status(),
            Status::BadRequest
        );
    }
}
