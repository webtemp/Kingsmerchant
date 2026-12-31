use std::time::Instant;

use egui::{CursorIcon, Id, Rect, Response, Sense, Ui};
use trade_api::updates::{is_newer, latest_version, CHECK_EVERY, LATEST_RELEASE};
use trade_api::ReqwestTransport;

use crate::config::Config;
use crate::model::Msg;
use crate::{QuickModeApp, USER_AGENT};

const DOWNLOAD_PAGE: &str = "https://github.com/webtemp/Kingsmerchant/releases/latest";

#[derive(Default)]
pub(crate) struct Updates {
    pub(crate) watching: bool,
    asked: Option<Instant>,
    latest: Option<String>,
}

impl QuickModeApp {
    pub(crate) fn check_for_update(&mut self) {
        let recent = |at: Instant| at.elapsed() < CHECK_EVERY;
        let updates = &mut self.updates;
        if !updates.watching || !self.config.update_check || updates.asked.is_some_and(recent) {
            return;
        }
        updates.asked = Some(Instant::now());
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let latest = match ReqwestTransport::new(USER_AGENT) {
                Ok(site) => {
                    latest_version(&site, LATEST_RELEASE, &Config::definitions_cache_dir()).await
                }
                Err(e) => Err(e),
            };
            match latest {
                Ok(version) => drop(tx.send((0, Msg::LatestVersion(version)))),
                Err(e) => tracing::info!(error = %e, "could not look for a new version"),
            }
        });
    }

    pub fn offer_update(&mut self, version: String) {
        self.updates.latest = is_newer(&version, env!("APP_VERSION")).then_some(version);
    }

    fn new_version(&self) -> Option<&str> {
        let latest = self.updates.latest.as_deref();
        latest.filter(|_| self.config.update_check)
    }

    pub(crate) fn update_note(&self) -> Option<String> {
        let version = self.new_version()?;
        Some(format!("Version {version} is available. Click to get it."))
    }

    pub(crate) fn update_hint(&self) -> Option<String> {
        let version = self.new_version()?;
        Some(format!("{version} is out, see Settings"))
    }
}

pub(crate) fn update_link(ui: &Ui, rect: Rect) -> Response {
    let link = ui
        .interact(rect, Id::unique("get-update"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if link.clicked() {
        if let Err(e) = platform::open_url(DOWNLOAD_PAGE) {
            tracing::warn!(error = %e, "could not open the download page");
        }
    }
    link
}
