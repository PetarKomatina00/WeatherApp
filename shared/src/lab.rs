use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateRun {
    pub cities: Vec<String>,
    pub requests: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabRun {
    pub id: String,
    pub cities: Vec<String>,
    pub requests: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Received,
    CacheHit,
    Leader,
    Waiting,
    ProviderStarted,
    ProviderFinished,
    Published,
    Completed,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabEvent {
    pub sequence: u64,
    pub at_ms: u64,
    pub request_id: u32,
    pub instance: String,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RequestResult {
    ColdCache,
    CacheHit,
    Failed,
    Waiting,
    Processing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RequestOutcome {
    pub request_id: u32,
    pub instance: String,
    pub at_ms: u64,
    pub outcome: RequestResult,
}

/// Collapse event history into the current, truthful result of each request.
pub fn request_outcomes(events: &[LabEvent]) -> Vec<RequestOutcome> {
    let mut ordered: Vec<_> = events.iter().collect();
    ordered.sort_by_key(|event| event.sequence);
    let mut rows = std::collections::BTreeMap::new();
    for event in ordered {
        let (row, provider) = rows.entry(event.request_id).or_insert_with(|| {
            (
                RequestOutcome {
                    request_id: event.request_id,
                    instance: event.instance.clone(),
                    at_ms: event.at_ms,
                    outcome: RequestResult::Processing,
                },
                false,
            )
        });
        row.at_ms = event.at_ms;
        row.instance.clone_from(&event.instance);
        if event.kind == EventKind::ProviderStarted {
            *provider = true;
        }
        let terminal = matches!(
            row.outcome,
            RequestResult::ColdCache | RequestResult::CacheHit | RequestResult::Failed
        );
        match event.kind {
            EventKind::Failed => row.outcome = RequestResult::Failed,
            EventKind::Completed if row.outcome != RequestResult::Failed => {
                row.outcome = if *provider {
                    RequestResult::ColdCache
                } else {
                    RequestResult::CacheHit
                };
            }
            EventKind::Waiting if !terminal => row.outcome = RequestResult::Waiting,
            _ => {}
        }
    }
    rows.into_values().map(|(row, _)| row).collect()
}

impl CreateRun {
    /// Requests is the total run budget, shared equally among distinct cities.
    pub fn normalized(self) -> Result<Self, &'static str> {
        let cities: Vec<String> = self
            .cities
            .iter()
            .map(|city| city.trim().to_owned())
            .collect();
        if !(1..=3).contains(&cities.len())
            || (cities.len() == 1 && ![10, 20, 40, 60].contains(&self.requests))
            || (cities.len() > 1 && self.requests != 60)
        {
            return Err("Invalid city count or request budget");
        }
        let mut seen = std::collections::HashSet::new();
        for city in &cities {
            if city.is_empty()
                || city.chars().count() > 80
                || !city
                    .chars()
                    .all(|c| c.is_alphabetic() || " ,.-'".contains(c))
                || !seen.insert(city.to_ascii_lowercase())
            {
                return Err("Cities must be valid and distinct");
            }
        }
        Ok(Self {
            cities,
            requests: self.requests,
        })
    }
}

impl LabRun {
    /// Interleave cities so requests for every city can contend concurrently.
    pub fn city_for(&self, index: u32) -> Option<&str> {
        if index == 0 || index > self.requests || self.cities.is_empty() {
            return None;
        }
        Some(self.cities[(index as usize - 1) % self.cities.len()].as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(id: u32, sequence: u64, kind: EventKind) -> LabEvent {
        LabEvent {
            sequence,
            at_ms: sequence,
            request_id: id,
            instance: "backend-1".into(),
            kind,
        }
    }
    #[test]
    fn final_rows_replace_waiting_and_history_with_one_result_per_request() {
        let events = vec![
            event(1, 1, EventKind::Leader),
            event(2, 2, EventKind::Waiting),
            event(1, 3, EventKind::ProviderStarted),
            event(1, 4, EventKind::Completed),
            event(2, 5, EventKind::Completed),
            event(3, 6, EventKind::CacheHit),
            event(3, 7, EventKind::Completed),
        ];
        let rows = request_outcomes(&events);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.iter().map(|row| row.outcome).collect::<Vec<_>>(),
            vec![
                RequestResult::ColdCache,
                RequestResult::CacheHit,
                RequestResult::CacheHit
            ]
        );
    }
    #[test]
    fn incomplete_and_failed_requests_are_never_reported_as_success() {
        let rows = request_outcomes(&[
            event(1, 1, EventKind::ProviderStarted),
            event(1, 2, EventKind::Failed),
            event(2, 3, EventKind::Waiting),
            event(3, 4, EventKind::CacheHit),
        ]);
        assert_eq!(
            rows.iter().map(|row| row.outcome).collect::<Vec<_>>(),
            vec![
                RequestResult::Failed,
                RequestResult::Waiting,
                RequestResult::Processing
            ]
        );
    }
    #[test]
    fn out_of_order_and_duplicate_events_do_not_restore_waiting_after_completion() {
        let rows = request_outcomes(&[
            event(1, 3, EventKind::Completed),
            event(1, 1, EventKind::Waiting),
            event(1, 3, EventKind::Completed),
        ]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].outcome, RequestResult::CacheHit);
        assert_eq!(rows[0].at_ms, 3);
    }
}

#[cfg(test)]
mod multi_city_tests {
    use super::*;
    #[test]
    fn allocates_sixty_requests_equally_and_rejects_duplicate_cities() {
        for cities in [
            vec!["Belgrade", "Novi Sad"],
            vec!["Belgrade", "Novi Sad", "Nis"],
        ] {
            let input = CreateRun {
                cities: cities.iter().map(|s| s.to_string()).collect(),
                requests: 60,
            }
            .normalized()
            .unwrap();
            let run = LabRun {
                id: "test".into(),
                cities: input.cities,
                requests: 60,
            };
            for city in &run.cities {
                assert_eq!(
                    (1..=60)
                        .filter(|index| run.city_for(*index) == Some(city.as_str()))
                        .count(),
                    60 / run.cities.len()
                );
            }
            assert_eq!(run.city_for(0), None);
            assert_eq!(run.city_for(61), None);
        }
        for input in [
            CreateRun {
                cities: vec!["Belgrade".into(), " belgrade ".into()],
                requests: 60,
            },
            CreateRun {
                cities: vec!["Belgrade".into(), "Nis".into()],
                requests: 30,
            },
            CreateRun {
                cities: vec![],
                requests: 60,
            },
            CreateRun {
                cities: vec!["A".into(), "B".into(), "C".into(), "D".into()],
                requests: 60,
            },
        ] {
            assert!(input.normalized().is_err());
        }
    }
}
