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
    pub amenities: Vec<CampsiteAmenity>,
    pub contacts: Vec<CampsiteContact>,
    pub restrictions: Vec<String>,
    pub source_url: Option<String>,
    pub source_urls: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CampsiteSearchResponse {
    pub city: CampingCity,
    pub radius_km: f64,
    pub arrival: String,
    pub departure: String,
    pub campsites: Vec<NearbyCampsite>,
}
