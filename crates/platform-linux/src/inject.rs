//! Fast chat-command injection into the focused window (POE2) via a persistent
//! uinput virtual keyboard: clipboard the command, then Enter, Ctrl+V, Enter.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use evdev::{
    uinput::{VirtualDevice, VirtualDeviceBuilder},
    AttributeSet, EventType, InputEvent, Key,
};

use crate::clipboard::{read_clipboard_text, write_clipboard_text};
use crate::turns::{chat_turn, ChatTurn};

static DEVICE: OnceLock<Mutex<VirtualDevice>> = OnceLock::new();

/// Chat prefixes that open a fresh command line in POE (no Ctrl+A clear needed).
const AUTO_CLEAR_PREFIXES: &[char] = &['#', '%', '@', '$', '&', '/'];

/// Whether `command` opens a fresh chat line (starts with a chat prefix).
fn auto_clears(command: &str) -> bool {
    command
        .chars()
        .next()
        .is_some_and(|c| AUTO_CLEAR_PREFIXES.contains(&c))
}

/// Brief settle so the xclip selection helper is serving before the first keystroke.
const CLIPBOARD_SETTLE: Duration = Duration::from_millis(25);
/// Lets POE2 finish reading the pasted selection before the old value is restored.
const PASTE_GRACE: Duration = Duration::from_millis(120);
const PASTE_ATTEMPTS: usize = 3;

/// Open chat, paste `command`, and send it. Blocks ~250ms on the first call
/// (device setup); ~80ms after. Call off the UI thread.
pub fn send_chat_command(command: &str) -> Result<()> {
    device()?;
    paste_chat(&chat_turn(), &Desktop, command)
}

trait Desk {
    fn read(&self) -> Option<String>;
    fn write(&self, text: &str) -> Result<()>;
    fn paste(&self, command: &str) -> Result<()>;
    fn pause(&self, time: Duration);
}

struct Desktop;

impl Desk for Desktop {
    fn read(&self) -> Option<String> {
        read_clipboard_text().ok().flatten()
    }

    fn write(&self, text: &str) -> Result<()> {
        write_clipboard_text(text)
    }

    fn paste(&self, command: &str) -> Result<()> {
        paste_and_send(&mut *lock_device()?, command)
    }

    fn pause(&self, time: Duration) {
        thread::sleep(time);
    }
}

fn paste_chat(turn: &ChatTurn, desk: &impl Desk, command: &str) -> Result<()> {
    let holds_command = || desk.read().as_deref() == Some(command);
    let mut saved = None;
    let mut ready = false;
    let mut failed = None;
    for _ in 0..PASTE_ATTEMPTS {
        turn.let_copies_finish();
        // On a retry the clipboard may hold a newer copy, or still our own command.
        saved = desk.read().filter(|text| text != command).or(saved);
        if turn.copy_pressed() {
            continue;
        }
        if let Err(e) = desk.write(command) {
            failed = Some(e.context("set clipboard for chat paste"));
            break;
        }
        desk.pause(CLIPBOARD_SETTLE);
        ready = holds_command() && !turn.copy_pressed();
        if ready {
            break;
        }
    }
    let sent = if ready {
        let sent = desk.paste(command);
        desk.pause(PASTE_GRACE);
        sent
    } else {
        Err(failed.unwrap_or_else(|| anyhow!("something else kept using the clipboard")))
    };
    let Some(text) = saved else { return sent };
    for _ in 0..PASTE_ATTEMPTS {
        turn.let_copies_finish();
        if !holds_command() {
            break;
        }
        if !turn.copy_pressed() {
            let _ = desk.write(&text);
            break;
        }
    }
    sent
}

fn paste_and_send(device: &mut VirtualDevice, command: &str) -> Result<()> {
    // Fire the sequence with no gaps so POE2 drains it in one input tick and
    // closes chat before drawing a frame with it open; no pacing sleeps.
    tap(device, Key::KEY_ENTER)?;
    if !auto_clears(command) {
        ctrl_tap(device, Key::KEY_A)?;
    }
    ctrl_tap(device, Key::KEY_V)?;
    tap(device, Key::KEY_ENTER)
}

