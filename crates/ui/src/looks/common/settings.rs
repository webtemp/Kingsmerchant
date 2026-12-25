use crate::model::Msg;
use crate::QuickModeApp;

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

    pub(crate) fn set_session_id(&mut self, sid: &str, ctx: &egui::Context) {
        let trimmed = sid.trim();
        self.config.poesessid = (!trimmed.is_empty()).then(|| trimmed.to_string());
        // Push live; `set_poesessid` drops a malformed value safely.
        self.client.set_poesessid(self.config.poesessid.clone());
        // Instant format feedback; well-formed also schedules a live check.
        self.session_edited(ctx);
    }

    pub(crate) fn apply_session_paste(&mut self, gen: u64, text: &str, ctx: &egui::Context) {
        // The field was edited meanwhile; the newer value wins.
        if gen != self.session_gen {
            return;
        }
        self.set_session_id(text, ctx);
        self.save_settings(None);
    }

    // Off the UI thread: wl-paste / xclip can take up to ~1s.
    pub(crate) fn paste_session_id(&mut self, ctx: &egui::Context) {
        let (tx, ctx, gen) = (self.tx.clone(), ctx.clone(), self.session_gen);
        self.rt.spawn_blocking(move || {
            if let Ok(Some(text)) = platform::read_paste_text() {
                if tx.send((gen, Msg::SessionPaste(text))).is_ok() {
                    ctx.request_repaint();
                }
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
