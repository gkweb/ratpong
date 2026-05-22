//! Encode/decode `ratpong://join/<token>` URLs.
//!
//! `<token>` is either:
//!   * a raw base32-encoded `EndpointId` (52 chars) — works offline, ugly.
//!   * a short code resolved by `ratpong-shortlink` HTTPS service.

use anyhow::{anyhow, Result};

pub const SCHEME: &str = "ratpong";
pub const JOIN_PATH: &str = "join";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinLink {
    pub token: String,
}

impl JoinLink {
    #[allow(dead_code)]
    pub fn to_url(&self) -> String {
        format!("{SCHEME}://{JOIN_PATH}/{}", self.token)
    }

    pub fn parse(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        // accept raw tokens too
        if !trimmed.contains("://") {
            return Ok(Self {
                token: trimmed.to_string(),
            });
        }
        let prefix = format!("{SCHEME}://{JOIN_PATH}/");
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            let token = rest.split(['/', '?', '#']).next().unwrap_or(rest);
            if token.is_empty() {
                return Err(anyhow!("empty token in {trimmed:?}"));
            }
            return Ok(Self {
                token: token.to_string(),
            });
        }
        Err(anyhow!(
            "expected `{SCHEME}://{JOIN_PATH}/<token>`, got {trimmed:?}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let link = JoinLink {
            token: "aaaa".into(),
        };
        assert_eq!(link.to_url(), "ratpong://join/aaaa");
        let parsed = JoinLink::parse("ratpong://join/aaaa").unwrap();
        assert_eq!(parsed, link);
    }

    #[test]
    fn parse_raw_token() {
        let parsed = JoinLink::parse("abcd1234").unwrap();
        assert_eq!(parsed.token, "abcd1234");
    }

    #[test]
    fn parse_strips_trailing_garbage() {
        let parsed = JoinLink::parse("ratpong://join/tok?ref=x#frag").unwrap();
        assert_eq!(parsed.token, "tok");
    }
}
