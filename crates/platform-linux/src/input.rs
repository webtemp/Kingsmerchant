//! Global hotkey detection by reading evdev keyboards (`/dev/input/event*`)
//! directly, since KDE Plasma 6 Wayland has no usable global-shortcut path for an
//! XWayland overlay. Requires the user to be in the `input` group. One blocking
//! reader thread per keyboard.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SendError, Sender};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use evdev::raw_stream::RawDevice;
use evdev::{AttributeSetRef, EventSummary, InputEvent, KeyCode, SynchronizationCode};
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use tracing::{debug, warn};

const BY_ID_DIR: &str = "/dev/input/by-id";
const KBD_SUFFIX: &str = "-event-kbd";
const INPUT_DIR: &str = "/dev/input";
const SYSFS_INPUT: &str = "/sys/class/input";
// Must match the uinput device name in inject.rs, or we'd read our own injected keys.
const OWN_VIRTUAL_KBD: &str = "kingsmerchant-virtual-kbd";
const RESCAN_INTERVAL: Duration = Duration::from_secs(2);
const BACKOFF_START: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_mins(5);
const EARLY_EXIT: Duration = Duration::from_secs(5);
const HELD_RECHECK: Duration = Duration::from_secs(1);

const L_CTRL: u8 = 1;
const R_CTRL: u8 = 1 << 1;
const L_ALT: u8 = 1 << 2;
const R_ALT: u8 = 1 << 3;
const L_SHIFT: u8 = 1 << 4;
const R_SHIFT: u8 = 1 << 5;
const CTRL: u8 = L_CTRL | R_CTRL;
const ALT: u8 = L_ALT | R_ALT;
const SHIFT: u8 = L_SHIFT | R_SHIFT;
const MODIFIER_KEYS: [(KeyCode, u8); 6] = [
    (KeyCode::KEY_LEFTCTRL, L_CTRL),
    (KeyCode::KEY_RIGHTCTRL, R_CTRL),
    (KeyCode::KEY_LEFTALT, L_ALT),
    (KeyCode::KEY_RIGHTALT, R_ALT),
    (KeyCode::KEY_LEFTSHIFT, L_SHIFT),
    (KeyCode::KEY_RIGHTSHIFT, R_SHIFT),
];

/// A recognized global hotkey press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// The price-check hotkey (Ctrl+C by default).
    QuickCopy,
    /// Dismiss the overlay — Escape or Alt+Tab.
    Close,
    /// Ctrl / Alt state changed; reported from evdev since the overlay has no focus.
    Modifiers { ctrl: bool, alt: bool },
    /// F5 — run the configured chat macro (e.g. `/hideout`).
    Macro,
    /// F2 — run the second configured chat macro (e.g. `/exit`).
    Macro2,
    /// Open the settings surface (Ctrl+Alt+S by default); not gated to POE2 focus.
    OpenSettings,
}

/// A key plus an exact modifier combination, e.g. `"Ctrl+Alt+C"` / `"F5"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    key: KeyCode,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl Binding {
    /// Parse `"Ctrl+Alt+C"`-style strings (case-insensitive; last segment is the key).
    pub(crate) fn parse(s: &str) -> anyhow::Result<Self> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key = None;
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                other => {
                    key =
                        Some(key_from_name(other).ok_or_else(|| {
                            anyhow::anyhow!("unknown key `{part}` in hotkey `{s}`")
                        })?);
                }
            }
        }
        let key = key.ok_or_else(|| anyhow::anyhow!("no key in hotkey `{s}`"))?;
        Ok(Binding {
            key,
            ctrl,
            alt,
            shift,
        })
    }

    fn matches(self, key: KeyCode, ctrl: bool, alt: bool, shift: bool) -> bool {
        self.key == key && self.ctrl == ctrl && self.alt == alt && self.shift == shift
    }

    /// Whether this is exactly POE2's own copy combo (Ctrl+C).
    fn is_native_copy(self) -> bool {
        self.key == KeyCode::KEY_C && self.ctrl && !self.alt && !self.shift
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HotkeyBindings {
    pub quick: Binding,
    pub close: Binding,
    pub macro_: Binding,
    pub macro2: Binding,
    pub settings: Binding,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        HotkeyBindings {
            quick: Binding {
                key: KeyCode::KEY_C,
                ctrl: true,
                alt: false,
                shift: false,
            },
            close: Binding {
                key: KeyCode::KEY_ESC,
                ctrl: false,
                alt: false,
                shift: false,
            },
            macro_: Binding {
                key: KeyCode::KEY_F5,
                ctrl: false,
                alt: false,
                shift: false,
            },
            macro2: Binding {
                key: KeyCode::KEY_F2,
                ctrl: false,
                alt: false,
                shift: false,
            },
            settings: Binding {
                key: KeyCode::KEY_S,
                ctrl: true,
                alt: true,
                shift: false,
            },
        }
    }
}

