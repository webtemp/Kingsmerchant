//! Error type for the trade-api crate.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HTTP transport error: {0}")]
    Transport(String),

    #[error("HTTP transport error: {0}")]
    Connect(String),

    #[error("trade API returned HTTP {status}: {}", said(.body))]
    Api { status: u16, body: String },

    #[error(
        "Cloudflare bot-check (HTTP {status}) — backing off ~30s. If it keeps \
         happening, enable the Cloudflare bypass in Settings."
    )]
    Cloudflare { status: u16 },

    #[error("rate limited by the trade API — try again in {}s", .wait.as_secs().max(1))]
    RateLimited { wait: std::time::Duration },

    #[error("failed to decode {what}: {source}")]
    Decode {
        what: &'static str,
        source: serde_json::Error,
    },
}

fn said(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| Some(v.pointer("/error/message")?.as_str()?.to_string()))
        .unwrap_or_else(|| body.to_string())
}

impl Error {
    pub(crate) fn decode(what: &'static str, source: serde_json::Error) -> Self {
        Error::Decode { what, source }
    }
}

impl Error {
    pub fn is_lockout(&self) -> bool {
        matches!(
            self,
            Error::Cloudflare { .. } | Error::RateLimited { .. } | Error::Api { status: 429, .. }
        )
    }

    pub(crate) fn is_too_complex(&self) -> bool {
        matches!(self, Error::Api { status: 400, body } if body.contains("too complex"))
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn an_api_error_shows_the_sites_own_message() {
        let shown = |body: &str| {
            let body = body.to_string();
            Error::Api { status: 400, body }.to_string()
        };
        assert_eq!(
            shown(r#"{"error":{"code":2,"message":"Invalid query"}}"#),
            "trade API returned HTTP 400: Invalid query"
        );
        assert_eq!(shown("{odd"), "trade API returned HTTP 400: {odd");
        assert_eq!(shown(""), "trade API returned HTTP 400: ");
    }
}
