//! OS-thread watchers feeding the UI: the global-hotkey watcher and the config hot-reload watcher.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use platform::{HotkeyBindings, HotkeyControl, RowShot};

use crate::config::{self, Config};
use crate::model::{item_hash, normalize_item_text};
use crate::{Hotkey, CLIPBOARD_TIMEOUT, POLL_INTERVAL};

/// Debounce window for chat macros (swallows duplicate events from multiple event-kbd nodes).
const MACRO_DEBOUNCE: Duration = Duration::from_millis(300);

/// How long a chat command waits for a slow or skipped item copy.
const CHAT_PATIENCE: Duration = Duration::from_millis(250);

const CONFIG_DEBOUNCE: Duration = Duration::from_millis(200);

/// A live handle to the running hotkey watcher: rebindable bindings + the POE2-focus gate.
#[derive(Clone)]
pub struct HotkeyHandle {
    control: HotkeyControl,
    require_focus: Arc<AtomicBool>,
    read_screen: Arc<AtomicBool>,
}

impl HotkeyHandle {
    /// A handle with no watcher behind it, for previews.
    pub fn detached(config: &Config) -> Self {
        HotkeyHandle {
            control: HotkeyControl::new(Self::bindings_from(config), config.key_source),
            require_focus: Arc::new(AtomicBool::new(config.require_poe2_focus)),
            read_screen: Arc::new(AtomicBool::new(config.read_rewards_on_screen)),
        }
    }

    fn bindings_from(config: &Config) -> HotkeyBindings {
        HotkeyBindings::from_strings(
            &config.hotkey_quick,
            &config.hotkey_macro,
            &config.hotkey_macro2,
            &config.hotkey_close,
            &config.hotkey_settings,
        )
    }

    pub fn control(&self) -> &HotkeyControl {
        &self.control
    }

    /// Apply the hotkey-relevant fields of `config` to the running watcher (live).
    pub fn apply_config(&self, config: &Config) {
        self.control.set(Self::bindings_from(config));
        self.control.set_source(config.key_source);
        self.require_focus
            .store(config.require_poe2_focus, Ordering::Relaxed);
        self.read_screen
            .store(config.read_rewards_on_screen, Ordering::Relaxed);
    }
}