impl HotkeyBindings {
    /// Build from config strings, falling back to the default for any that fail to parse.
    pub fn from_strings(
        quick: &str,
        macro_: &str,
        macro2: &str,
        close: &str,
        settings: &str,
    ) -> Self {
        let d = Self::default();
        let one = |s: &str, fallback: Binding| {
            Binding::parse(s).unwrap_or_else(|e| {
                warn!(error = %e, "invalid hotkey; using default");
                fallback
            })
        };
        HotkeyBindings {
            quick: one(quick, d.quick),
            macro_: one(macro_, d.macro_),
            macro2: one(macro2, d.macro2),
            close: one(close, d.close),
            settings: one(settings, d.settings),
        }
    }

    /// Whether the quick hotkey needs a synthesized Ctrl+C copy (true unless it is Ctrl+C).
    pub fn quick_needs_synthetic_copy(&self) -> bool {
        !self.quick.is_native_copy()
    }

    /// Which action a key-press maps to, given the exact modifier state.
    fn event_for(&self, key: KeyCode, ctrl: bool, alt: bool, shift: bool) -> Option<HotkeyEvent> {
        if self.quick.matches(key, ctrl, alt, shift) {
            Some(HotkeyEvent::QuickCopy)
        } else if self.close.matches(key, ctrl, alt, shift) {
            Some(HotkeyEvent::Close)
        } else if self.macro_.matches(key, ctrl, alt, shift) {
            Some(HotkeyEvent::Macro)
        } else if self.macro2.matches(key, ctrl, alt, shift) {
            Some(HotkeyEvent::Macro2)
        } else if self.settings.matches(key, ctrl, alt, shift) {
            Some(HotkeyEvent::OpenSettings)
        } else {
            None
        }
    }
}

/// Map a key name (`"c"`, `"f5"`, `"escape"`, `"space"`, …) to an evdev [`KeyCode`].
fn key_from_name(name: &str) -> Option<KeyCode> {
    let n = name.to_ascii_lowercase();
    if let Some(c) = n.chars().next() {
        if n.len() == 1 && c.is_ascii_alphanumeric() {
            return ascii_key(c);
        }
    }
    Some(match n.as_str() {
        "escape" | "esc" => KeyCode::KEY_ESC,
        "enter" | "return" => KeyCode::KEY_ENTER,
        "space" => KeyCode::KEY_SPACE,
        "tab" => KeyCode::KEY_TAB,
        "f1" => KeyCode::KEY_F1,
        "f2" => KeyCode::KEY_F2,
        "f3" => KeyCode::KEY_F3,
        "f4" => KeyCode::KEY_F4,
        "f5" => KeyCode::KEY_F5,
        "f6" => KeyCode::KEY_F6,
        "f7" => KeyCode::KEY_F7,
        "f8" => KeyCode::KEY_F8,
        "f9" => KeyCode::KEY_F9,
        "f10" => KeyCode::KEY_F10,
        "f11" => KeyCode::KEY_F11,
        "f12" => KeyCode::KEY_F12,
        _ => return None,
    })
}

fn ascii_key(c: char) -> Option<KeyCode> {
    Some(match c {
        'a' => KeyCode::KEY_A,
        'b' => KeyCode::KEY_B,
        'c' => KeyCode::KEY_C,
        'd' => KeyCode::KEY_D,
        'e' => KeyCode::KEY_E,
        'f' => KeyCode::KEY_F,
        'g' => KeyCode::KEY_G,
        'h' => KeyCode::KEY_H,
        'i' => KeyCode::KEY_I,
        'j' => KeyCode::KEY_J,
        'k' => KeyCode::KEY_K,
        'l' => KeyCode::KEY_L,
        'm' => KeyCode::KEY_M,
        'n' => KeyCode::KEY_N,
        'o' => KeyCode::KEY_O,
        'p' => KeyCode::KEY_P,
        'q' => KeyCode::KEY_Q,
        'r' => KeyCode::KEY_R,
        's' => KeyCode::KEY_S,
        't' => KeyCode::KEY_T,
        'u' => KeyCode::KEY_U,
        'v' => KeyCode::KEY_V,
        'w' => KeyCode::KEY_W,
        'x' => KeyCode::KEY_X,
        'y' => KeyCode::KEY_Y,
        'z' => KeyCode::KEY_Z,
        '0' => KeyCode::KEY_0,
        '1' => KeyCode::KEY_1,
        '2' => KeyCode::KEY_2,
        '3' => KeyCode::KEY_3,
        '4' => KeyCode::KEY_4,
        '5' => KeyCode::KEY_5,
        '6' => KeyCode::KEY_6,
        '7' => KeyCode::KEY_7,
        '8' => KeyCode::KEY_8,
        '9' => KeyCode::KEY_9,
        _ => return None,
    })
}

/// A shared, live-updatable set of [`HotkeyBindings`]; rebinds take effect without restart.
#[derive(Clone)]
pub struct HotkeyControl {
    bindings: Arc<RwLock<HotkeyBindings>>,
}

