use crate::model::Msg;
use crate::QuickModeApp;

pub(crate) const SESSION_USE: &str =
    "Optional. Prices work without it, only the hideout teleport needs it.";
pub(crate) const SESSION_STEPS: &str = "\
1. Log in on www.pathofexile.com, not pathofexile2.com.
2. Press F12, then open Storage (Firefox) or Application (Chrome, Edge).
3. Under Cookies, click www.pathofexile.com.
4. Copy the value of POESESSID and paste it here.";
pub(crate) const SESSION_CARE: &str =
    "Treat it like a password. It is only sent to pathofexile.com.";

pub(crate) const SESSION_REFUSED: &str = "Refused: expired, or copied from pathofexile2.com.";

pub(crate) const EXPERIMENTAL: &str = "Experimental";
pub(crate) const READ_REWARDS: &str = "Price rewards you can't copy";

const NOTHING_TO_PASTE: &str =
    "Nothing to paste. Copy the value first. If you did, install wl-clipboard.";

pub(crate) fn session_help() -> String {
    format!("{SESSION_USE}\n\n{SESSION_STEPS}\n\n{SESSION_CARE}")
}

impl QuickModeApp {
    // `note` is shown when the save worked; a plain save says nothing.
    pub(crate) fn save_settings(&mut self, note: Option<&str>) {
        match self.config_file.save_implicit(&self.config) {
            Err(e) => {
                tracing::warn!(error = %e, "could not save config");
                self.settings_note = Some(format!("Could not save: {e}"));
            }
            Ok(false) => {}
            Ok(true) => self.settings_note = note.map(str::to_string),
        }
    }

    pub(crate) fn read_rewards(&mut self, switch: impl FnOnce(&mut bool)) -> bool {
        let was = self.config.read_rewards_on_screen;
        switch(&mut self.config.read_rewards_on_screen);
        let changed = self.config.read_rewards_on_screen != was;
        if changed {
            self.hotkeys.apply_config(&self.config);
        }
        changed
    }

    pub(crate) fn read_rewards_note(&self) -> String {
        if self.config.read_rewards_on_screen && !platform::can_read_screen() {
            return "Tesseract is missing. Install tesseract and its English data.".to_string();
        }
        let key = &self.config.hotkey_quick;
        format!("Hover a Runeshape Combinations row and press {key}. Needs tesseract.")
    }

    pub(crate) fn set_session_id(&mut self, sid: &str, ctx: &egui::Context) {
        let trimmed = sid.trim();
        self.config.poesessid = (!trimmed.is_empty()).then(|| trimmed.to_string());
        // Push live; `set_poesessid` drops a malformed value safely.
        self.client.set_poesessid(self.config.poesessid.clone());
        // Instant format feedback; well-formed also schedules a live check.
        self.session_edited(ctx);
        self.note_refused_session(false);
    }

    pub(crate) fn note_refused_session(&mut self, refused: bool) {
        if refused {
            self.settings_note = Some(SESSION_REFUSED.to_string());
        } else if self.settings_note.as_deref() == Some(SESSION_REFUSED) {
            self.settings_note = None;
        }
    }

    pub(crate) fn apply_session_paste(
        &mut self,
        gen: u64,
        text: Option<&str>,
        ctx: &egui::Context,
    ) {
        // The field was edited meanwhile; the newer value wins.
        if gen != self.session_gen {
            return;
        }
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            self.settings_note = Some(NOTHING_TO_PASTE.to_string());
            return;
        };
        self.settings_note = None;
        self.set_session_id(text, ctx);
        self.save_settings(None);
    }

    // Off the UI thread: wl-paste / xclip can take up to ~1s.
    pub(crate) fn paste_session_id(&mut self, ctx: &egui::Context) {
        let (tx, ctx, gen) = (self.tx.clone(), ctx.clone(), self.session_gen);
        self.rt.spawn_blocking(move || {
            let text = platform::read_paste_text().unwrap_or_else(|e| {
                tracing::warn!(error = %e, "could not read the clipboard");
                None
            });
            if tx.send((gen, Msg::SessionPaste(text))).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

/// Copy the POESESSID to the OS clipboard, logging any failure.
pub(crate) fn copy_session_id(sid: &str) {
    if let Err(e) = platform::write_clipboard_text(sid) {
        tracing::warn!(error = %e, "could not copy POESESSID to clipboard");
    }
}
