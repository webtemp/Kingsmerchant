use trade_api::build_detailed_query;

use crate::QuickModeApp;

impl QuickModeApp {
    /// Deep link to Craft of Exile, pre-loaded with the item via the `eimport` param.
    pub(crate) fn craft_of_exile_url(&self) -> String {
        format!(
            "https://www.craftofexile.com/?game=poe2&eimport={}",
            percent_encode(&self.item_text)
        )
    }

    /// Deep link to the trade site, encoding the whole query in `?q=` so disabled
    /// filters show greyed rather than missing.
    pub(crate) fn trade_url(&self) -> String {
        let base = format!(
            "https://www.pathofexile.com/trade2/search/poe2/{}",
            percent_encode(&self.config.league)
        );
        let Some(item) = &self.item else {
            return base;
        };
        let request = build_detailed_query(item, self.client.items(), &self.detailed_filters());
        match serde_json::to_string(&request) {
            Ok(json) => format!("{base}?q={}", percent_encode(&json)),
            Err(e) => {
                tracing::warn!(error = %e, "could not encode trade query");
                base
            }
        }
    }
}

/// Link to the official currency exchange page for a league.
pub(crate) fn exchange_page_url(league: &str) -> String {
    format!(
        "https://www.pathofexile.com/trade2/exchange/poe2/{}",
        percent_encode(league)
    )
}

pub(crate) fn exchange_url(league: &str, id: &str) -> String {
    format!(
        "https://www.pathofexile.com/trade2/exchange/poe2/{}/{}",
        percent_encode(league),
        id
    )
}

/// Percent-encode a string for use in a URL (RFC 3986 unreserved pass through).
pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char);
            }
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0xf) as usize] as char);
            }
        }
    }
    out
}