impl HotkeyControl {
    pub fn new(bindings: HotkeyBindings) -> Self {
        HotkeyControl {
            bindings: Arc::new(RwLock::new(bindings)),
        }
    }

    /// Replace the live bindings (e.g. after a settings change).
    pub fn set(&self, bindings: HotkeyBindings) {
        *self
            .bindings
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = bindings;
    }

    /// A snapshot of the current bindings.
    pub fn snapshot(&self) -> HotkeyBindings {
        *self
            .bindings
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Start watching every connected keyboard for the hotkeys. Returns a receiver
/// yielding a [`HotkeyEvent`] per matching press; a detached supervisor thread
/// keeps rescanning, so keyboards that are absent or unopenable now (KVM switch,
/// slow enumeration, unplug/re-enumerate) are picked up as soon as they appear.
pub fn watch_hotkeys(control: &HotkeyControl) -> anyhow::Result<Receiver<HotkeyEvent>> {
    let (tx, rx) = mpsc::channel();
    let mut supervisor = Supervisor::new(tx, control.bindings.clone());
    let devices = keyboard_paths().unwrap_or_else(|err| {
        warn!(%err, "could not list {INPUT_DIR}");
        Vec::new()
    });
    let found = devices.len();
    let opened = supervisor.scan(devices);
    if opened > 0 {
        debug!(keyboards = opened, "watching for hotkeys");
    } else if found == 0 {
        warn!("no keyboards under {INPUT_DIR} yet; hotkeys start working once one appears");
    } else {
        warn!(
            found,
            "could not open any keyboard; still retrying (permission errors mean you must be in the `input` group)"
        );
    }
    thread::Builder::new()
        .name("evdev:supervisor".into())
        .spawn(move || supervisor.run())?;
    Ok(rx)
}

struct ModState {
    tx: Sender<HotkeyEvent>,
    held: HashMap<u64, u8>,
    published: (bool, bool),
}

impl ModState {
    fn new(tx: Sender<HotkeyEvent>) -> Self {
        ModState {
            tx,
            held: HashMap::new(),
            published: (false, false),
        }
    }

    fn merged(&self) -> u8 {
        self.held.values().fold(0, |acc, mask| acc | mask)
    }

    fn set(&mut self, reader: u64, mask: u8) -> Result<(), SendError<HotkeyEvent>> {
        if mask == 0 {
            self.held.remove(&reader);
        } else {
            self.held.insert(reader, mask);
        }
        let merged = self.merged();
        let now = (merged & CTRL != 0, merged & ALT != 0);
        if now == self.published {
            return Ok(());
        }
        self.published = now;
        self.tx.send(HotkeyEvent::Modifiers {
            ctrl: now.0,
            alt: now.1,
        })
    }
}

#[derive(Default)]
struct Readers {
    open: HashSet<PathBuf>,
    exits: Vec<Exit>,
}

struct Exit {
    node: PathBuf,
    label: String,
    early: bool,
    error: Option<io::Error>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Backoff {
    retry_at: Instant,
    delay: Duration,
}

struct Supervisor {
    tx: Sender<HotkeyEvent>,
    bindings: Arc<RwLock<HotkeyBindings>>,
    mods: Arc<Mutex<ModState>>,
    readers: Arc<Mutex<Readers>>,
    failed: HashMap<PathBuf, Backoff>,
    next_id: u64,
}

impl Supervisor {
    fn new(tx: Sender<HotkeyEvent>, bindings: Arc<RwLock<HotkeyBindings>>) -> Self {
        Supervisor {
            mods: Arc::new(Mutex::new(ModState::new(tx.clone()))),
            tx,
            bindings,
            readers: Arc::default(),
            failed: HashMap::new(),
            next_id: 0,
        }
    }

    fn run(mut self) {
        loop {
            thread::sleep(RESCAN_INTERVAL);
            match keyboard_paths() {
                Ok(paths) => {
                    self.scan(paths);
                }
                Err(err) => debug!(%err, "keyboard rescan failed"),
            }
        }
    }

    fn scan(&mut self, paths: Vec<PathBuf>) -> usize {
        let now = Instant::now();
        self.reap(now);
        let mut seen = HashSet::new();
        let mut opened = 0;
        for path in paths {
            let Ok(node) = path.canonicalize() else {
                continue;
            };
            if !seen.insert(node.clone()) || lock(&self.readers).open.contains(&node) {
                continue;
            }
            if self.failed.get(&node).is_some_and(|b| now < b.retry_at) {
                continue;
            }
            match self.spawn_reader(&path, &node) {
                Ok(()) => opened += 1,
                Err(err) => {
                    if !self.fail(node, now) {
                        debug!(device = %path.display(), %err, "keyboard still unopenable");
                    } else if is_permission_denied(&err) {
                        warn!(device = %path.display(), %err, "permission denied opening keyboard; add your user to the `input` group and restart the computer");
                    } else {
                        warn!(device = %path.display(), %err, "could not open keyboard");
                    }
                }
            }
        }
        self.failed.retain(|node, _| seen.contains(node));
        if opened > 0 {
            debug!(keyboards = opened, "opened keyboards");
        }
        opened
    }

    fn reap(&mut self, now: Instant) {
        let exits = std::mem::take(&mut lock(&self.readers).exits);
        for exit in exits {
            let Some(err) = exit.error else {
                self.failed.remove(&exit.node);
                continue;
            };
            if !exit.early {
                self.failed.remove(&exit.node);
                warn!(device = %exit.label, %err, "keyboard read ended");
            } else if self.fail(exit.node, now) {
                warn!(device = %exit.label, %err, "keyboard read failed right after opening; backing off");
            } else {
                debug!(device = %exit.label, %err, "keyboard read failed again");
            }
        }
    }

    fn fail(&mut self, node: PathBuf, now: Instant) -> bool {
        match self.failed.entry(node) {
            Entry::Occupied(mut entry) => {
                let backoff = entry.get_mut();
                backoff.delay = (backoff.delay * 2).min(BACKOFF_MAX);
                backoff.retry_at = now + backoff.delay;
                false
            }
            Entry::Vacant(entry) => {
                entry.insert(Backoff {
                    retry_at: now + BACKOFF_START,
                    delay: BACKOFF_START,
                });
                true
            }
        }
    }

    fn spawn_reader(&mut self, path: &Path, node: &Path) -> anyhow::Result<()> {
        let mut device = RawDevice::open(path)?;
        self.next_id += 1;
        let label = path.display().to_string();
        let mut reader = Reader::new(
            self.next_id,
            self.tx.clone(),
            self.bindings.clone(),
            self.mods.clone(),
        );
        lock(&self.readers).open.insert(node.to_path_buf());
        let guard = ReaderGuard {
            readers: self.readers.clone(),
            mods: self.mods.clone(),
            id: self.next_id,
            node: node.to_path_buf(),
            label: label.clone(),
            opened: Instant::now(),
            error: None,
        };
        thread::Builder::new()
            .name(format!("evdev:{label}"))
            .spawn(move || {
                let mut guard = guard;
                if let Err(Stop::Read(err)) = reader_loop(&mut device, &mut reader) {
                    guard.error = Some(err);
                }
            })?;
        Ok(())
    }
}

struct ReaderGuard {
    readers: Arc<Mutex<Readers>>,
    mods: Arc<Mutex<ModState>>,
    id: u64,
    node: PathBuf,
    label: String,
    opened: Instant,
    error: Option<io::Error>,
}

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        let _ = lock(&self.mods).set(self.id, 0);
        let mut readers = lock(&self.readers);
        readers.open.remove(&self.node);
        readers.exits.push(Exit {
            node: std::mem::take(&mut self.node),
            label: std::mem::take(&mut self.label),
            early: self.opened.elapsed() < EARLY_EXIT,
            error: self.error.take(),
        });
    }
}

fn is_permission_denied(err: &anyhow::Error) -> bool {
    err.downcast_ref::<io::Error>()
        .is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `by-id` `*-event-kbd` links first (nicer labels), then keyboard-like `event*` nodes.
fn keyboard_paths() -> anyhow::Result<Vec<PathBuf>> {
    let mut paths = list_dir(BY_ID_DIR, |name| name.ends_with(KBD_SUFFIX))?;
    paths.extend(list_dir(INPUT_DIR, |name| {
        name.starts_with("event")
            && sysfs_attr(name, "capabilities/key").is_some_and(|caps| caps_are_keyboard(&caps))
    })?);
    paths.retain(|path| !is_own_device(path));
    Ok(paths)
}

fn list_dir(dir: &str, keep: impl Fn(&str) -> bool) -> anyhow::Result<Vec<PathBuf>> {
    let dir = Path::new(dir);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if keep(&entry.file_name().to_string_lossy()) {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

fn sysfs_attr(event: &str, attr: &str) -> Option<String> {
    std::fs::read_to_string(Path::new(SYSFS_INPUT).join(event).join("device").join(attr)).ok()
}

fn caps_are_keyboard(caps: &str) -> bool {
    let bits = usize::BITS as usize;
    let words: Vec<usize> = caps
        .split_whitespace()
        .rev()
        .map(|word| usize::from_str_radix(word, 16).unwrap_or(0))
        .collect();
    let has = |key: KeyCode| {
        let bit = usize::from(key.code());
        words
            .get(bit / bits)
            .is_some_and(|word| word >> (bit % bits) & 1 == 1)
    };
    has(KeyCode::KEY_LEFTCTRL) && ('a'..='z').filter_map(ascii_key).all(has)
}

fn is_own_device(path: &Path) -> bool {
    path.canonicalize()
        .ok()
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|event| sysfs_attr(&event.to_string_lossy(), "name"))
        .is_some_and(|name| name.trim() == OWN_VIRTUAL_KBD)
}

fn modifier_bit(key: KeyCode) -> u8 {
    MODIFIER_KEYS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(0, |(_, bit)| *bit)
}

fn modifier_mask(keys: &AttributeSetRef<KeyCode>) -> u8 {
    MODIFIER_KEYS
        .iter()
        .filter(|(k, _)| keys.contains(*k))
        .fold(0, |mask, (_, bit)| mask | bit)
}

fn key_mask(device: &RawDevice) -> Option<u8> {
    device.get_key_state().ok().map(|keys| modifier_mask(&keys))
}

fn readable(device: &RawDevice, timeout: Duration) -> bool {
    let timeout = PollTimeout::try_from(timeout).unwrap_or(PollTimeout::MAX);
    let mut fds = [PollFd::new(device.as_fd(), PollFlags::POLLIN)];
    poll(&mut fds, timeout) != Ok(0)
}

enum Stop {
    Closed,
    Read(io::Error),
}

impl From<SendError<HotkeyEvent>> for Stop {
    fn from(_: SendError<HotkeyEvent>) -> Self {
        Stop::Closed
    }
}

struct Reader {
    id: u64,
    tx: Sender<HotkeyEvent>,
    bindings: Arc<RwLock<HotkeyBindings>>,
    mods: Arc<Mutex<ModState>>,
    mask: u8,
    dropping: bool,
}

impl Reader {
    fn new(
        id: u64,
        tx: Sender<HotkeyEvent>,
        bindings: Arc<RwLock<HotkeyBindings>>,
        mods: Arc<Mutex<ModState>>,
    ) -> Self {
        Reader {
            id,
            tx,
            bindings,
            mods,
            mask: 0,
            dropping: false,
        }
    }

    fn set_mask(&mut self, mask: u8) -> Result<(), Stop> {
        if mask != self.mask {
            self.mask = mask;
            lock(&self.mods).set(self.id, mask)?;
        }
        Ok(())
    }

    fn handle_batch(
        &mut self,
        events: &[InputEvent],
        mut resync: impl FnMut() -> Option<u8>,
    ) -> Result<(), Stop> {
        let mut stale = false;
        for event in events {
            match event.destructure() {
                EventSummary::Synchronization(_, SynchronizationCode::SYN_DROPPED, _) => {
                    // EVIOCGKEY flushes queued key events, so the rest of this batch predates it.
                    self.dropping = true;
                    stale = true;
                    if let Some(mask) = resync() {
                        self.set_mask(mask)?;
                    }
                }
                EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _)
                    if self.dropping =>
                {
                    self.dropping = false;
                }
                _ if self.dropping || stale => {}
                EventSummary::Key(_, key, value) => self.key(key, value)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn key(&mut self, key: KeyCode, value: i32) -> Result<(), Stop> {
        let bit = modifier_bit(key);
        if bit != 0 {
            self.set_mask(if value == 0 {
                self.mask & !bit
            } else {
                self.mask | bit
            })?;
        }
        // value: 0 = release, 1 = press, 2 = autorepeat; actions fire on the initial press only.
        if value != 1 {
            return Ok(());
        }
        let merged = lock(&self.mods).merged();
        let (ctrl, alt, shift) = (merged & CTRL != 0, merged & ALT != 0, merged & SHIFT != 0);
        if alt && key == KeyCode::KEY_TAB {
            self.tx.send(HotkeyEvent::Close)?;
        }
        let matched = self
            .bindings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .event_for(key, ctrl, alt, shift);
        if let Some(hotkey) = matched {
            self.tx.send(hotkey)?;
        }
        Ok(())
    }
}

fn reader_loop(device: &mut RawDevice, reader: &mut Reader) -> Result<(), Stop> {
    reader.set_mask(key_mask(device).unwrap_or(0))?;
    let mut batch = Vec::new();
    loop {
        // A grabbed device (keyd, input-remapper) never delivers the release; re-query while held.
        if reader.mask != 0 && !readable(device, HELD_RECHECK) {
            if let Some(mask) = key_mask(device) {
                reader.set_mask(mask)?;
            }
            continue;
        }
        batch.extend(device.fetch_events().map_err(Stop::Read)?);
        reader.handle_batch(&batch, || key_mask(device))?;
        batch.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_and_key() {
        let b = Binding::parse("Ctrl+Alt+C").unwrap();
        assert!(b.ctrl && b.alt && !b.shift && b.key == KeyCode::KEY_C);
        let f5 = Binding::parse("F5").unwrap();
        assert!(!f5.ctrl && !f5.alt && f5.key == KeyCode::KEY_F5);
        assert_eq!(Binding::parse("escape").unwrap().key, KeyCode::KEY_ESC);
        assert!(Binding::parse("Ctrl+Nonsense").is_err());
    }

    #[test]
    fn parse_is_case_insensitive_and_trims_whitespace() {
        let spaced = Binding::parse("CONTROL + alt + c").unwrap();
        let tight = Binding::parse("ctrl+ALT+C").unwrap();
        assert_eq!(spaced, tight);
        assert!(spaced.ctrl && spaced.alt && !spaced.shift && spaced.key == KeyCode::KEY_C);
    }

    #[test]
    fn parse_handles_shift_and_control_alias() {
        let b = Binding::parse("Shift+Control+A").unwrap();
        assert!(b.ctrl && b.shift && !b.alt && b.key == KeyCode::KEY_A);
    }

    #[test]
    fn parse_rejects_missing_key_or_empty() {
        assert!(Binding::parse("Ctrl+Alt").is_err());
        assert!(Binding::parse("").is_err());
        assert!(Binding::parse("+").is_err());
        assert!(Binding::parse("Ctrl+").is_err());
    }

    #[test]
    fn parse_last_key_segment_wins() {
        assert_eq!(Binding::parse("a+b").unwrap().key, KeyCode::KEY_B);
    }

    #[test]
    fn key_from_name_covers_letters_digits_and_named_keys() {
        assert_eq!(key_from_name("c"), Some(KeyCode::KEY_C));
        assert_eq!(key_from_name("Z"), Some(KeyCode::KEY_Z));
        assert_eq!(key_from_name("0"), Some(KeyCode::KEY_0));
        assert_eq!(key_from_name("9"), Some(KeyCode::KEY_9));
        assert_eq!(key_from_name("esc"), Some(KeyCode::KEY_ESC));
        assert_eq!(key_from_name("Escape"), Some(KeyCode::KEY_ESC));
        assert_eq!(key_from_name("return"), Some(KeyCode::KEY_ENTER));
        assert_eq!(key_from_name("enter"), Some(KeyCode::KEY_ENTER));
        assert_eq!(key_from_name("space"), Some(KeyCode::KEY_SPACE));
        assert_eq!(key_from_name("tab"), Some(KeyCode::KEY_TAB));
        assert_eq!(key_from_name("f1"), Some(KeyCode::KEY_F1));
        assert_eq!(key_from_name("F12"), Some(KeyCode::KEY_F12));
    }

    #[test]
    fn key_from_name_rejects_unknown() {
        assert_eq!(key_from_name("f13"), None);
        assert_eq!(key_from_name("nonsense"), None);
        assert_eq!(key_from_name("!"), None);
        assert_eq!(key_from_name(""), None);
    }

    #[test]
    fn exact_match_maps_quick_and_others() {
        let b = HotkeyBindings::default();
        assert_eq!(
            b.event_for(KeyCode::KEY_C, true, false, false),
            Some(HotkeyEvent::QuickCopy)
        );
        assert_eq!(b.event_for(KeyCode::KEY_C, true, true, false), None);
        assert_eq!(b.event_for(KeyCode::KEY_C, false, false, false), None);
        assert_eq!(
            b.event_for(KeyCode::KEY_F5, false, false, false),
            Some(HotkeyEvent::Macro)
        );
        assert_eq!(
            b.event_for(KeyCode::KEY_F2, false, false, false),
            Some(HotkeyEvent::Macro2)
        );
        assert_eq!(
            b.event_for(KeyCode::KEY_ESC, false, false, false),
            Some(HotkeyEvent::Close)
        );
    }

    #[test]
    fn event_for_requires_exact_modifiers() {
        let b = HotkeyBindings::default();
        assert_eq!(b.event_for(KeyCode::KEY_C, true, false, true), None);
        assert_eq!(b.event_for(KeyCode::KEY_F5, true, false, false), None);
        assert_eq!(b.event_for(KeyCode::KEY_X, false, false, false), None);
    }

    #[test]
    fn from_strings_falls_back_on_invalid_binding() {
        let b = HotkeyBindings::from_strings("not-a-key", "F5", "F2", "Escape", "Ctrl+Alt+S");
        assert_eq!(b.quick, HotkeyBindings::default().quick);
        assert_eq!(
            b.event_for(KeyCode::KEY_C, true, false, false),
            Some(HotkeyEvent::QuickCopy)
        );
    }

    #[test]
    fn from_strings_rebinds_to_custom_keys() {
        let b = HotkeyBindings::from_strings("Ctrl+D", "F8", "F9", "Q", "Ctrl+Alt+P");
        assert_eq!(
            b.event_for(KeyCode::KEY_D, true, false, false),
            Some(HotkeyEvent::QuickCopy)
        );
        assert_eq!(
            b.event_for(KeyCode::KEY_F8, false, false, false),
            Some(HotkeyEvent::Macro)
        );
        assert_eq!(
            b.event_for(KeyCode::KEY_Q, false, false, false),
            Some(HotkeyEvent::Close)
        );
        assert_eq!(
            b.event_for(KeyCode::KEY_P, true, true, false),
            Some(HotkeyEvent::OpenSettings)
        );
    }

    #[test]
    fn quick_needs_synthetic_copy_only_when_not_ctrl_c() {
        assert!(!HotkeyBindings::default().quick_needs_synthetic_copy());
        let rebound = HotkeyBindings::from_strings("Ctrl+D", "F5", "F2", "Escape", "Ctrl+Alt+S");
        assert!(rebound.quick_needs_synthetic_copy());
        assert!(
            HotkeyBindings::from_strings("C", "F5", "F2", "Escape", "Ctrl+Alt+S")
                .quick_needs_synthetic_copy()
        );
        assert!(
            HotkeyBindings::from_strings("Ctrl+Alt+C", "F5", "F2", "Escape", "Ctrl+Alt+S")
                .quick_needs_synthetic_copy()
        );
    }

    #[test]
    fn scan_dedups_symlinks_and_backs_off_failed_opens() {
        let dir = std::env::temp_dir().join(format!("km-input-scan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("not-a-device");
        std::fs::write(&file, b"").unwrap();
        let link = dir.join("link-event-kbd");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&file, &link).unwrap();
        let node = file.canonicalize().unwrap();

        let (mut sup, _rx) = supervisor();
        assert_eq!(sup.scan(vec![file.clone(), link.clone()]), 0);
        assert_eq!(sup.failed.len(), 1);
        let first = sup.failed[&node];
        sup.scan(vec![link.clone()]);
        assert_eq!(sup.failed[&node], first);
        sup.scan(Vec::new());
        assert!(sup.failed.is_empty());
        assert!(lock(&sup.readers).open.is_empty());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn supervisor() -> (Supervisor, Receiver<HotkeyEvent>) {
        let (tx, rx) = mpsc::channel();
        let bindings = Arc::new(RwLock::new(HotkeyBindings::default()));
        (Supervisor::new(tx, bindings), rx)
    }

    fn reader(sup: &mut Supervisor) -> Reader {
        sup.next_id += 1;
        Reader::new(
            sup.next_id,
            sup.tx.clone(),
            sup.bindings.clone(),
            sup.mods.clone(),
        )
    }

    fn key(key: KeyCode, value: i32) -> InputEvent {
        *evdev::KeyEvent::new(key, value)
    }

    fn syn(code: SynchronizationCode) -> InputEvent {
        *evdev::SynchronizationEvent::new(code, 0)
    }

    fn mods(ctrl: bool, alt: bool) -> HotkeyEvent {
        HotkeyEvent::Modifiers { ctrl, alt }
    }

    #[test]
    fn modifiers_merge_across_readers_and_publish_only_changes() {
        let (tx, rx) = mpsc::channel();
        let mut state = ModState::new(tx);
        state.set(1, L_CTRL).unwrap();
        state.set(2, 0).unwrap();
        state.set(2, R_ALT | L_SHIFT).unwrap();
        state.set(2, L_SHIFT).unwrap();
        state.set(2, 0).unwrap();
        state.set(1, 0).unwrap();
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                mods(true, false),
                mods(true, true),
                mods(true, false),
                mods(false, false)
            ]
        );
        assert_eq!(state.merged(), 0);
    }

    #[test]
    fn left_and_right_modifiers_are_tracked_separately() {
        let (mut sup, rx) = supervisor();
        let mut r = reader(&mut sup);
        let events = [
            key(KeyCode::KEY_LEFTCTRL, 1),
            key(KeyCode::KEY_RIGHTCTRL, 1),
            key(KeyCode::KEY_RIGHTCTRL, 0),
            key(KeyCode::KEY_C, 1),
            key(KeyCode::KEY_LEFTCTRL, 0),
        ];
        assert!(r.handle_batch(&events, || None).is_ok());
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                mods(true, false),
                HotkeyEvent::QuickCopy,
                mods(false, false)
            ]
        );
        assert_eq!(modifier_bit(KeyCode::KEY_RIGHTALT), R_ALT);
        assert_eq!(modifier_bit(KeyCode::KEY_C), 0);
    }

    #[test]
    fn hotkeys_match_modifiers_held_on_another_keyboard() {
        let (mut sup, rx) = supervisor();
        let mut a = reader(&mut sup);
        let mut b = reader(&mut sup);
        assert!(a
            .handle_batch(&[key(KeyCode::KEY_LEFTALT, 1)], || None)
            .is_ok());
        assert!(b.handle_batch(&[key(KeyCode::KEY_TAB, 1)], || None).is_ok());
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![mods(false, true), HotkeyEvent::Close]
        );
    }

    #[test]
    fn syn_dropped_resyncs_and_skips_until_report() {
        let (mut sup, rx) = supervisor();
        let mut r = reader(&mut sup);
        let ok = |res: Result<(), Stop>| assert!(res.is_ok());
        ok(r.handle_batch(
            &[
                key(KeyCode::KEY_LEFTCTRL, 1),
                syn(SynchronizationCode::SYN_REPORT),
            ],
            || None,
        ));
        ok(r.handle_batch(
            &[
                syn(SynchronizationCode::SYN_DROPPED),
                key(KeyCode::KEY_C, 1),
            ],
            || Some(0),
        ));
        ok(r.handle_batch(
            &[
                key(KeyCode::KEY_ESC, 1),
                syn(SynchronizationCode::SYN_REPORT),
                key(KeyCode::KEY_F5, 1),
            ],
            || None,
        ));
        ok(r.handle_batch(
            &[
                syn(SynchronizationCode::SYN_DROPPED),
                syn(SynchronizationCode::SYN_REPORT),
                key(KeyCode::KEY_F2, 1),
            ],
            || Some(R_CTRL),
        ));
        ok(r.handle_batch(&[key(KeyCode::KEY_F2, 1)], || None));
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![
                mods(true, false),
                mods(false, false),
                HotkeyEvent::Macro,
                mods(true, false)
            ]
        );
        assert_eq!(r.mask, R_CTRL);
    }

    #[test]
    fn resync_does_not_clear_modifiers_held_on_another_keyboard() {
        let (mut sup, rx) = supervisor();
        let mut a = reader(&mut sup);
        let mut b = reader(&mut sup);
        assert!(a
            .handle_batch(&[key(KeyCode::KEY_LEFTCTRL, 1)], || None)
            .is_ok());
        assert!(b
            .handle_batch(&[syn(SynchronizationCode::SYN_DROPPED)], || Some(0))
            .is_ok());
        assert!(b
            .handle_batch(
                &[syn(SynchronizationCode::SYN_REPORT), key(KeyCode::KEY_C, 1)],
                || None
            )
            .is_ok());
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![mods(true, false), HotkeyEvent::QuickCopy]
        );
    }

    #[test]
    fn exiting_reader_clears_its_modifiers_and_reports_exit() {
        let (mut sup, rx) = supervisor();
        let mut r = reader(&mut sup);
        let node = PathBuf::from("/dev/input/event99");
        lock(&sup.readers).open.insert(node.clone());
        assert!(r.set_mask(L_ALT).is_ok());
        drop(ReaderGuard {
            readers: sup.readers.clone(),
            mods: sup.mods.clone(),
            id: r.id,
            node: node.clone(),
            label: "kbd".into(),
            opened: Instant::now(),
            error: Some(io::Error::other("boom")),
        });
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![mods(false, true), mods(false, false)]
        );
        let readers = lock(&sup.readers);
        assert!(readers.open.is_empty());
        assert_eq!(readers.exits.len(), 1);
        assert!(readers.exits[0].early && readers.exits[0].node == node);
    }

