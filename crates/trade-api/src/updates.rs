use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::client::{get_body, write_atomic};
use crate::error::Error;
use crate::http::HttpTransport;

pub const LATEST_RELEASE: &str =
    "https://api.github.com/repos/webtemp/Kingsmerchant/releases/latest";
pub const CHECK_EVERY: Duration = Duration::from_hours(24);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// The version of the newest release, asked for at most once a day.
pub async fn latest_version<T: HttpTransport>(
    transport: &T,
    url: &str,
    cache_dir: &Path,
) -> Result<String, Error> {
    let file = cache_dir.join("latest-release.json");
    let age = std::fs::metadata(&file).and_then(|m| m.modified());
    if age.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < CHECK_EVERY)) {
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        if let Ok(version) = serde_json::from_str(&saved) {
            return Ok(version);
        }
    }
    let json = get_body(transport, url).await?;
    let release: Release =
        serde_json::from_str(&json).map_err(|e| Error::decode("latest release", e))?;
    let version = release.tag_name.trim_start_matches('v').to_string();
    let json = serde_json::to_string(&version).unwrap_or_default();
    if let Err(e) = write_atomic(&file, &json) {
        tracing::warn!(error = %e, "could not remember the latest version");
    }
    Ok(version)
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    parts(latest)
        .zip(parts(current))
        .is_some_and(|(latest, current)| latest > current)
}

fn parts(version: &str) -> Option<[u64; 3]> {
    let numbers: Result<Vec<u64>, _> = version.split('.').map(str::parse).collect();
    numbers.ok()?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use async_trait::async_trait;

    use super::*;
    use crate::http::{HttpRequest, HttpResponse};

    #[derive(Default)]
    struct Site(AtomicU32);

    #[async_trait]
    impl HttpTransport for Site {
        async fn execute(&self, _: HttpRequest) -> Result<HttpResponse, Error> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: r#"{"tag_name":"v0.18.0","name":"v0.18.0"}"#.to_string(),
            })
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.18.0", "0.17.0"));
        assert!(is_newer("0.17.10", "0.17.9"));
        assert!(is_newer("1.0.0", "0.99.9"));
        assert!(!is_newer("0.17.0", "0.17.0"));
        assert!(!is_newer("0.16.3", "0.17.0"));
        for odd in ["", "nightly", "0.18", "0.18.0-rc1", "https://x"] {
            assert!(!is_newer(odd, "0.17.0"), "{odd}");
        }
    }

    #[tokio::test]
    async fn the_site_is_asked_once_a_day() {
        let dir = std::env::temp_dir().join(format!("kingsmerchant-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let site = Site::default();
        for _ in 0..3 {
            let version = latest_version(&site, "http://x", &dir).await.unwrap();
            assert_eq!(version, "0.18.0");
        }
        assert_eq!(site.0.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