/// Synthesize Ctrl+C into the focused window so POE2 copies the item under the
/// cursor; needed when the price-check hotkey is rebound off Ctrl+C.
pub fn copy_item_under_cursor() -> Result<()> {
    ctrl_tap(&mut *lock_device()?, Key::KEY_C)
}

fn lock_device() -> Result<MutexGuard<'static, VirtualDevice>> {
    Ok(device()?.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Create the virtual keyboard ahead of time so the first real use is instant.
pub fn warm_up() {
    if let Err(e) = device() {
        tracing::warn!(error = %format!("{e:#}"), "could not pre-create injection device");
    }
}

/// The shared virtual keyboard, created on first call (one-time enumeration wait).
fn device() -> Result<&'static Mutex<VirtualDevice>> {
    if let Some(d) = DEVICE.get() {
        return Ok(d);
    }
    let mut keys = AttributeSet::<Key>::new();
    for k in [
        Key::KEY_ENTER,
        Key::KEY_LEFTCTRL,
        Key::KEY_A,
        Key::KEY_V,
        Key::KEY_C,
    ] {
        keys.insert(k);
    }
    let device = VirtualDeviceBuilder::new()
        .context("open /dev/uinput (in the `input` group?)")?
        .name("kingsmerchant-virtual-kbd")
        .with_keys(&keys)
        .context("declare virtual keyboard keys")?
        .build()
        .context("create uinput keyboard")?;
    // Let the compositor enumerate the new device before it's first used.
    thread::sleep(Duration::from_millis(250));
    Ok(DEVICE.get_or_init(|| Mutex::new(device)))
}

fn emit(device: &mut VirtualDevice, key: Key, value: i32) -> Result<()> {
    device
        .emit(&[InputEvent::new(EventType::KEY, key.code(), value)])
        .context("emit key event")
}

fn tap(device: &mut VirtualDevice, key: Key) -> Result<()> {
    emit(device, key, 1)?;
    emit(device, key, 0)
}

