//! Item art by name, from the community RePoE export. Needs no trade search.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::client::{get_body, write_atomic};
use crate::error::Error;
use crate::http::HttpTransport;

pub const DEFAULT_BASE_URL: &str = "https://repoe-fork.github.io/poe2";
const MAX_AGE: Duration = Duration::from_hours(24);

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    visual_identity: Option<Art>,
}

#[derive(Deserialize)]
struct Art {
    #[serde(default)]
    dds_file: Option<String>,
}

/// Unique, base, gem and currency names mapped to the URL of their picture.
#[derive(Debug, Clone, Default)]
pub struct ItemIcons {
    base_url: String,
    paths: BTreeMap<String, String>,
}

impl ItemIcons {
    fn from_disk(base_url: &str, json: &str) -> Option<Self> {
        let paths: BTreeMap<_, _> = serde_json::from_str(json).ok()?;
        (!paths.is_empty()).then(|| Self::new(base_url, paths))
    }

    pub fn new(base_url: &str, paths: BTreeMap<String, String>) -> Self {
        ItemIcons {
            base_url: base_url.to_string(),
            paths,
        }
    }

    pub fn url(&self, name: &str) -> Option<String> {
        let path = self.paths.get(name)?;
        Some(format!(
            "{}/{}.png",
            self.base_url,
            path.replace(' ', "%20")
        ))
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

fn read_entries(what: &'static str, json: &str) -> Result<Vec<(String, String)>, Error> {
    let entries: HashMap<String, Entry> =
        serde_json::from_str(json).map_err(|e| Error::decode(what, e))?;
    let mut entries: Vec<_> = entries.into_iter().collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries
        .into_iter()
        .filter_map(|(_, e)| {
            let name = e.name.filter(|n| !n.is_empty())?;
            let art = e.visual_identity?.dds_file?;
            Some((name, art.strip_suffix(".dds")?.to_string()))
        })
        .collect())
}

/// Load the names from `cache_dir`, refreshing them from `base_url` once a day.
pub async fn fetch_icons_cached<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    cache_dir: &Path,
) -> Result<ItemIcons, Error> {
    let file = cache_dir.join("icons.json");
    let saved = std::fs::read_to_string(&file)
        .ok()
        .and_then(|json| ItemIcons::from_disk(base_url, &json));
    let age = std::fs::metadata(&file).and_then(|m| m.modified());
    let recent = age.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < MAX_AGE));
    match (saved, recent) {
        (Some(icons), true) => Ok(icons),
        (saved, _) => match download(transport, base_url).await {
            Ok(paths) => {
                let json = serde_json::to_string(&paths).unwrap_or_default();
                if let Err(e) = write_atomic(&file, &json) {
                    tracing::warn!(error = %e, "could not cache the item icons");
                }
                Ok(ItemIcons::new(base_url, paths))
            }
            Err(e) => saved.ok_or(e),
        },
    }
}

async fn download<T: HttpTransport>(
    transport: &T,
    base_url: &str,
) -> Result<BTreeMap<String, String>, Error> {
    let mut paths = BTreeMap::new();
    for what in ["uniques", "base_items"] {
        let json = get_body(transport, &format!("{base_url}/{what}.min.json")).await?;
        for (name, art) in read_entries(what, &json)? {
            paths.entry(name).or_insert(art);
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;

    use super::*;
    use crate::http::{HttpRequest, HttpResponse};

    struct Site(bool);

    #[async_trait]
    impl HttpTransport for Site {
        async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
            let body = if request.url.ends_with("/uniques.min.json") {
                r#"{"1":{"name":"Astramentis","visual_identity":{"dds_file":"Art/A.dds"}}}"#
            } else {
                r#"{"b":{"name":"Greatsword","visual_identity":{"dds_file":"Art/2H Sword.dds"}},
                    "c":{"name":"No Art"},"a":{"name":""}}"#
            };
            Ok(HttpResponse {
                status: if self.0 { 200 } else { 500 },
                headers: Vec::new(),
                body: body.to_string(),
            })
        }
    }

    #[tokio::test]
    async fn icons_are_read_once_and_kept_when_the_site_is_down() {
        let dir = std::env::temp_dir().join(format!("kingsmerchant-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(fetch_icons_cached(&Site(false), "http://x", &dir)
            .await
            .is_err());
        for up in [true, false] {
            let icons = fetch_icons_cached(&Site(up), "http://x", &dir)
                .await
                .unwrap();
            assert_eq!(
                icons.url("Greatsword").as_deref(),
                Some("http://x/Art/2H%20Sword.png")
            );
            assert_eq!(
                icons.url("Astramentis").as_deref(),
                Some("http://x/Art/A.png")
            );
            assert_eq!(icons.url("No Art"), None);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