/// Watch the global price-check hotkeys on a background thread. Best-effort; logs and carries on.
///
/// Returns a [`HotkeyHandle`] so the app can rebind hotkeys / toggle the focus gate live.
pub fn spawn_hotkey_watcher(ctx: egui::Context, tx: Sender<Hotkey>) -> HotkeyHandle {
    use platform::HotkeyEvent;
    // Read-only load so this thread doesn't race the startup write or re-trigger the watcher.
    let config = Config::load_no_write();
    let control = HotkeyControl::new(HotkeyHandle::bindings_from(&config), config.key_source);
    let require_focus = Arc::new(AtomicBool::new(config.require_poe2_focus));
    let read_screen = Arc::new(AtomicBool::new(config.read_rewards_on_screen));
    let handle = HotkeyHandle {
        control: control.clone(),
        require_focus: require_focus.clone(),
        read_screen: read_screen.clone(),
    };

    std::thread::spawn(move || {
        let hotkeys = match platform::watch_hotkeys(&control) {
            Ok(rx) => rx,
            Err(e) => {
                tracing::warn!(error = %e, "hotkey watcher disabled; use the buttons");
                return;
            }
        };
        tracing::info!(
            quick = %config.hotkey_quick,
            macro_ = %config.hotkey_macro,
            require_poe2_focus = config.require_poe2_focus,
            synthetic_copy = control.snapshot().quick_needs_synthetic_copy(),
            "listening for hotkeys"
        );
        // Get typing ready now: a new virtual keyboard takes ~250ms, and KDE may ask to allow it.
        if control.snapshot().quick_needs_synthetic_copy()
            || config.f5_command.is_some()
            || config.macro2_command.is_some()
        {
            std::thread::spawn(platform::warm_up_injection);
        }
        // Starts the XFixes owner watch now so the first press has a baseline.
        let _ = platform::clipboard_generation();
        // The last item we showed, so we only accept a clipboard that actually changed.
        let last_seen = Arc::new(Mutex::new(platform::read_clipboard_text().unwrap_or(None)));
        // Debounce duplicate device-node echoes (slot 0 = F5, 1 = F2).
        let mut last_macro: [Option<Instant>; 2] = [None, None];
        for event in hotkeys {
            match event {
                HotkeyEvent::Close => {
                    let _ = tx.send(Hotkey::Close);
                    ctx.request_repaint();
                }
                // Deliberately NOT focus-gated (you may have tabbed away).
                HotkeyEvent::OpenSettings => {
                    let _ = tx.send(Hotkey::OpenSettings);
                    ctx.request_repaint();
                }
                // Must be forwarded instantly (overlay drag/show).
                HotkeyEvent::Modifiers { ctrl, alt } => {
                    let _ = tx.send(Hotkey::Mods { ctrl, alt });
                    ctx.request_repaint();
                }
                // Chat macros — only into POE2. Off-thread so the focus check doesn't stall the loop.
                HotkeyEvent::Macro | HotkeyEvent::Macro2 => {
                    let slot = usize::from(event == HotkeyEvent::Macro2);
                    let now = Instant::now();
                    if last_macro[slot].is_some_and(|t| now.duration_since(t) < MACRO_DEBOUNCE) {
                        continue;
                    }
                    last_macro[slot] = Some(now);

                    let (tx, ctx, require_focus) = (tx.clone(), ctx.clone(), require_focus.clone());
                    let msg = if event == HotkeyEvent::Macro2 {
                        Hotkey::Macro2
                    } else {
                        Hotkey::Macro
                    };
                    std::thread::spawn(move || {
                        if require_focus.load(Ordering::Relaxed) && !platform::is_poe2_active() {
                            tracing::info!("macro ignored — POE2 not focused");
                            return;
                        }
                        let _ = tx.send(msg);
                        ctx.request_repaint();
                    });
                }
                // Price-check combo: focus check + clipboard poll run off-thread.
                HotkeyEvent::QuickCopy => {
                    let copy = platform::begin_item_copy();
                    // Taken on the press, before POE2 can copy, so a later owner change is this copy.
                    let baseline = platform::clipboard_generation();
                    let (tx, ctx, last, require_focus, read_screen, control) = (
                        tx.clone(),
                        ctx.clone(),
                        last_seen.clone(),
                        require_focus.clone(),
                        read_screen.clone(),
                        control.clone(),
                    );
                    std::thread::spawn(move || {
                        if require_focus.load(Ordering::Relaxed) && !platform::is_poe2_active() {
                            tracing::info!("price-check hotkey ignored — POE2 not focused");
                            return;
                        }
                        let shot = read_screen
                            .load(Ordering::Relaxed)
                            .then(|| std::thread::spawn(platform::shoot_row_under_cursor));
                        copy.wait_for_chat();
                        // Synthesize the copy BEFORE showing the popup: the popup grabs
                        // keyboard focus, so a synth Ctrl+C sent afterwards lands on the
                        // overlay instead of POE2. Only runs for hotkeys rebound off Ctrl+C;
                        // a Ctrl+C hotkey already copied via the user's own keypress.
                        let synthetic = control.snapshot().quick_needs_synthetic_copy();
                        if synthetic {
                            if let Err(e) = platform::copy_item_under_cursor() {
                                tracing::warn!(error = %format!("{e:#}"), "synthetic copy failed");
                            }
                            let _ = tx.send(Hotkey::CopyStarted);
                            ctx.request_repaint();
                        }
                        // With a native Ctrl+C, popping now steals focus before POE2 copies.

                        let prev = last.lock().expect("last_seen lock").clone();
                        let start = Instant::now();
                        let item = wait_for_item(prev.as_deref(), baseline, &copy);
                        copy.finish();
                        let outcome = if let Some(text) = item {
                            tracing::info!(
                                elapsed_ms = start.elapsed().as_millis(),
                                hash = item_hash(&text),
                                "clipboard: item → showing (UI de-dups the query)"
                            );
                            *last.lock().expect("last_seen lock") = Some(text.clone());
                            Hotkey::Item { text }
                        } else {
                            tracing::info!("clipboard: no new item → ignored (POE2 didn't copy)");
                            shot.map_or(Hotkey::Missed, read_row)
                        };
                        let _ = tx.send(outcome);
                        ctx.request_repaint();
                    });
                }
            }
        }
        tracing::error!("hotkey event stream closed; global hotkeys are disabled until restart");
    });

    handle
}

