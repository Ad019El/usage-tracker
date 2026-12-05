//! Minimal HTTP abstraction so providers can be tested without a network.
//!
//! The only hosts Tracker ever talks to are the AI vendor's own usage endpoints, and only when
//! the user enabled live refresh for that provider.
//!
//! See `docs/PROVIDERS.md` for the exact URLs.

use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("HTTP {status}")]
    Status { status: u16 },
    /// A non-2xx response whose JSON body carried `{"error": "..."}`.
    #[error("{message}")]
    Api { status: u16, message: String },
    #[error("network error: {0}")]
    Transport(String),
    #[error("invalid response: {0}")]
    Decode(String),
    #[error("live refresh is not compiled into this build")]
    Disabled,
}

pub trait HttpClient: Send + Sync {
    fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> Result<Value, HttpError>;
    fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &Value,
    ) -> Result<Value, HttpError>;
}

/// Client that refuses every request. Used when live refresh is off.
pub struct NoNetwork;

impl HttpClient for NoNetwork {
    fn get_json(&self, _url: &str, _h: &[(&str, &str)]) -> Result<Value, HttpError> {
        Err(HttpError::Disabled)
    }
    fn post_json(&self, _url: &str, _h: &[(&str, &str)], _b: &Value) -> Result<Value, HttpError> {
        Err(HttpError::Disabled)
    }
}

#[cfg(feature = "live")]
pub use live::UreqClient;

#[cfg(feature = "live")]
mod live {
    use super::*;
    use std::time::Duration;

    pub struct UreqClient {
        agent: ureq::Agent,
    }

    impl Default for UreqClient {
        fn default() -> Self {
            let config = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(15)))
                .http_status_as_error(false)
                .user_agent(crate::brand::user_agent())
                .build();
            Self {
                agent: config.into(),
            }
        }
    }

    fn finish(
        resp: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Value, HttpError> {
        let mut resp = resp.map_err(|e| HttpError::Transport(e.to_string()))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let message = resp
                .body_mut()
                .read_json::<Value>()
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string));
            return Err(match message {
                Some(message) => HttpError::Api { status, message },
                None => HttpError::Status { status },
            });
        }
        resp.body_mut()
            .read_json::<Value>()
            .map_err(|e| HttpError::Decode(e.to_string()))
    }

    impl HttpClient for UreqClient {
        fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> Result<Value, HttpError> {
            let mut req = self.agent.get(url).header("Accept", "application/json");
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            finish(req.call())
        }

        fn post_json(
            &self,
            url: &str,
            headers: &[(&str, &str)],
            body: &Value,
        ) -> Result<Value, HttpError> {
            let mut req = self.agent.post(url).header("Accept", "application/json");
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            finish(req.send_json(body))
        }
    }
}

#[cfg(test)]
pub mod mock {
    //! Canned-response client for tests.
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    pub type Call = (String, Vec<(String, String)>);

    #[derive(Default)]
    pub struct MockHttp {
        pub responses: HashMap<String, Value>,
        pub calls: Mutex<Vec<Call>>,
    }

    impl MockHttp {
        pub fn with(url: &str, v: Value) -> Self {
            let mut m = Self::default();
            m.responses.insert(url.to_string(), v);
            m
        }
    }

    impl HttpClient for MockHttp {
        fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> Result<Value, HttpError> {
            self.calls.lock().unwrap().push((
                url.to_string(),
                headers
                    .iter()
                    .map(|(a, b)| (a.to_string(), b.to_string()))
                    .collect(),
            ));
            self.responses
                .get(url)
                .cloned()
                .ok_or(HttpError::Status { status: 404 })
        }
        fn post_json(
            &self,
            url: &str,
            headers: &[(&str, &str)],
            _b: &Value,
        ) -> Result<Value, HttpError> {
            self.get_json(url, headers)
        }
    }
}
