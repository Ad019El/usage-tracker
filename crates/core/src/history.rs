//! Rolling history of limit readings (`~/.tracker/history.json`), used for burn-rate estimates.
//! Holds only percentages and timestamps.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub at: DateTime<Utc>,
    pub used: f64,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    /// Key: `<account id>|<limit key>`.
    pub series: BTreeMap<String, Vec<Sample>>,
}

const KEEP: i64 = 8; // days
const MAX_PER_SERIES: usize = 2000;

pub fn key(account_id: &str, limit_key: &str) -> String {
    format!("{account_id}|{limit_key}")
}

impl History {
    /// Add a reading unless one with the same observation time is already stored.
    pub fn record(&mut self, key: &str, s: Sample) {
        let v = self.series.entry(key.to_string()).or_default();
        if v.iter().any(|x| x.at == s.at) {
            return;
        }
        v.push(s);
        v.sort_by_key(|x| x.at);
        if v.len() > MAX_PER_SERIES {
            let drop = v.len() - MAX_PER_SERIES;
            v.drain(..drop);
        }
    }

    pub fn samples(&self, key: &str) -> &[Sample] {
        self.series.get(key).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn prune(&mut self, now: DateTime<Utc>) {
        let cutoff = now - Duration::days(KEEP);
        for v in self.series.values_mut() {
            v.retain(|s| s.at >= cutoff);
        }
        self.series.retain(|_, v| !v.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn records_unique_sorted_and_prunes() {
        let t = Utc.with_ymd_and_hms(2026, 1, 10, 0, 0, 0).unwrap();
        let mut h = History::default();
        h.record(
            "a|x",
            Sample {
                at: t,
                used: 2.0,
                resets_at: None,
            },
        );
        h.record(
            "a|x",
            Sample {
                at: t - Duration::hours(1),
                used: 1.0,
                resets_at: None,
            },
        );
        h.record(
            "a|x",
            Sample {
                at: t,
                used: 3.0,
                resets_at: None,
            },
        );
        assert_eq!(h.samples("a|x").len(), 2);
        assert_eq!(h.samples("a|x")[0].used, 1.0);
        h.record(
            "a|old",
            Sample {
                at: t - Duration::days(30),
                used: 1.0,
                resets_at: None,
            },
        );
        h.prune(t);
        assert!(h.samples("a|old").is_empty());
        assert_eq!(h.series.len(), 1);
    }
}