fn ctrl_tap(device: &mut VirtualDevice, key: Key) -> Result<()> {
    emit(device, Key::KEY_LEFTCTRL, 1)?;
    let tapped = emit(device, key, 1).and_then(|()| emit(device, key, 0));
    // Always release Ctrl even if the tap failed, so it's never left stuck down.
    let released = emit(device, Key::KEY_LEFTCTRL, 0);
    tapped.and(released)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use super::{auto_clears, paste_chat, Desk, Result, CLIPBOARD_SETTLE, PASTE_GRACE};
    use crate::turns::tests::turns;
    use crate::turns::Turns;

    const COMMAND: &str = "/hideout";

    struct FakeDesk {
        turns: &'static Turns,
        clipboard: Arc<Mutex<String>>,
        pasted: RefCell<Vec<String>>,
        copy_during: Option<Duration>,
        reader: RefCell<Option<JoinHandle<String>>>,
        game_copies: bool,
        thief: bool,
        copy_on_read: Cell<usize>,
        jammed: bool,
    }

    impl FakeDesk {
        fn new(copy_during: Option<Duration>) -> Self {
            FakeDesk {
                turns: turns(),
                clipboard: Arc::new(Mutex::new("old item".to_string())),
                pasted: RefCell::default(),
                copy_during,
                reader: RefCell::default(),
                game_copies: true,
                thief: false,
                copy_on_read: Cell::new(0),
                jammed: false,
            }
        }

        fn run(&self) -> Result<()> {
            paste_chat(&self.turns.chat(), self, COMMAND)
        }

        fn press_copy(&self) {
            let copy = self.turns.copy();
            if self.game_copies {
                self.write("new item").unwrap();
            }
            let clipboard = Arc::clone(&self.clipboard);
            *self.reader.borrow_mut() = Some(thread::spawn(move || {
                copy.wait_for_chat();
                let read = clipboard.lock().unwrap().clone();
                copy.finish();
                read
            }));
        }

        fn clipboard(&self) -> String {
            self.clipboard.lock().unwrap().clone()
        }

        fn item_read(&self) -> String {
            self.reader.take().unwrap().join().unwrap()
        }
    }

    impl Desk for FakeDesk {
        fn read(&self) -> Option<String> {
            let seen = self.clipboard();
            let left = self.copy_on_read.get();
            self.copy_on_read.set(left.saturating_sub(1));
            if left == 1 {
                self.press_copy();
            }
            Some(seen)
        }

        fn write(&self, text: &str) -> Result<()> {
            anyhow::ensure!(!self.jammed, "xclip failed");
            *self.clipboard.lock().unwrap() = text.to_string();
            Ok(())
        }

        fn paste(&self, _command: &str) -> Result<()> {
            self.pasted.borrow_mut().push(self.clipboard());
            Ok(())
        }

        fn pause(&self, time: Duration) {
            if self.thief {
                self.write("stolen").unwrap();
            }
            if self.copy_during == Some(time) && self.reader.borrow().is_none() {
                self.press_copy();
            }
        }
    }

    #[test]
    fn a_chat_paste_restores_the_clipboard() {
        let desk = FakeDesk::new(None);
        desk.run().unwrap();
        assert_eq!(*desk.pasted.borrow(), [COMMAND]);
        assert_eq!(desk.clipboard(), "old item");
    }

    #[test]
    fn an_item_copied_before_the_paste_is_never_pasted_or_lost() {
        let desk = FakeDesk::new(Some(CLIPBOARD_SETTLE));
        desk.run().unwrap();
        assert_eq!(desk.item_read(), "new item");
        assert_eq!(*desk.pasted.borrow(), [COMMAND]);
        assert_eq!(desk.clipboard(), "new item");
    }

    #[test]
    fn an_item_copied_after_the_paste_is_not_overwritten() {
        let desk = FakeDesk::new(Some(PASTE_GRACE));
        desk.run().unwrap();
        assert_eq!(desk.item_read(), "new item");
        assert_eq!(*desk.pasted.borrow(), [COMMAND]);
        assert_eq!(desk.clipboard(), "new item");
    }

    #[test]
    fn an_item_copied_while_the_clipboard_is_read_survives() {
        for read in [1, 3] {
            let desk = FakeDesk::new(None);
            desk.copy_on_read.set(read);
            desk.run().unwrap();
            assert_eq!(desk.item_read(), "new item", "read {read}");
            assert_eq!(*desk.pasted.borrow(), [COMMAND]);
            assert_eq!(desk.clipboard(), "new item");
        }
    }

    #[test]
    fn nothing_is_pasted_when_the_clipboard_cannot_be_set() {
        let desk = FakeDesk {
            jammed: true,
            ..FakeDesk::new(None)
        };
        assert!(desk.run().is_err());
        assert!(desk.pasted.borrow().is_empty());
        assert_eq!(desk.clipboard(), "old item");
    }

    #[test]
    fn a_copy_the_game_skipped_still_restores_the_old_clipboard() {
        for moment in [CLIPBOARD_SETTLE, PASTE_GRACE] {
            let desk = FakeDesk {
                game_copies: false,
                ..FakeDesk::new(Some(moment))
            };
            desk.run().unwrap();
            assert_ne!(desk.item_read(), "old item");
            assert_eq!(*desk.pasted.borrow(), [COMMAND]);
            assert_eq!(desk.clipboard(), "old item");
        }
    }

    #[test]
    fn nothing_is_pasted_while_another_program_keeps_the_clipboard() {
        let desk = FakeDesk {
            thief: true,
            ..FakeDesk::new(None)
        };
        assert!(desk.run().is_err());
        assert!(desk.pasted.borrow().is_empty());
        assert_eq!(desk.clipboard(), "stolen");
    }

    #[test]
    fn auto_clears_recognizes_chat_prefixes() {
        for cmd in [
            "/hideout",
            "@friend hi",
            "#global hi",
            "%party",
            "$trade",
            "&guild",
        ] {
            assert!(auto_clears(cmd), "{cmd:?} should auto-clear");
        }
    }

    #[test]
    fn auto_clears_false_for_plain_text_or_empty() {
        assert!(!auto_clears("hello world"));
        assert!(!auto_clears(""));
        assert!(!auto_clears(" /hideout"));
    }
}
