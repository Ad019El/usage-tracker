//! Small time helpers shared by providers, the CLI and alert messages.

use chrono::{DateTime, TimeZone, Utc};

pub fn parse_rfc3339(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

pub fn from_epoch_secs(secs: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_opt(secs, 0).single()
}

pub fn from_epoch_millis(ms: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_millis_opt(ms).single()
}

/// "3h 12m", "2d 4h", "45m", "<1m".
pub fn human_duration(secs: i64) -> String {
    if secs < 60 {
        return "<1m".into();
    }
    let mins = secs / 60;
    let (d, h, m) = (mins / 1440, (mins % 1440) / 60, mins % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn durations() {
        assert_eq!(human_duration(5), "<1m");
        assert_eq!(human_duration(45 * 60), "45m");
        assert_eq!(human_duration(3 * 3600 + 12 * 60), "3h 12m");
        assert_eq!(human_duration(2 * 86400 + 4 * 3600 + 59), "2d 4h");
    }
    #[test]
    fn parses() {
        assert!(parse_rfc3339("2026-11-20T22:11:17.884Z").is_some());
        assert!(parse_rfc3339("2026-11-20T22:11:17+01:00").is_some());
        assert!(parse_rfc3339("nope").is_none());
        assert_eq!(from_epoch_secs(0).unwrap().timestamp(), 0);
    }
}