/// Watch `config.json` for external edits and push the reloaded config to the UI thread.
///
/// Watches the containing directory (editors save by rename, dropping an inode watch).
/// Reads are write-free so our own reload can't re-trigger the watcher.
pub fn spawn_config_watcher(ctx: egui::Context, tx: Sender<Hotkey>) {
    use notify::{RecursiveMode, Watcher};
    let path = Config::path();
    let Some(dir) = path.parent().map(std::path::Path::to_path_buf) else {
        tracing::warn!("config has no parent dir; hot-reload disabled");
        return;
    };
    let file_name = path.file_name().map(std::ffi::OsStr::to_os_string);

    std::thread::spawn(move || {
        let (events_tx, events) = channel();
        let handler = move |res: notify::Result<notify::Event>| {
            let Ok(event) = res else { return };
            // Only our file, and only content-changing events.
            let touches_config = event
                .paths
                .iter()
                .any(|p| p.file_name().map(std::ffi::OsStr::to_os_string) == file_name);
            if touches_config
                && matches!(
                    event.kind,
                    notify::EventKind::Modify(_) | notify::EventKind::Create(_)
                )
            {
                let _ = events_tx.send(());
            }
        };
        let mut watcher = match notify::recommended_watcher(handler) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(error = %e, "config watcher disabled");
                return;
            }
        };
        if let Err(e) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
            tracing::warn!(error = %e, dir = %dir.display(), "config watch failed");
            return;
        }
        tracing::info!(dir = %dir.display(), "watching config.json for changes");
        debounce_trailing(&events, CONFIG_DEBOUNCE, || {
            if let Some(reload) = read_config_change(&path) {
                if tx.send(Hotkey::ConfigReloaded(Box::new(reload))).is_ok() {
                    ctx.request_repaint();
                }
            }
        });
    });
}

fn debounce_trailing(events: &Receiver<()>, quiet: Duration, mut fire: impl FnMut()) {
    while events.recv().is_ok() {
        while events.recv_timeout(quiet).is_ok() {}
        fire();
    }
}

// `None` when there is nothing to apply: the file vanished, or it holds our own last save.
fn read_config_change(path: &Path) -> Option<(Result<Config, String>, u64)> {
    let seq = config::own_write_seq(path);
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!("config.json vanished; keeping current settings");
            return None;
        }
        Err(e) => {
            let error = format!("reading {}: {e}", path.display());
            tracing::error!(%error, "config.json is unreadable; keeping current settings");
            config::forget_own_write(path, seq);
            return Some((Err(error), seq));
        }
    };
    if config::is_own_write(path, &bytes) {
        tracing::debug!("config.json change is our own save; not reloading");
        return None;
    }
    config::forget_own_write(path, seq);
    match Config::parse(path, &bytes) {
        Ok(config) => {
            tracing::info!("config.json changed → reloading");
            Some((Ok(config), seq))
        }
        Err(e) => {
            let error = format!("{e:#}");
            tracing::error!(%error, "config.json is invalid; keeping current settings");
            Some((Err(error), seq))
        }
    }
}

fn read_row(shot: std::thread::JoinHandle<anyhow::Result<Option<RowShot>>>) -> Hotkey {
    let shot = shot.join().unwrap_or(Ok(None));
    match shot.and_then(|shot| shot.map(|s| s.read()).transpose()) {
        Ok(Some(lines)) => Hotkey::Read { lines },
        Ok(None) => Hotkey::Missed,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "could not read the row under the cursor");
            Hotkey::Missed
        }
    }
}

