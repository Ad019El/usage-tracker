//! Core library for Tracker: reads AI coding tool logins and logs that already exist on the
//! machine, turns them into usage-limit readouts, projections and alerts.
//!
//! This crate has no UI. The CLI (`crates/cli`) and the desktop app (`apps/desktop`) are thin
//! layers over [`engine::Engine`].
//!
//! Privacy contract (see `docs/PROVIDERS.md`):
//! * Log files are scanned line by line and only the numeric usage fields are deserialised.
//!   Message content, prompts, code and file paths inside logs are never stored or emitted.
//! * Network access happens only when the user enables live refresh for a provider (calls go to
//!   that vendor's own endpoint with the token the vendor's tool already stored).

pub mod aggregate;
pub mod alerts;
pub mod brand;
pub mod brand_art;
pub mod config;
pub mod engine;
pub mod env;
pub mod guard;
pub mod history;
pub mod http;
pub mod icon;
pub mod jsonl;
pub mod jwt;
pub mod model;
pub mod paths;
pub mod pricing;
pub mod projection;
pub mod provider;
pub mod status;
pub mod timefmt;
pub mod tray;

pub use engine::Engine;
