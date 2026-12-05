//! API-equivalent cost estimates from a bundled price table (`data/pricing.json`).
//!
//! Subscription plans are not billed per token; the number is shown as "API-equivalent cost"
//! so users can compare plans and spot expensive sessions.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::model::{ProviderId, TokenTotals};

#[derive(Debug, Clone, Deserialize)]
pub struct ModelPrice {
    pub provider: String,
    #[serde(rename = "match")]
    pub pattern: String,
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PriceTable {
    pub as_of: String,
    pub models: Vec<ModelPrice>,
}

pub fn table() -> &'static PriceTable {
    static T: OnceLock<PriceTable> = OnceLock::new();
    T.get_or_init(|| {
        serde_json::from_str(include_str!("../data/pricing.json"))
            .expect("bundled pricing.json is valid")
    })
}

/// Find the price for a model id. Longest matching pattern wins, so `opus-5-5` beats `opus-5`.
pub fn lookup(provider: ProviderId, model: &str) -> Option<&'static ModelPrice> {
    let m = model.to_ascii_lowercase();
    table()
        .models
        .iter()
        .filter(|p| {
            // OpenCode can drive any vendor's models: match against every table.
            let scope = match provider {
                ProviderId::OpenCode => true,
                ProviderId::Qwen => p.provider == "qwen" || p.provider == "gemini",
                _ => p.provider == provider.as_str(),
            };
            scope && m.contains(&p.pattern)
        })
        .max_by_key(|p| p.pattern.len())
}

/// Cost in USD, or `None` when the model is unknown.
pub fn cost(provider: ProviderId, model: &str, t: &TokenTotals) -> Option<f64> {
    let p = lookup(provider, model)?;
    let per = |n: u64, price: f64| n as f64 * price / 1_000_000.0;
    Some(
        per(t.input, p.input)
            + per(t.output, p.output)
            + per(t.cache_write, p.cache_write)
            + per(t.cache_write_1h, p.cache_write_1h)
            + per(t.cache_read, p.cache_read),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_match_wins() {
        assert_eq!(
            lookup(ProviderId::Claude, "claude-opus-5-5").unwrap().input,
            4.0
        );
        assert_eq!(
            lookup(ProviderId::Claude, "claude-opus-5").unwrap().input,
            5.0
        );
        assert_eq!(
            lookup(ProviderId::Claude, "claude-opus-4-1-20250805")
                .unwrap()
                .input,
            15.0
        );
        assert_eq!(
            lookup(ProviderId::Claude, "claude-sonnet-4-5-20250929")
                .unwrap()
                .input,
            3.0
        );
        assert_eq!(
            lookup(ProviderId::Codex, "gpt-5-codex").unwrap().input,
            1.25
        );
        assert_eq!(lookup(ProviderId::Codex, "gpt-5-mini").unwrap().input, 0.25);
        assert!(lookup(ProviderId::Claude, "<synthetic>").is_none());
        assert!(
            lookup(ProviderId::Codex, "claude-opus-5-5").is_none(),
            "scoped by provider"
        );
    }

    #[test]
    fn cost_math() {
        let t = TokenTotals {
            input: 1_000_000,
            output: 1_000_000,
            cache_write: 1_000_000,
            cache_write_1h: 1_000_000,
            cache_read: 1_000_000,
            reasoning: 0,
        };
        let c = cost(ProviderId::Claude, "claude-opus-5-5", &t).unwrap();
        assert!((c - (4.0 + 20.0 + 5.0 + 8.0 + 0.2)).abs() < 1e-9);
    }
}
