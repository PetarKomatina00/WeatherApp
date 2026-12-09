//! Read website evidence without altering the original OSM catalog.
use diesel::{prelude::*, sql_types::Text};
use shared::camping::CampsiteEnrichment;
use std::collections::HashMap;

#[derive(QueryableByName)]
struct WebsiteDocument {
    #[diesel(sql_type = Text)]
    campsite_id: String,
    #[diesel(sql_type = Text)]
    document: String,
}

pub fn load(conn: &mut PgConnection) -> QueryResult<HashMap<String, CampsiteEnrichment>> {
    let rows = diesel::sql_query(
        "SELECT campsite_id::text, document::text FROM campsite_enrichments ORDER BY campsite_id, provider",
    )
    .load::<WebsiteDocument>(conn)?;
    let mut documents: HashMap<String, CampsiteEnrichment> = HashMap::new();
    for row in rows {
        let document: CampsiteEnrichment = serde_json::from_str(&row.document)
            .map_err(|error| diesel::result::Error::DeserializationError(Box::new(error)))?;
        if let Some(existing) = documents.get_mut(&row.campsite_id) {
            merge(existing, document);
        } else {
            documents.insert(row.campsite_id, document);
        }
    }
    Ok(documents)
}

/// Keep all independent website claims when OSM representations are consolidated.
pub fn merge(existing: &mut CampsiteEnrichment, other: CampsiteEnrichment) {
    existing.fetched_at = existing.fetched_at.clone().max(other.fetched_at);
    existing.sources.extend(other.sources);
    existing.sources.sort();
    existing.sources.dedup();
    for fact in other.facts {
        if !existing.facts.iter().any(|value| {
            value.key == fact.key
                && value.value == fact.value
                && value.confirmed == fact.confirmed
                && value.source_url == fact.source_url
                && value.fetched_at == fact.fetched_at
                && value.evidence == fact.evidence
                && value.label == fact.label
        }) {
            existing.facts.push(fact);
        }
    }
    for price in other.prices {
        if !existing.prices.iter().any(|value| {
            value.description == price.description
                && value.amount == price.amount
                && value.currency == price.currency
                && value.charging_unit == price.charging_unit
                && value.source_url == price.source_url
                && value.fetched_at == price.fetched_at
                && value.evidence == price.evidence
        }) {
            existing.prices.push(price);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{rocket_routes::camping_route, DbConnection};
    use rocket::{
        http::{ContentType, Status},
        local::asynchronous::Client,
    };
    use shared::camping::*;

    /// Read-only integration check against a migrated catalog with both official crawls applied.
    #[rocket::async_test]
    #[ignore = "Requires TEST_CAMPING_DATABASE_URL with both website documents"]
    async fn website_documents_reach_ranked_search() {
        let url = std::env::var("TEST_CAMPING_DATABASE_URL").expect("Set test database URL");
        let config = rocket::Config::figment().merge((
            "databases",
            serde_json::json!({"postgres":{"url":url,"pool_size":2}}),
        ));
        let client = Client::tracked(
            rocket::custom(config)
                .attach(DbConnection::fairing())
                .attach(camping_route::test_auth::Identity)
                .mount(
                    "/backend",
                    rocket::routes![
                        camping_route::options,
                        camping_route::search,
                        camping_route::test_auth::session
                    ],
                ),
        )
        .await
        .unwrap();
        client.get("/backend/test-camping-session").dispatch().await;
        for invalid in [
            "{",
            r#"{"city_id":"beograd","radius_km":50,"arrival":"2026-12-08","departure":"2026-12-09","preferences":{"has_wifi":"preferred"}}"#,
        ] {
            let response = client
                .post("/backend/camping/search")
                .header(ContentType::JSON)
                .body(invalid)
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::BadRequest);
            let payload: serde_json::Value = response
                .into_json()
                .await
                .expect("Bad input still returns JSON");
            assert_eq!(
                payload["error"],
                "Izabrani podaci nisu prihvaćeni. Osvežite stranicu i pokušajte ponovo."
            );
        }
        let options: CampingSearchOptions = client
            .get("/backend/camping/options")
            .dispatch()
            .await
            .into_json()
            .await
            .unwrap();
        let arrival = chrono::NaiveDate::parse_from_str(&options.today, "%Y-%m-%d").unwrap();
        let query = serde_json::json!({
            "city_id":"beograd", "radius_km":50, "arrival":options.today,
            "departure":arrival.succ_opt().unwrap().to_string(), "tent_mode":"own",
            "preferences":{"has_shower":true,"has_parking":true,"has_wifi":true}
        });
        let response = client
            .post("/backend/camping/search")
            .header(ContentType::JSON)
            .body(query.to_string())
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        let payload: CampsiteSearchResponse = response.into_json().await.unwrap();
        for host in ["campdunav.com", "campingbelgradeavala.com"] {
            let camp = payload
                .campsites
                .iter()
                .find(|camp| {
                    camp.website
                        .as_deref()
                        .is_some_and(|url| url.contains(host))
                })
                .expect("Official campsite in range");
            let data = camp
                .enrichment
                .as_ref()
                .expect("Website evidence reaches API");
            assert!(!data.facts.is_empty());
            assert!(!data.prices.is_empty());
            assert!(data
                .facts
                .iter()
                .all(|fact| !fact.evidence.is_empty() && !fact.fetched_at.is_empty()));
            assert!(camp.recommendation.is_some());
        }
        for camp in &payload.campsites {
            let result = camp.recommendation.as_ref().unwrap();
            if result.status == "confirmed" {
                assert!(result
                    .conditions
                    .iter()
                    .filter(|c| c.requirement == RequirementLevel::Required)
                    .all(|c| c.status == "confirmed"));
            }
            if result.is_recommended {
                assert_eq!(result.status, "confirmed");
            }
        }
        let mut rental_query = query;
        rental_query["tent_mode"] = serde_json::json!("rent");
        let response = client
            .post("/backend/camping/search")
            .header(ContentType::JSON)
            .body(rental_query.to_string())
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        let rental: CampsiteSearchResponse = response.into_json().await.unwrap();
        for camp in rental
            .campsites
            .iter()
            .filter(|camp| camp.enrichment.is_some())
        {
            let result = camp.recommendation.as_ref().unwrap();
            let condition = result
                .conditions
                .iter()
                .find(|condition| condition.key == "tent_rental")
                .unwrap();
            // Pitch prices cannot satisfy the rental condition without explicit evidence.
            let has_rental_evidence = camp
                .enrichment
                .as_ref()
                .unwrap()
                .facts
                .iter()
                .any(|fact| fact.key == "tent_rental" && fact.confirmed == Some(true));
            if !has_rental_evidence {
                assert_ne!(condition.status, "confirmed");
            }
        }
    }
}
