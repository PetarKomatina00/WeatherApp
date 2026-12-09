//! Product thresholds for available forecast intervals, not official weather alerts.
use super::ForecastSlot;
use chrono::{DateTime, Utc};
use serde::Serialize;

#[derive(Clone, Copy)]
pub(super) struct Thresholds {
    wind: f64,
    gust: f64,
    rain: f64,
    cold: f64,
    heat: f64,
}
impl Default for Thresholds {
    fn default() -> Self {
        Self {
            wind: 10.0,
            gust: 15.0,
            rain: 10.0,
            cold: 5.0,
            heat: 32.0,
        }
    }
}
impl Thresholds {
    pub(super) fn configured() -> Result<Self, ()> {
        Self::read(|name| std::env::var(name).ok())
    }
    fn read(get: impl Fn(&str) -> Option<String>) -> Result<Self, ()> {
        let defaults = Self::default();
        let read = |name, fallback: f64| -> Result<f64, ()> {
            let value = match get(name) {
                Some(value) => value.parse::<f64>().map_err(|_| ())?,
                None => fallback,
            };
            value.is_finite().then_some(value).ok_or(())
        };
        let result = Self {
            wind: read("CAMPING_WARNING_WIND_M_S", defaults.wind)?,
            gust: read("CAMPING_WARNING_GUST_M_S", defaults.gust)?,
            rain: read("CAMPING_WARNING_RAIN_MM_3H", defaults.rain)?,
            cold: read("CAMPING_WARNING_COLD_C", defaults.cold)?,
            heat: read("CAMPING_WARNING_HEAT_C", defaults.heat)?,
        };
        if result.wind <= 0.0
            || result.gust <= 0.0
            || result.rain <= 0.0
            || result.cold >= result.heat
            || result.cold < -100.0
            || result.heat > 70.0
        {
            return Err(());
        }
        Ok(result)
    }
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ForecastWarning {
    code: &'static str,
    #[schema(value_type = String, format = DateTime)]
    timestamp: DateTime<Utc>,
    value: Option<f64>,
    threshold: Option<f64>,
    unit: Option<&'static str>,
}

pub(super) fn evaluate(slots: &[ForecastSlot], thresholds: Thresholds) -> Vec<ForecastWarning> {
    let mut warnings = Vec::new();
    for slot in slots {
        let mut add = |code, value, threshold, unit| {
            warnings.push(ForecastWarning {
                code,
                timestamp: slot.timestamp,
                value,
                threshold,
                unit,
            })
        };
        if slot.thunderstorm || slot.weather_ids.iter().any(|id| (200..300).contains(id)) {
            add("thunderstorm", None, None, None);
        }
        if slot.wind_m_s >= thresholds.wind {
            add(
                "strong_wind",
                Some(slot.wind_m_s),
                Some(thresholds.wind),
                Some("m/s"),
            );
        }
        if let Some(gust) = slot.gust_m_s.filter(|gust| *gust >= thresholds.gust) {
            add(
                "strong_gust",
                Some(gust),
                Some(thresholds.gust),
                Some("m/s"),
            );
        }
        if slot.rain_mm_3h >= thresholds.rain {
            add(
                "heavy_rain",
                Some(slot.rain_mm_3h),
                Some(thresholds.rain),
                Some("mm/3h"),
            );
        }
        if slot.temperature_c <= thresholds.cold {
            add(
                "low_temperature",
                Some(slot.temperature_c),
                Some(thresholds.cold),
                Some("°C"),
            );
        }
        if slot.temperature_c >= thresholds.heat {
            add(
                "high_temperature",
                Some(slot.temperature_c),
                Some(thresholds.heat),
                Some("°C"),
            );
        }
        if slot.snow_mm_3h > 0.0 || slot.weather_ids.iter().any(|id| (600..700).contains(id)) {
            add(
                "snow",
                (slot.snow_mm_3h > 0.0).then_some(slot.snow_mm_3h),
                None,
                Some("mm/3h"),
            );
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slot() -> ForecastSlot {
        ForecastSlot {
            timestamp: "2026-12-09T12:00:00Z".parse().unwrap(),
            temperature_c: 18.0,
            weather_ids: vec![800],
            description: "Clear".into(),
            rain_mm_3h: 0.0,
            snow_mm_3h: 0.0,
            precipitation_probability: 1.0,
            wind_m_s: 0.0,
            gust_m_s: None,
            thunderstorm: false,
        }
    }
    #[test]
    fn inclusive_thresholds_and_probability_alone_does_not_trigger_rain() {
        let mut sample = slot();
        assert!(evaluate(&[sample.clone()], Thresholds::default()).is_empty());
        sample.wind_m_s = 9.99;
        sample.gust_m_s = Some(14.99);
        sample.rain_mm_3h = 9.99;
        sample.temperature_c = 5.01;
        assert!(evaluate(&[sample.clone()], Thresholds::default()).is_empty());
        sample.wind_m_s = 10.0;
        sample.gust_m_s = Some(15.0);
        sample.rain_mm_3h = 10.0;
        sample.temperature_c = 5.0;
        let found = evaluate(&[sample.clone()], Thresholds::default());
        assert_eq!(
            found.iter().map(|w| w.code).collect::<Vec<_>>(),
            vec![
                "strong_wind",
                "strong_gust",
                "heavy_rain",
                "low_temperature"
            ]
        );
        assert_eq!(found[1].value, Some(15.0));
        sample = slot();
        sample.temperature_c = 31.99;
        assert!(evaluate(&[sample.clone()], Thresholds::default()).is_empty());
        sample.temperature_c = 32.0;
        assert_eq!(
            evaluate(&[sample], Thresholds::default())[0].code,
            "high_temperature"
        );
    }
    #[test]
    fn phenomena_use_codes_or_explicit_amount_without_inventing_snow_volume() {
        let mut sample = slot();
        sample.weather_ids = vec![211, 611];
        let warnings = evaluate(&[sample.clone()], Thresholds::default());
        assert_eq!(
            warnings.iter().map(|w| w.code).collect::<Vec<_>>(),
            vec!["thunderstorm", "snow"]
        );
        assert_eq!(warnings[1].value, None);
        sample.weather_ids = vec![800];
        sample.snow_mm_3h = 1.0;
        assert_eq!(
            evaluate(&[sample], Thresholds::default())[0].value,
            Some(1.0)
        );
    }
    #[test]
    fn configuration_is_validated_and_overrides_defaults() {
        assert!(Thresholds::read(|_| None).is_ok());
        for (name, value) in [
            ("CAMPING_WARNING_WIND_M_S", "0"),
            ("CAMPING_WARNING_GUST_M_S", "NaN"),
            ("CAMPING_WARNING_COLD_C", "40"),
            ("CAMPING_WARNING_RAIN_MM_3H", "bad"),
        ] {
            assert!(Thresholds::read(|key| (key == name).then(|| value.into())).is_err());
        }
        let mut sample = slot();
        sample.wind_m_s = 8.0;
        let thresholds =
            Thresholds::read(|key| (key == "CAMPING_WARNING_WIND_M_S").then(|| "8".into()))
                .unwrap();
        assert_eq!(evaluate(&[sample], thresholds)[0].code, "strong_wind");
    }
}
