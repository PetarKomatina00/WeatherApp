use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct CampingCity {
    pub id: String,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CampingSearchOptions {
    pub today: String,
    pub cities: Vec<CampingCity>,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteSearchRequest {
    pub city_id: String,
    pub radius_km: f64,
    pub arrival: String,
    pub departure: String,
    #[serde(default)]
    pub preferences: std::collections::BTreeMap<String, bool>,
    #[serde(default)]
    pub tent_mode: TentMode,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteAmenity {
    pub key: String,
    pub label: String,
    pub available: Option<bool>,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteContact {
    pub kind: String,
    pub value: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct CampsiteSocialLink {
    pub platform: String,
    pub url: String,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct NearbyCampsite {
    pub id: String,
    pub name: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub distance_km: f64,
    pub city: Option<String>,
    pub region: Option<String>,
    pub description: Option<String>,
    pub website: Option<String>,
    #[serde(default)]
    pub social_links: Vec<CampsiteSocialLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicting_amenities: Vec<String>,
    pub amenities: Vec<CampsiteAmenity>,
    pub contacts: Vec<CampsiteContact>,
    pub restrictions: Vec<String>,
    pub source_url: Option<String>,
    pub source_urls: Vec<String>,
    #[serde(default)]
    pub enrichment: Option<CampsiteEnrichment>,
    #[serde(default)]
    pub recommendation: Option<CampsiteRecommendation>,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteSearchResponse {
    pub city: CampingCity,
    pub radius_km: f64,
    pub arrival: String,
    pub departure: String,
    pub campsites: Vec<NearbyCampsite>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequirementLevel {
    Required,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TentMode {
    #[default]
    Own,
    Rent,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteCondition {
    pub key: String,
    pub label: String,
    pub requirement: RequirementLevel,
    /// confirmed, unknown or unmet.
    pub status: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteRecommendation {
    /// confirmed or approximate; approximate never satisfies all mandatory conditions.
    pub status: String,
    pub is_recommended: bool,
    pub score: u32,
    pub max_score: u32,
    pub conditions: Vec<CampsiteCondition>,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteWebsiteFact {
    pub key: String,
    pub label: String,
    pub value: String,
    pub confirmed: Option<bool>,
    pub source_url: String,
    pub evidence: String,
    pub fetched_at: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteWebsitePrice {
    pub description: String,
    pub amount: Option<f64>,
    pub currency: Option<String>,
    pub charging_unit: Option<String>,
    pub source_url: String,
    pub evidence: String,
    pub fetched_at: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteEnrichment {
    pub fetched_at: String,
    pub sources: Vec<String>,
    pub facts: Vec<CampsiteWebsiteFact>,
    pub prices: Vec<CampsiteWebsitePrice>,
}