/// Poll the clipboard until it holds a parseable POE2 item that is a fresh copy:
/// different text, or the same text re-copied (clipboard owner changed since `baseline`).
/// On timeout return `None` (→ retry hint) so a failed copy never silently shows the old item.
fn wait_for_item(
    last_seen: Option<&str>,
    baseline: Option<u64>,
    copy: &platform::ItemCopy,
) -> Option<String> {
    let start = Instant::now();
    let last = last_seen.map(normalize_item_text);
    loop {
        // Generation before text: a recopy only counts once the read follows it.
        let recopied = matches!(
            (baseline, platform::clipboard_generation()),
            (Some(base), Some(gen)) if gen > base
        );
        if let Ok(Some(text)) = platform::read_clipboard_text() {
            if parser::parse_item(&text).is_ok()
                && (recopied || last.as_deref() != Some(normalize_item_text(&text).as_str()))
            {
                return Some(text);
            }
        }
        let patience = if copy.chat_waiting() {
            CHAT_PATIENCE
        } else {
            CLIPBOARD_TIMEOUT
        };
        if start.elapsed() >= patience {
            return None;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn debounce_fires_once_after_the_last_event() {
        let (tx, rx) = channel();
        for _ in 0..5 {
            tx.send(()).expect("send");
        }
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            tx.send(()).expect("send");
        });
        let quiet = Duration::from_millis(100);
        let start = Instant::now();
        let mut fired = Vec::new();
        debounce_trailing(&rx, quiet, || fired.push(start.elapsed()));
        sender.join().expect("sender");
        assert_eq!(fired.len(), 2, "one reload per burst: {fired:?}");
        assert!(fired[0] >= quiet, "fires after the quiet period: {fired:?}");
    }

    #[test]
    fn own_saves_are_skipped_and_external_edits_reloaded() {
        let dir = std::env::temp_dir().join(format!("kingsmerchant-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("config.json");
        assert!(read_config_change(&path).is_none(), "missing file");

        let mut file = config::ConfigFile::new(path.clone());
        assert!(file.save_implicit(&Config::default()).expect("saved"));
        assert!(read_config_change(&path).is_none(), "our own save");

        std::fs::write(&path, r#"{"hotkey_quick":"F9"}"#).expect("external edit");
        let (reloaded, seq) = read_config_change(&path).expect("external edit reloads");
        assert_eq!(reloaded.expect("valid").hotkey_quick, "F9");
        assert!(!file.wrote_since(seq));
        assert!(file.save_implicit(&Config::default()).expect("saved"));
        assert!(
            file.wrote_since(seq),
            "a save after the read makes it stale"
        );

        std::fs::write(&path, "{").expect("broken edit");
        assert!(read_config_change(&path).expect("reported").0.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_the_screen_follows_the_setting_live() {
        let mut config = Config::default();
        let handle = HotkeyHandle::detached(&config);
        let reads = || handle.read_screen.load(Ordering::Relaxed);
        assert!(!reads());
        for on in [true, false] {
            config.read_rewards_on_screen = on;
            handle.apply_config(&config);
            assert_eq!(reads(), on);
        }
    }

    fn saved_config(name: &str) -> (PathBuf, config::ConfigFile, Vec<u8>) {
        let dir =
            std::env::temp_dir().join(format!("kingsmerchant-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("config.json");
        let mut file = config::ConfigFile::new(path.clone());
        assert!(file.save_implicit(&Config::default()).expect("saved"));
        assert!(read_config_change(&path).is_none(), "our own save");
        let saved = std::fs::read(&path).expect("read");
        (path, file, saved)
    }

    fn remove_scratch(path: &Path) {
        let _ = std::fs::remove_dir_all(path.parent().expect("scratch dir"));
    }

    #[test]
    fn restoring_our_bytes_after_a_broken_edit_reloads() {
        let (path, mut file, saved) = saved_config("break-restore");
        std::fs::write(&path, "{").expect("broken edit");
        let (broken, _) = read_config_change(&path).expect("reported");
        file.set_invalid(broken.err());
        assert!(!file.save_implicit(&Config::default()).expect("blocked"));

        std::fs::write(&path, &saved).expect("restore");
        let (restored, seq) = read_config_change(&path).expect("restore reloads");
        assert!(!file.wrote_since(seq));
        file.set_invalid(restored.err());
        assert!(file.save_implicit(&Config::default()).expect("saved"));
        assert!(read_config_change(&path).is_none(), "our own save again");
        remove_scratch(&path);
    }

    #[test]
    fn restoring_our_bytes_after_a_valid_edit_reloads() {
        let (path, file, saved) = saved_config("edit-restore");
        std::fs::write(&path, r#"{"hotkey_quick":"F9"}"#).expect("external edit");
        let (edited, _) = read_config_change(&path).expect("edit reloads");
        assert_eq!(edited.expect("valid").hotkey_quick, "F9");

        std::fs::write(&path, &saved).expect("restore");
        let (restored, seq) = read_config_change(&path).expect("restore reloads");
        assert!(!file.wrote_since(seq));
        assert_eq!(
            restored.expect("valid").hotkey_quick,
            Config::default().hotkey_quick
        );
        remove_scratch(&path);
    }

    #[test]
    fn restoring_our_bytes_after_an_unreadable_file_reloads() {
        let (path, _file, saved) = saved_config("unreadable-restore");
        std::fs::remove_file(&path).expect("remove");
        std::fs::create_dir(&path).expect("directory in its place");
        assert!(read_config_change(&path).expect("reported").0.is_err());

        std::fs::remove_dir(&path).expect("remove");
        std::fs::write(&path, &saved).expect("restore");
        assert!(read_config_change(&path).expect("reloads").0.is_ok());
        remove_scratch(&path);
    }

    #[test]
    fn restore_reloads_when_only_a_blocked_save_saw_the_broken_file() {
        let (path, mut file, saved) = saved_config("blocked-save");
        std::fs::write(&path, "{").expect("broken edit");
        assert!(!file.save_implicit(&Config::default()).expect("blocked"));
        std::fs::write(&path, &saved).expect("restore");
        assert!(read_config_change(&path).expect("reloads").0.is_ok());
        remove_scratch(&path);
    }

    #[test]
    fn a_save_after_the_seq_was_sampled_is_still_ours() {
        let (path, mut file, _) = saved_config("newer-save");
        let sampled = config::own_write_seq(&path);
        let moved = Config {
            fixed_x: 777,
            ..Config::default()
        };
        assert!(file.save_implicit(&moved).expect("saved"));
        config::forget_own_write(&path, sampled);
        assert!(file.wrote_since(sampled));
        assert!(read_config_change(&path).is_none(), "newer save is ours");

        config::forget_own_write(&path, config::own_write_seq(&path));
        assert!(read_config_change(&path).is_some(), "current seq clears it");
        remove_scratch(&path);
    }
}