    #[test]
    fn failures_back_off_exponentially_up_to_cap() {
        let (mut sup, _rx) = supervisor();
        let node = PathBuf::from("/dev/input/event99");
        let now = Instant::now();
        assert!(sup.fail(node.clone(), now));
        assert_eq!(sup.failed[&node].delay, BACKOFF_START);
        assert!(!sup.fail(node.clone(), now));
        assert_eq!(sup.failed[&node].delay, BACKOFF_START * 2);
        for _ in 0..20 {
            assert!(!sup.fail(node.clone(), now));
        }
        assert_eq!(
            sup.failed[&node],
            Backoff {
                retry_at: now + BACKOFF_MAX,
                delay: BACKOFF_MAX
            }
        );
    }

    #[test]
    fn early_read_failures_back_off_and_long_lived_exit_resets() {
        let (mut sup, _rx) = supervisor();
        let node = PathBuf::from("/dev/input/event99");
        let exit = |sup: &Supervisor, early: bool, error: Option<io::Error>| {
            lock(&sup.readers).exits.push(Exit {
                node: node.clone(),
                label: "kbd".into(),
                early,
                error,
            });
        };
        let now = Instant::now();
        exit(&sup, true, Some(io::Error::other("eio")));
        sup.reap(now);
        assert_eq!(sup.failed[&node].delay, BACKOFF_START);
        exit(&sup, true, Some(io::Error::other("eio")));
        sup.reap(now);
        assert_eq!(sup.failed[&node].delay, BACKOFF_START * 2);
        exit(&sup, false, Some(io::Error::other("enodev")));
        sup.reap(now);
        assert!(sup.failed.is_empty());
        exit(&sup, true, None);
        sup.reap(now);
        assert!(sup.failed.is_empty());
    }

    #[test]
    fn keyboard_caps_need_ctrl_and_all_letters() {
        assert!(caps_are_keyboard(
            "7 ff80000000000000 fcb0ffdf77cfffff fffffffffffffffe\n"
        ));
        assert!(!caps_are_keyboard("ffff0000 0 0 0 0"));
        assert!(!caps_are_keyboard("c00070000000"));
        assert!(!caps_are_keyboard("1 130ff38b17d000 10000002"));
        assert!(!caps_are_keyboard(""));
        assert!(!caps_are_keyboard("zz"));
    }

    #[test]
    fn permission_denied_is_detected_through_anyhow() {
        let denied =
            anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(is_permission_denied(&denied));
        let other = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert!(!is_permission_denied(&other));
        assert!(!is_permission_denied(&anyhow::anyhow!("nope")));
    }

    #[test]
    fn watch_hotkeys_succeeds_even_without_openable_keyboards() {
        let control = HotkeyControl::new(HotkeyBindings::default());
        assert!(watch_hotkeys(&control).is_ok());
    }
}
