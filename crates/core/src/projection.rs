//! Pace, burn rate and projections for one limit window.
//!
//! * **Pace**: used% divided by the share of the window that has elapsed. 1.0 means "on track to
//!   end the window exactly at 100%"; 1.5 means burning 50% faster than that.
//! * **Burn rate**: percent per hour, from recent samples of the same window (least squares over
//!   the last 90 minutes) or, without enough samples, the average since the window started.
//! * **Projected % at reset** and **time to limit** follow from the burn rate.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::history::Sample;
use crate::model::LimitWindow;

/// Meter colour band: green under 70%, amber 70-90%, red above 90%.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Ok,
    Warn,
    Critical,
}

pub fn level(percent: f64) -> Level {
    if percent > 90.0 {
        Level::Critical
    } else if percent >= 70.0 {
        Level::Warn
    } else {
        Level::Ok
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Projection {
    pub level: Level,
    pub seconds_to_reset: Option<i64>,
    /// When the current window started (reset time minus window length), so the weekly
    /// anchor is visible.
    pub window_start: Option<DateTime<Utc>>,
    /// 0..1 share of the window already elapsed.
    pub elapsed_fraction: Option<f64>,
    /// used% / elapsed% (see module docs).
    pub pace: Option<f64>,
    /// Percent per hour.
    pub burn_rate_per_hour: Option<f64>,
    /// Whether the burn rate came from recent samples (true) or the window average (false).
    pub burn_rate_recent: bool,
    pub projected_percent_at_reset: Option<f64>,
    /// Seconds until 100% at the current burn rate.
    pub time_to_limit_secs: Option<i64>,
    /// True when the current burn rate reaches 100% before the window resets.
    pub hits_limit_before_reset: bool,
}

const RECENT_SPAN_SECS: i64 = 90 * 60;
const MIN_SPAN_SECS: i64 = 10 * 60;
/// Two readings belong to the same window if their reset times are this close.
pub const SAME_CYCLE_TOLERANCE_SECS: i64 = 15 * 60;

pub fn same_cycle(a: Option<DateTime<Utc>>, b: Option<DateTime<Utc>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).num_seconds().abs() <= SAME_CYCLE_TOLERANCE_SECS,
        (None, None) => true,
        _ => false,
    }
}

/// Least-squares slope in percent per second.
fn slope(points: &[(f64, f64)]) -> Option<f64> {
    if points.len() < 2 {
        return None;
    }
    let n = points.len() as f64;
    let mx = points.iter().map(|p| p.0).sum::<f64>() / n;
    let my = points.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx <= f64::EPSILON {
        return None;
    }
    let sxy: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    Some(sxy / sxx)
}

