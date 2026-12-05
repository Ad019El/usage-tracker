//! Read (never verify) the claims of a JWT that a vendor tool stored locally, e.g. to learn the
//! email and plan of a Codex login. Tokens are never logged or written anywhere.

use base64::Engine as _;

pub fn claims(token: &str) -> Option<serde_json::Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_payload() {
        // header.payload.signature with payload {"email":"a@b.c","n":1}
        let p =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"email":"a@b.c","n":1}"#);
        let tok = format!("eyJhbGciOiJub25lIn0.{p}.sig");
        let c = claims(&tok).unwrap();
        assert_eq!(c["email"], "a@b.c");
        assert!(claims("garbage").is_none());
    }
}
