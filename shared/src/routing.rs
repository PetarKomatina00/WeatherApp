//! Public car-routing contract. Distances are meters and durations are seconds.
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
}

impl Coordinates {
    pub fn is_valid(&self) -> bool {
        self.latitude.is_finite()
            && self.longitude.is_finite()
            && (-90.0..=90.0).contains(&self.latitude)
            && (-180.0..=180.0).contains(&self.longitude)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RouteRequest {
    pub origin: Coordinates,
    pub destination: Coordinates,
}

impl RouteRequest {
    pub fn is_valid(&self) -> bool {
        self.origin.is_valid() && self.destination.is_valid() && self.origin != self.destination
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RouteResponse {
    pub distance_meters: f64,
    pub duration_seconds: f64,
    /// Ordered road geometry, with named latitude/longitude fields.
    pub geometry: Vec<Coordinates>,
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct RouteError {
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_coordinates_and_identical_endpoints() {
        let origin = Coordinates {
            latitude: 44.8,
            longitude: 20.4,
        };
        assert!(!RouteRequest {
            origin,
            destination: origin
        }
        .is_valid());
        for latitude in [f64::NAN, f64::INFINITY, 90.1] {
            assert!(!Coordinates {
                latitude,
                longitude: 20.4
            }
            .is_valid());
        }
        assert!(!Coordinates {
            latitude: 44.8,
            longitude: -180.1
        }
        .is_valid());
        assert!(RouteRequest {
            origin,
            destination: Coordinates {
                latitude: 43.3,
                longitude: 21.9
            }
        }
        .is_valid());
    }
}