pub fn project(w: &LimitWindow, samples: &[Sample], now: DateTime<Utc>) -> Projection {
    let used = w.used_percent;
    let seconds_to_reset = w.resets_at.map(|r| (r - now).num_seconds().max(0));
    let window_start = match (w.resets_at, w.window_seconds) {
        (Some(r), Some(s)) => Some(r - chrono::Duration::seconds(s)),
        _ => None,
    };
    if w.rolled_over {
        // The last reading belongs to a window that has already reset; we know when the new
        // window ends but nothing about its usage yet.
        return Projection {
            level: level(used),
            seconds_to_reset,
            window_start,
            elapsed_fraction: None,
            pace: None,
            burn_rate_per_hour: None,
            burn_rate_recent: false,
            projected_percent_at_reset: None,
            time_to_limit_secs: None,
            hits_limit_before_reset: false,
        };
    }
    let elapsed_secs = match (w.window_seconds, seconds_to_reset) {
        (Some(win), Some(left)) if win > 0 => Some((win - left).clamp(0, win)),
        _ => None,
    };
    let elapsed_fraction = match (elapsed_secs, w.window_seconds) {
        (Some(e), Some(win)) if win > 0 => Some(e as f64 / win as f64),
        _ => None,
    };
    let pace = elapsed_fraction
        .filter(|f| *f >= 0.02)
        .map(|f| used / (f * 100.0));

    // Recent burn rate from samples in the same cycle, ending with the current reading.
    let anchor = w.observed_at.min(now);
    let mut pts: Vec<(f64, f64)> = samples
        .iter()
        .filter(|s| same_cycle(s.resets_at, w.resets_at))
        .filter(|s| (anchor - s.at).num_seconds() <= RECENT_SPAN_SECS && s.at <= anchor)
        .map(|s| ((s.at - anchor).num_seconds() as f64, s.used))
        .collect();
    if !pts.iter().any(|p| p.0 == 0.0) {
        pts.push((0.0, used));
    }
    let span = pts.iter().map(|p| p.0).fold(0.0f64, f64::min).abs();
    let recent = if span >= MIN_SPAN_SECS as f64 {
        slope(&pts).map(|s| s.max(0.0))
    } else {
        None
    };
    let average = elapsed_secs.filter(|e| *e >= 300).map(|e| used / e as f64);
    let (rate_per_sec, burn_rate_recent) = match (recent, average) {
        (Some(r), _) => (Some(r), true),
        (None, Some(a)) => (Some(a), false),
        _ => (None, false),
    };

    // Time already passed since the reading was taken counts toward the projection.
    let since_obs = (now - anchor).num_seconds().max(0) as f64;
    let now_used = rate_per_sec.map(|r| used + r * since_obs).unwrap_or(used);
    let projected = match (rate_per_sec, seconds_to_reset) {
        (Some(r), Some(left)) => Some((now_used + r * left as f64).min(999.0)),
        _ => None,
    };
    let time_to_limit_secs = if used >= 100.0 {
        Some(0)
    } else {
        rate_per_sec
            .filter(|r| *r > 0.0)
            .map(|r| (((100.0 - now_used).max(0.0)) / r) as i64)
    };
    let hits_limit_before_reset = match (time_to_limit_secs, seconds_to_reset) {
        (Some(t), Some(left)) => t < left,
        (Some(t), None) => t == 0,
        _ => false,
    };

    Projection {
        level: level(used),
        seconds_to_reset,
        window_start,
        elapsed_fraction,
        pace,
        burn_rate_per_hour: rate_per_sec.map(|r| r * 3600.0),
        burn_rate_recent,
        projected_percent_at_reset: projected,
        time_to_limit_secs,
        hits_limit_before_reset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LimitScope, LimitSource};
    use chrono::{Duration, TimeZone};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap()
    }

    fn win(used: f64, left_secs: i64, window: i64) -> LimitWindow {
        LimitWindow {
            key: "five_hour".into(),
            label: "5h".into(),
            scope: LimitScope::Session,
            model: None,
            used_percent: used,
            resets_at: Some(now() + Duration::seconds(left_secs)),
            window_seconds: Some(window),
            source: LimitSource::VendorCache,
            observed_at: now(),
            rolled_over: false,
        }
    }

    #[test]
    fn levels() {
        assert_eq!(level(69.9), Level::Ok);
        assert_eq!(level(70.0), Level::Warn);
        assert_eq!(level(90.0), Level::Warn);
        assert_eq!(level(90.1), Level::Critical);
    }

    #[test]
    fn average_pace_without_samples() {
        // 2.5h into a 5h window at 50%: exactly on pace, projects to 100%.
        let p = project(&win(50.0, 9000, 18000), &[], now());
        assert!((p.elapsed_fraction.unwrap() - 0.5).abs() < 1e-9);
        assert!((p.pace.unwrap() - 1.0).abs() < 1e-9);
        assert!(!p.burn_rate_recent);
        assert!((p.burn_rate_per_hour.unwrap() - 20.0).abs() < 1e-9);
        assert!((p.projected_percent_at_reset.unwrap() - 100.0).abs() < 1e-6);
        assert_eq!(p.time_to_limit_secs, Some(9000));
        assert!(!p.hits_limit_before_reset);
    }

    #[test]
    fn recent_samples_drive_burn_rate() {
        // 1h into the window at 40%, but the last 30 minutes went 20% -> 40% (40%/h).
        let w = win(40.0, 4 * 3600, 18000);
        let samples = vec![
            Sample {
                at: now() - Duration::minutes(30),
                used: 20.0,
                resets_at: w.resets_at,
            },
            Sample {
                at: now() - Duration::minutes(15),
                used: 30.0,
                resets_at: w.resets_at,
            },
        ];
        let p = project(&w, &samples, now());
        assert!(p.burn_rate_recent);
        assert!((p.burn_rate_per_hour.unwrap() - 40.0).abs() < 1e-6);
        assert_eq!(p.time_to_limit_secs, Some(5400));
        assert!(p.hits_limit_before_reset);
        assert!(p.projected_percent_at_reset.unwrap() > 100.0);
    }

    #[test]
    fn samples_from_previous_cycle_are_ignored() {
        let w = win(10.0, 4 * 3600, 18000);
        let samples = vec![Sample {
            at: now() - Duration::minutes(30),
            used: 90.0,
            resets_at: Some(now() - Duration::hours(1)),
        }];
        let p = project(&w, &samples, now());
        assert!(!p.burn_rate_recent);
    }

    #[test]
    fn at_limit() {
        let p = project(&win(100.0, 600, 18000), &[], now());
        assert_eq!(p.time_to_limit_secs, Some(0));
        assert!(p.hits_limit_before_reset);
        assert_eq!(p.level, Level::Critical);
    }

    #[test]
    fn rolled_over_window_has_no_projection() {
        let mut w = win(0.0, 3600, 18000);
        w.rolled_over = true;
        let p = project(&w, &[], now());
        assert_eq!(p.seconds_to_reset, Some(3600));
        assert!(p.pace.is_none() && p.projected_percent_at_reset.is_none());
    }

    #[test]
    fn unknown_reset_has_no_projection() {
        let mut w = win(30.0, 0, 18000);
        w.resets_at = None;
        let p = project(&w, &[], now());
        assert!(p.projected_percent_at_reset.is_none());
        assert!(p.pace.is_none());
    }
}
