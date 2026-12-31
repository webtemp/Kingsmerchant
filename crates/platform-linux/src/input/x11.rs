use std::collections::{HashMap, HashSet, VecDeque};
use std::io::PipeReader;
use std::os::fd::AsFd;
use std::sync::mpsc::{SendError, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use anyhow::Context;
use evdev::KeyCode;
use x11rb::connection::Connection;
use x11rb::errors::{ConnectionError, ReplyError};
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{
    Atom, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, KeyButMask, Window,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use super::{
    fire, lock, modifier_bit, wait_for, HotkeyBindings, HotkeyEvent, KeySource, ModState, Source,
    ALT, CTRL, HELD_RECHECK, L_ALT, SHIFT,
};
use crate::own_keys::{OwnKeys, SeenBy};

const KEYCODE_OFFSET: u8 = 8;
const ALT_RECHECK: Duration = Duration::from_millis(20);
const SETTLE: Duration = Duration::from_millis(50);
const SAME_MOMENT: Duration = Duration::from_millis(8);
const SWITCHER_OPEN: Duration = Duration::from_millis(30);
const SAME_PRESS: u32 = 250;

pub(crate) fn keycode(key: KeyCode) -> u8 {
    key.code() as u8 + KEYCODE_OFFSET
}

fn key_of(keycode: u8) -> KeyCode {
    KeyCode::new(u16::from(keycode.saturating_sub(KEYCODE_OFFSET)))
}

pub(super) enum End {
    Changed,
    Closed,
    Lost(anyhow::Error),
}

impl From<SendError<HotkeyEvent>> for End {
    fn from(_: SendError<HotkeyEvent>) -> Self {
        End::Closed
    }
}

impl From<ConnectionError> for End {
    fn from(err: ConnectionError) -> Self {
        End::Lost(err.into())
    }
}

impl From<ReplyError> for End {
    fn from(err: ReplyError) -> Self {
        End::Lost(err.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Key(KeyCode, bool, u32),
    Focus,
}

pub(super) enum OwnWindow {
    Entered(HashSet<KeyCode>),
    Left { shown: bool },
    Key(KeyCode, bool, u32),
    Recorded(KeyCode, u32),
    Modifiers(u8),
}

struct Down {
    keys: HashSet<KeyCode>,
    modifiers: u8,
}

pub(super) struct Listener {
    conn: RustConnection,
    root: Window,
    active_window: Atom,
}

impl Listener {
    pub(super) fn connect(display: Option<&str>) -> anyhow::Result<Self> {
        let (conn, screen) = crate::x11::connect(display)?;
        let root = conn.setup().roots[screen].root;
        select_raw_keys(&conn, root, true)?;
        let active_window = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
            .reply()?
            .atom;
        let watch_root = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        conn.change_window_attributes(root, &watch_root)?.check()?;
        Ok(Listener {
            conn,
            root,
            active_window,
        })
    }

    pub(super) fn run(&self, keys: &mut Keys, woken: &PipeReader, source: &Mutex<Source>) -> End {
        match self.pump(keys, woken, source) {
            Ok(()) => End::Changed,
            Err(end) => end,
        }
    }

    fn pump(&self, keys: &mut Keys, woken: &PipeReader, source: &Mutex<Source>) -> Result<(), End> {
        let mut later = VecDeque::new();
        keys.recheck(Instant::now(), || self.down(&mut later))?;
        loop {
            self.fetch(&mut later)?;
            while let Some(seen) = later.pop_front() {
                keys.handle(seen, Instant::now(), || self.down(&mut later))?;
            }
            let now = Instant::now();
            let left = keys
                .recheck_at()
                .map(|at| at.saturating_duration_since(now));
            if left == Some(Duration::ZERO) {
                keys.recheck(now, || self.down(&mut later))?;
            } else if wait_for(woken, Some(self.conn.stream().as_fd()), left) {
                let events = {
                    let mut source = lock(source);
                    if source.wanted != KeySource::X11 {
                        return Ok(());
                    }
                    source.own_window.as_mut().map(std::mem::take)
                };
                for event in events.unwrap_or_default() {
                    keys.own_window(event, Instant::now())?;
                }
            }
        }
    }

    fn fetch(&self, later: &mut VecDeque<Seen>) -> Result<(), ConnectionError> {
        while let Some(event) = self.conn.poll_for_event()? {
            later.extend(match event {
                Event::XinputRawKeyPress(e) => {
                    Some(Seen::Key(key_of(e.detail as u8), true, e.time))
                }
                Event::XinputRawKeyRelease(e) => {
                    Some(Seen::Key(key_of(e.detail as u8), false, e.time))
                }
                Event::PropertyNotify(e) if e.atom == self.active_window => Some(Seen::Focus),
                _ => None,
            });
        }
        Ok(())
    }

    // Keys that go up or down with a focus change send no event, so ask for them.
    fn down(&self, later: &mut VecDeque<Seen>) -> Result<Down, End> {
        let (map, pointer) = (
            self.conn.query_keymap()?,
            self.conn.query_pointer(self.root)?,
        );
        let map = map.reply()?.keys;
        let mask = pointer.reply()?.mask;
        self.fetch(later)?;
        let modifiers = [
            (KeyButMask::CONTROL, CTRL),
            (KeyButMask::MOD1, ALT),
            (KeyButMask::SHIFT, SHIFT),
        ];
        Ok(Down {
            keys: down_before(&map, later),
            modifiers: modifiers
                .into_iter()
                .filter(|(x11, _)| mask.contains(*x11))
                .fold(0, |all, (_, bits)| all | bits),
        })
    }
}

// The key map runs ahead of the events, so what is still to come is undone.
fn down_before(map: &[u8; 32], later: &VecDeque<Seen>) -> HashSet<KeyCode> {
    let mut down: HashSet<KeyCode> = (KEYCODE_OFFSET..=u8::MAX)
        .filter(|code| map[usize::from(code / 8)] >> (code % 8) & 1 == 1)
        .map(key_of)
        .collect();
    for seen in later.iter().rev() {
        match seen {
            Seen::Key(key, true, _) => {
                down.remove(key);
            }
            Seen::Key(key, false, _) => {
                down.insert(*key);
            }
            Seen::Focus => {}
        }
    }
    down
}

pub(crate) fn select_raw_keys(
    conn: &RustConnection,
    root: u32,
    select: bool,
) -> anyhow::Result<()> {
    // Before 2.1, raw events stop while a program such as a game grabs the keyboard.
    let version = conn
        .xinput_xi_query_version(2, 2)
        .context("XInput2")?
        .reply()
        .context("XInput2")?;
    anyhow::ensure!(
        (version.major_version, version.minor_version) >= (2, 1),
        "XInput {}.{} is too old",
        version.major_version,
        version.minor_version
    );
    let mask = if select {
        XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE
    } else {
        XIEventMask::from(0u32)
    };
    let events = xinput::EventMask {
        deviceid: xinput::Device::ALL_MASTER.into(),
        mask: vec![mask],
    };
    conn.xinput_xi_select_events(root, &[events])?.check()?;
    Ok(())
}

pub(super) struct Keys {
    tx: Sender<HotkeyEvent>,
    bindings: Arc<RwLock<HotkeyBindings>>,
    own: &'static OwnKeys,
    mods: ModState,
    held: HashSet<KeyCode>,
    own_window: HashSet<KeyCode>,
    typing: HashSet<KeyCode>,
    // Modifiers our typing released for the game while the user still holds them.
    borrowed: HashSet<KeyCode>,
    pressed: [HashMap<KeyCode, u32>; 2],
    checked: Instant,
    focus_changed: Option<Instant>,
    alt_lost: Option<Instant>,
}

impl Keys {
    pub(super) fn new(
        tx: Sender<HotkeyEvent>,
        bindings: Arc<RwLock<HotkeyBindings>>,
        own: &'static OwnKeys,
    ) -> Self {
        Keys {
            mods: ModState::new(tx.clone()),
            tx,
            bindings,
            own,
            held: HashSet::new(),
            own_window: HashSet::new(),
            typing: HashSet::new(),
            borrowed: HashSet::new(),
            pressed: Default::default(),
            checked: Instant::now(),
            focus_changed: None,
            alt_lost: None,
        }
    }

    pub(super) fn release_all(&mut self) -> Result<(), SendError<HotkeyEvent>> {
        self.held.clear();
        self.own_window.clear();
        self.borrowed.clear();
        self.alt_lost = None;
        self.publish()
    }

    fn modifiers(&self) -> u8 {
        modifier_mask(&self.held) | modifier_mask(&self.own_window) | modifier_mask(&self.borrowed)
    }

    fn publish(&mut self) -> Result<(), SendError<HotkeyEvent>> {
        self.own
            .set_held_modifiers(modifier_mask(&self.held) | modifier_mask(&self.own_window));
        let kept = if self.alt_lost.is_some() { L_ALT } else { 0 };
        self.mods.set(0, self.modifiers() | kept)
    }

    fn handle(
        &mut self,
        seen: Seen,
        now: Instant,
        down: impl FnOnce() -> Result<Down, End>,
    ) -> Result<(), End> {
        match seen {
            Seen::Focus => self.focus(now, down),
            Seen::Key(key, pressed, _) if self.own.take(SeenBy::X11, (key, pressed), now) => {
                if pressed {
                    self.typing.insert(key);
                } else if !self.typing.remove(&key) && self.held.remove(&key) {
                    if modifier_bit(key) != 0 {
                        self.borrowed.insert(key);
                    }
                    self.publish()?;
                }
                Ok(())
            }
            Seen::Key(key, true, time) => self.press(key, time, now, down),
            Seen::Key(key, false, _) => {
                self.held.remove(&key);
                self.borrowed.remove(&key);
                Ok(self.publish()?)
            }
        }
    }

    fn press(
        &mut self,
        key: KeyCode,
        time: u32,
        now: Instant,
        down: impl FnOnce() -> Result<Down, End>,
    ) -> Result<(), End> {
        self.typing.remove(&key);
        self.borrowed.remove(&key);
        let repeated = !self.held.insert(key);
        if modifier_bit(key) == 0 && !repeated {
            self.sync(&down()?, now)?;
            self.held.insert(key);
            self.fire_once(SeenBy::X11, key, time)?;
        }
        Ok(self.publish()?)
    }

    // The same press reaches X11 and our window at slightly different times, in any order.
    fn fire_once(
        &mut self,
        seen_by: SeenBy,
        key: KeyCode,
        time: u32,
    ) -> Result<(), SendError<HotkeyEvent>> {
        let other = match seen_by {
            SeenBy::X11 => SeenBy::OwnWindow,
            SeenBy::OwnWindow => SeenBy::X11,
        };
        let twin = self.pressed[other as usize].get(&key);
        if twin.is_some_and(|at| (time.wrapping_sub(*at) as i32).unsigned_abs() < SAME_PRESS) {
            return Ok(());
        }
        self.pressed[seen_by as usize].insert(key, time);
        fire(&self.tx, &self.bindings, key, self.modifiers())
    }

    fn own_window(&mut self, event: OwnWindow, now: Instant) -> Result<(), SendError<HotkeyEvent>> {
        match event {
            OwnWindow::Entered(held) => {
                self.own.forget(SeenBy::OwnWindow);
                self.own_window = held;
            }
            OwnWindow::Left { shown } => {
                let had_alt = modifier_mask(&self.own_window) & ALT != 0;
                if shown && had_alt && self.focus_changed.is_none() {
                    self.alt_lost = Some(now);
                }
                self.own_window.clear();
            }
            OwnWindow::Key(key, pressed, _)
                if self.own.take(SeenBy::OwnWindow, (key, pressed), now) =>
            {
                if !pressed && self.own_window.remove(&key) && modifier_bit(key) != 0 {
                    self.borrowed.insert(key);
                }
            }
            OwnWindow::Key(key, true, time) => {
                self.borrowed.remove(&key);
                if self.own_window.insert(key) && modifier_bit(key) == 0 {
                    self.fire_once(SeenBy::OwnWindow, key, time)?;
                }
            }
            OwnWindow::Key(key, false, _) => {
                self.own_window.remove(&key);
                self.borrowed.remove(&key);
            }
            OwnWindow::Recorded(key, time) => {
                self.own_window.insert(key);
                self.pressed[SeenBy::OwnWindow as usize].insert(key, time);
            }
            OwnWindow::Modifiers(down) => {
                self.borrowed.retain(|key| down & modifier_bit(*key) != 0);
            }
        }
        self.publish()
    }

    // KWin's window switcher hides the Tab: Alt goes up unannounced, before the focus changes.
    fn focus(&mut self, now: Instant, down: impl FnOnce() -> Result<Down, End>) -> Result<(), End> {
        if self.alt_lost.is_some_and(|at| now - at >= SAME_MOMENT) {
            self.tx.send(HotkeyEvent::Close)?;
        }
        self.alt_lost = None;
        self.focus_changed = Some(now);
        self.sync(&down()?, now)
    }

    fn recheck_at(&self) -> Option<Instant> {
        let after = if self.alt_lost.is_some() || modifier_mask(&self.held) & ALT != 0 {
            ALT_RECHECK
        } else if self.focus_changed.is_some() || !self.borrowed.is_empty() {
            SETTLE
        } else if !self.held.is_empty() {
            HELD_RECHECK
        } else {
            return None;
        };
        Some(self.checked + after)
    }

    fn recheck(
        &mut self,
        now: Instant,
        down: impl FnOnce() -> Result<Down, End>,
    ) -> Result<(), End> {
        self.sync(&down()?, now)?;
        if self.alt_lost.is_some_and(|at| now - at >= SWITCHER_OPEN) {
            self.tx.send(HotkeyEvent::Close)?;
            self.alt_lost = None;
            self.publish()?;
        }
        if self.focus_changed.is_some_and(|at| now - at >= SETTLE) {
            self.focus_changed = None;
        }
        Ok(())
    }

    fn sync(&mut self, down: &Down, now: Instant) -> Result<(), End> {
        self.checked = now;
        let had_alt = modifier_mask(&self.held) & ALT != 0;
        self.typing.retain(|key| down.keys.contains(key));
        self.held = down.keys.difference(&self.typing).copied().collect();
        self.borrowed
            .retain(|key| !self.held.contains(key) && down.modifiers & modifier_bit(*key) != 0);
        let has_alt = modifier_mask(&self.held) & ALT != 0;
        if has_alt && !had_alt {
            self.alt_lost = None;
        } else if had_alt && !has_alt && self.focus_changed.is_none() {
            self.alt_lost = Some(now);
        }
        Ok(self.publish()?)
    }
}

fn modifier_mask(keys: &HashSet<KeyCode>) -> u8 {
    keys.iter().fold(0, |mask, key| mask | modifier_bit(*key))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use super::*;
    use crate::own_keys::Stroke;

    const L_CTRL: KeyCode = KeyCode::KEY_LEFTCTRL;
    const R_CTRL: KeyCode = KeyCode::KEY_RIGHTCTRL;
    const ALT: KeyCode = KeyCode::KEY_LEFTALT;
    const TAB: KeyCode = KeyCode::KEY_TAB;
    const ESC: KeyCode = KeyCode::KEY_ESC;
    const F5: KeyCode = KeyCode::KEY_F5;
    const C: KeyCode = KeyCode::KEY_C;
    const D: KeyCode = KeyCode::KEY_D;

    struct Desk {
        keys: Keys,
        rx: Receiver<HotkeyEvent>,
        x: HashSet<KeyCode>,
        modifiers: u8,
        now: Instant,
        time: u32,
    }

    impl Desk {
        fn new(bindings: HotkeyBindings) -> Self {
            let (tx, rx) = mpsc::channel();
            let own = Box::leak(Box::new(OwnKeys::new()));
            Desk {
                keys: Keys::new(tx, Arc::new(RwLock::new(bindings)), own),
                rx,
                x: HashSet::new(),
                modifiers: 0,
                now: Instant::now(),
                time: u32::MAX - 100,
            }
        }

        fn stroke(&mut self, (key, pressed): Stroke) {
            if pressed {
                self.x.insert(key);
            } else {
                self.x.remove(&key);
            }
            self.see(Seen::Key(key, pressed, self.time));
        }

        fn down(&self) -> Down {
            Down {
                keys: self.x.clone(),
                modifiers: self.modifiers,
            }
        }

        fn see(&mut self, seen: Seen) {
            let down = self.down();
            assert!(self.keys.handle(seen, self.now, || Ok(down)).is_ok());
        }

        fn own_window(&mut self, event: OwnWindow) {
            assert!(self.keys.own_window(event, self.now).is_ok());
        }

        fn enter(&mut self, held: &[KeyCode]) {
            self.own_window(OwnWindow::Entered(held.iter().copied().collect()));
        }

        fn in_window(&mut self, strokes: &[Stroke]) {
            for (key, pressed) in strokes {
                self.own_window(OwnWindow::Key(*key, *pressed, self.time));
            }
        }

        fn press(&mut self, keys: &[KeyCode]) {
            for key in keys {
                self.stroke((*key, true));
            }
        }

        fn release(&mut self, keys: &[KeyCode]) {
            for key in keys {
                self.stroke((*key, false));
            }
        }

        fn pass(&mut self, time: Duration) {
            let end = self.now + time;
            self.time = self.time.wrapping_add(time.as_millis() as u32);
            while let Some(at) = self.keys.recheck_at().filter(|at| *at <= end) {
                self.now = self.now.max(at);
                let down = self.down();
                assert!(self.keys.recheck(self.now, || Ok(down)).is_ok());
            }
            self.now = end;
        }

        fn events(&self) -> Vec<HotkeyEvent> {
            self.rx.try_iter().collect()
        }
    }

    fn desk() -> Desk {
        Desk::new(HotkeyBindings::default())
    }

    fn mods(ctrl: bool, alt: bool) -> HotkeyEvent {
        HotkeyEvent::Modifiers { ctrl, alt }
    }

    fn millis(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn keycodes_are_physical_keys() {
        assert_eq!(key_of(54), C);
        assert_eq!(key_of(9), ESC);
        assert_eq!(key_of(71), F5);
        assert_eq!(key_of(3), KeyCode::KEY_RESERVED);
        assert_eq!(keycode(R_CTRL), 105);
    }

    #[test]
    fn default_hotkeys_fire_with_either_modifier_key() {
        for ctrl in [L_CTRL, R_CTRL] {
            let mut desk = desk();
            desk.press(&[ctrl, C]);
            desk.release(&[C, ctrl]);
            desk.press(&[F5]);
            desk.release(&[F5]);
            desk.press(&[KeyCode::KEY_F2]);
            desk.release(&[KeyCode::KEY_F2]);
            desk.press(&[ESC]);
            assert_eq!(
                desk.events(),
                [
                    mods(true, false),
                    HotkeyEvent::QuickCopy,
                    mods(false, false),
                    HotkeyEvent::Macro,
                    HotkeyEvent::Macro2,
                    HotkeyEvent::Close
                ]
            );
        }
    }

    #[test]
    fn a_rebound_hotkey_replaces_the_old_one() {
        let bindings = HotkeyBindings::from_strings("Alt+Q", "F8", "F9", "Escape", "Ctrl+Alt+S");
        let mut desk = Desk::new(bindings);
        desk.press(&[KeyCode::KEY_RIGHTALT, KeyCode::KEY_Q]);
        desk.release(&[KeyCode::KEY_Q, KeyCode::KEY_RIGHTALT]);
        desk.press(&[L_CTRL, C]);
        assert_eq!(
            desk.events(),
            [
                mods(false, true),
                HotkeyEvent::QuickCopy,
                mods(false, false),
                mods(true, false)
            ]
        );
    }

    #[test]
    fn a_held_key_fires_once() {
        let mut desk = desk();
        for _ in 0..5 {
            desk.stroke((F5, true));
        }
        assert_eq!(desk.events(), [HotkeyEvent::Macro]);
        desk.release(&[F5]);
        desk.press(&[F5]);
        assert_eq!(desk.events(), [HotkeyEvent::Macro]);
    }

    #[test]
    fn a_key_released_out_of_sight_can_fire_again() {
        let mut desk = desk();
        desk.press(&[F5]);
        desk.x.clear();
        desk.pass(HELD_RECHECK);
        desk.press(&[F5]);
        desk.x.clear();
        desk.see(Seen::Focus);
        desk.press(&[F5]);
        assert_eq!(desk.events(), [HotkeyEvent::Macro; 3]);
    }

    #[test]
    fn a_modifier_released_out_of_sight_does_not_stick() {
        let mut desk = desk();
        desk.press(&[L_CTRL]);
        desk.x.clear();
        desk.press(&[F5]);
        assert_eq!(
            desk.events(),
            [mods(true, false), mods(false, false), HotkeyEvent::Macro]
        );
        desk.release(&[F5]);
        desk.press(&[L_CTRL]);
        desk.x.clear();
        desk.pass(HELD_RECHECK);
        assert_eq!(desk.events(), [mods(true, false), mods(false, false)]);
        assert_eq!(desk.keys.recheck_at(), None);
    }

    #[test]
    fn a_modifier_held_while_the_game_gets_the_focus_counts() {
        let mut desk = desk();
        desk.x.insert(L_CTRL);
        desk.press(&[C]);
        assert_eq!(desk.events(), [mods(true, false), HotkeyEvent::QuickCopy]);

        // KWin takes the key away from the old window and gives it to the new one.
        desk.see(Seen::Focus);
        desk.see(Seen::Key(L_CTRL, false, 0));
        desk.pass(SETTLE);
        assert_eq!(desk.events(), [mods(false, false), mods(true, false)]);
    }

    #[test]
    fn a_fast_tap_counts_although_the_key_map_is_already_empty() {
        let later = VecDeque::from([Seen::Key(C, false, 0), Seen::Key(L_CTRL, false, 0)]);
        let down = down_before(&[0; 32], &later);
        assert_eq!(down, HashSet::from([C, L_CTRL]));

        let mut map = [0; 32];
        map[usize::from(keycode(L_CTRL) / 8)] = 1 << (keycode(L_CTRL) % 8);
        assert_eq!(down_before(&map, &VecDeque::new()), HashSet::from([L_CTRL]));
        let later = VecDeque::from([
            Seen::Key(L_CTRL, true, 0),
            Seen::Key(L_CTRL, false, 0),
            Seen::Key(L_CTRL, true, 0),
        ]);
        assert_eq!(down_before(&map, &later), HashSet::new());
    }

    #[test]
    fn alt_tab_closes_when_the_game_sees_the_tab() {
        let mut desk = desk();
        desk.press(&[ALT, TAB]);
        desk.release(&[TAB, ALT]);
        assert_eq!(
            desk.events(),
            [mods(false, true), HotkeyEvent::Close, mods(false, false)]
        );
    }

    #[test]
    fn alt_tab_closes_when_the_window_switcher_keeps_the_tab() {
        let mut desk = desk();
        desk.press(&[ALT]);
        desk.pass(millis(200));
        desk.x.clear();
        desk.pass(millis(60));
        let closed = [mods(false, true), HotkeyEvent::Close, mods(false, false)];
        assert_eq!(desk.events(), closed);
        desk.pass(millis(300));
        desk.see(Seen::Focus);
        desk.pass(SETTLE);
        assert_eq!(desk.events(), []);

        desk.press(&[ALT]);
        desk.x.clear();
        desk.pass(millis(35));
        desk.see(Seen::Focus);
        assert_eq!(desk.events(), closed, "a quick Alt+Tab");
    }

    #[test]
    fn clicking_another_window_with_alt_held_does_not_close() {
        for skew in [None, Some(false), Some(true)] {
            let mut desk = desk();
            desk.press(&[ALT]);
            desk.pass(millis(105));
            match skew {
                None => {
                    desk.x.clear();
                    desk.see(Seen::Focus);
                }
                Some(true) => {
                    desk.see(Seen::Focus);
                    desk.now += millis(5);
                    desk.x.clear();
                }
                Some(false) => {
                    desk.x.clear();
                    desk.now += millis(15);
                    let down = desk.down();
                    assert!(desk.keys.recheck(desk.now, || Ok(down)).is_ok());
                    desk.now += millis(3);
                    desk.see(Seen::Focus);
                }
            }
            desk.pass(millis(500));
            assert_eq!(
                desk.events(),
                [mods(false, true), mods(false, false)],
                "{skew:?}"
            );
        }
    }

    #[test]
    fn our_own_typing_is_ignored() {
        let bindings = HotkeyBindings::from_strings("Ctrl+D", "Enter", "Ctrl+V", "C", "Ctrl+C");
        let mut desk = Desk::new(bindings);
        let typed = [
            (KeyCode::KEY_ENTER, true),
            (KeyCode::KEY_ENTER, false),
            (L_CTRL, true),
            (KeyCode::KEY_V, true),
            (KeyCode::KEY_V, false),
            (C, true),
            (C, false),
            (L_CTRL, false),
        ];
        desk.keys.own.expect(&typed, desk.now);
        for stroke in typed {
            desk.stroke(stroke);
            desk.pass(millis(1));
        }
        assert_eq!(desk.events(), []);
        desk.press(&[KeyCode::KEY_ENTER]);
        assert_eq!(desk.events(), [HotkeyEvent::Macro]);
    }

    #[test]
    fn a_real_key_pressed_while_we_type_still_counts() {
        let mut desk = desk();
        let typed = [(L_CTRL, true), (C, true), (C, false), (L_CTRL, false)];
        desk.keys.own.expect(&typed, desk.now);
        desk.stroke(typed[0]);
        desk.press(&[F5]);
        desk.stroke(typed[1]);
        desk.press(&[ESC]);
        desk.stroke(typed[2]);
        desk.stroke(typed[3]);
        desk.release(&[F5, ESC]);
        assert_eq!(desk.events(), [HotkeyEvent::Macro, HotkeyEvent::Close]);
    }

    #[test]
    fn a_held_ctrl_survives_our_own_ctrl() {
        let bindings = HotkeyBindings::from_strings("Ctrl+D", "F5", "F2", "Escape", "Ctrl+Alt+S");
        let mut desk = Desk::new(bindings);
        for _ in 0..2 {
            desk.press(&[L_CTRL, D]);
            let ctrl = desk.keys.own.free_ctrl();
            assert_eq!(ctrl, R_CTRL);
            let typed = [(ctrl, true), (C, true), (C, false), (ctrl, false)];
            desk.keys.own.expect(&typed, desk.now);
            for stroke in typed {
                desk.stroke(stroke);
            }
            desk.release(&[D]);
            desk.press(&[D]);
            desk.release(&[D, L_CTRL]);
            assert_eq!(
                desk.events(),
                [
                    mods(true, false),
                    HotkeyEvent::QuickCopy,
                    HotkeyEvent::QuickCopy,
                    mods(false, false)
                ]
            );
        }
        assert_eq!(desk.keys.own.free_ctrl(), L_CTRL);
    }

    #[test]
    fn a_lost_connection_releases_everything() {
        let mut desk = desk();
        desk.press(&[L_CTRL, ALT]);
        desk.events();
        assert!(desk.keys.release_all().is_ok());
        assert_eq!(desk.events(), [mods(false, false)]);
        assert_eq!(desk.keys.own.free_ctrl(), L_CTRL);
    }

    #[test]
    fn close_works_in_our_own_window_when_x11_sees_nothing() {
        for close in ["Space", "Q", "Escape"] {
            let bindings = HotkeyBindings::from_strings("Ctrl+C", "F5", "F2", close, "Ctrl+Alt+S");
            let key = bindings.close.key;
            let mut desk = Desk::new(bindings);
            desk.enter(&[]);
            for _ in 0..2 {
                desk.in_window(&[(key, true), (key, false)]);
                assert_eq!(desk.events(), [HotkeyEvent::Close], "{close}");
                desk.pass(millis(100));
            }
        }
    }

    #[test]
    fn our_own_window_matches_modifiers_exactly() {
        let bindings = HotkeyBindings::from_strings("Ctrl+C", "F5", "F2", "Q", "Ctrl+Alt+S");
        let mut desk = Desk::new(bindings);
        desk.enter(&[KeyCode::KEY_LEFTSHIFT]);
        desk.in_window(&[(KeyCode::KEY_Q, true), (KeyCode::KEY_Q, false)]);
        assert_eq!(desk.events(), []);
        desk.in_window(&[(KeyCode::KEY_LEFTSHIFT, false), (KeyCode::KEY_Q, true)]);
        assert_eq!(desk.events(), [HotkeyEvent::Close]);
        desk.in_window(&[(R_CTRL, true), (ALT, true), (KeyCode::KEY_S, true)]);
        assert_eq!(
            desk.events(),
            [
                mods(true, false),
                mods(true, true),
                HotkeyEvent::OpenSettings
            ]
        );
        desk.own_window(OwnWindow::Left { shown: false });
        assert_eq!(desk.events(), [mods(false, false)]);
        desk.pass(HELD_RECHECK);
        assert_eq!(desk.events(), [], "we hid the window ourselves");
    }

    #[test]
    fn one_press_seen_by_x11_and_our_window_fires_once() {
        for (x11_first, late) in [(true, 3), (false, 3), (true, 120), (false, 120)] {
            let mut desk = desk();
            desk.enter(&[]);
            for _ in 0..2 {
                let time = desk.time;
                let in_x11 = |desk: &mut Desk| {
                    desk.time = time.wrapping_add(late);
                    desk.press(&[ESC]);
                    desk.release(&[ESC]);
                };
                let in_window = |desk: &mut Desk| {
                    desk.time = time;
                    desk.in_window(&[(ESC, true), (ESC, false)]);
                };
                if x11_first {
                    in_x11(&mut desk);
                    in_window(&mut desk);
                } else {
                    in_window(&mut desk);
                    in_x11(&mut desk);
                }
                assert_eq!(desk.events(), [HotkeyEvent::Close], "{x11_first} {late}");
                desk.pass(millis(400));
            }
        }
    }

    #[test]
    fn the_press_that_records_a_hotkey_does_not_fire_it() {
        for x11_first in [false, true] {
            let mut desk = desk();
            let q = HotkeyBindings::from_strings("Ctrl+C", "F5", "F2", "Q", "Ctrl+Alt+S");
            desk.enter(&[]);
            if x11_first {
                desk.press(&[KeyCode::KEY_Q]);
            }
            *desk.keys.bindings.write().unwrap() = q;
            desk.own_window(OwnWindow::Recorded(KeyCode::KEY_Q, desk.time));
            if !x11_first {
                desk.press(&[KeyCode::KEY_Q]);
            }
            desk.release(&[KeyCode::KEY_Q]);
            desk.in_window(&[(KeyCode::KEY_Q, false)]);
            assert_eq!(desk.events(), [], "{x11_first}");
            desk.pass(millis(400));
            desk.in_window(&[(KeyCode::KEY_Q, true)]);
            assert_eq!(desk.events(), [HotkeyEvent::Close], "{x11_first}");
        }
    }

    #[test]
    fn quick_taps_seen_twice_each_fire_once() {
        let mut desk = desk();
        desk.enter(&[]);
        for _ in 0..3 {
            desk.in_window(&[(ESC, true), (ESC, false)]);
            desk.time = desk.time.wrapping_add(4);
            desk.press(&[ESC]);
            desk.release(&[ESC]);
            desk.pass(millis(80));
        }
        assert_eq!(desk.events(), [HotkeyEvent::Close; 3]);
    }

    #[test]
    fn alt_tab_away_from_our_window_closes() {
        for x11_sees_alt in [false, true] {
            let mut desk = desk();
            desk.enter(&[]);
            desk.in_window(&[(ALT, true)]);
            if x11_sees_alt {
                desk.press(&[ALT]);
            }
            desk.pass(millis(200));
            desk.own_window(OwnWindow::Left { shown: true });
            desk.pass(millis(60));
            assert_eq!(
                desk.events()[..2],
                [mods(false, true), HotkeyEvent::Close],
                "{x11_sees_alt}"
            );
            desk.release(&[ALT]);
            desk.pass(millis(500));
            assert!(!desk.events().contains(&HotkeyEvent::Close));
        }

        let mut desk = desk();
        desk.enter(&[ALT]);
        desk.own_window(OwnWindow::Left { shown: true });
        desk.now += millis(2);
        desk.see(Seen::Focus);
        desk.pass(millis(500));
        assert_eq!(
            desk.events(),
            [mods(false, true), mods(false, false)],
            "a click on the game"
        );
    }

    #[test]
    fn typing_in_our_own_window_is_ignored() {
        let bindings = HotkeyBindings::from_strings("Ctrl+D", "F5", "F2", "Enter", "Ctrl+Alt+S");
        let mut desk = Desk::new(bindings);
        desk.enter(&[]);
        let typed = [(KeyCode::KEY_ENTER, true), (KeyCode::KEY_ENTER, false)];
        desk.keys.own.expect(&typed, desk.now);
        desk.in_window(&typed);
        assert_eq!(desk.events(), []);
        desk.in_window(&typed);
        assert_eq!(desk.events(), [HotkeyEvent::Close]);
    }

    #[test]
    fn ctrl_held_through_a_chat_message_still_counts() {
        for ctrl in [L_CTRL, R_CTRL] {
            let mut desk = desk();
            desk.modifiers = super::CTRL;
            desk.press(&[ctrl]);
            assert_eq!(desk.keys.own.held_modifiers().collect::<Vec<_>>(), [ctrl]);
            let typed = [
                (ctrl, true),
                (ctrl, false),
                (L_CTRL, true),
                (KeyCode::KEY_V, true),
                (KeyCode::KEY_V, false),
                (L_CTRL, false),
            ];
            desk.keys.own.expect(&typed, desk.now);
            // KWin drops the press of a key that is down already.
            for stroke in &typed[1..] {
                desk.stroke(*stroke);
            }
            assert_eq!(desk.keys.own.held_modifiers().count(), 0);
            desk.pass(millis(300));
            assert_eq!(desk.events(), [mods(true, false)]);
            desk.press(&[C]);
            desk.release(&[C]);
            assert_eq!(desk.events(), [HotkeyEvent::QuickCopy]);

            // KWin reports no second release of the key, only the modifiers.
            desk.modifiers = 0;
            desk.pass(millis(60));
            assert_eq!(desk.events(), [mods(false, false)]);
            assert_eq!(desk.keys.recheck_at(), None);
            desk.press(&[C]);
            assert_eq!(desk.events(), []);
        }
    }

    #[test]
    fn ctrl_let_go_in_our_window_after_a_chat_message_does_not_block_close() {
        let mut desk = desk();
        desk.modifiers = super::CTRL;
        desk.press(&[L_CTRL]);
        desk.keys.own.expect(&[(L_CTRL, false)], desk.now);
        desk.stroke((L_CTRL, false));
        desk.enter(&[]);
        desk.own_window(OwnWindow::Modifiers(super::CTRL));
        desk.pass(millis(200));
        assert_eq!(desk.events(), [mods(true, false)]);
        // X11 is not told about modifiers while our window has the keyboard.
        desk.own_window(OwnWindow::Modifiers(0));
        desk.in_window(&[(ESC, true)]);
        assert_eq!(desk.events(), [mods(false, false), HotkeyEvent::Close]);
    }

    #[test]
    fn alt_held_through_a_chat_message_is_no_alt_tab() {
        let mut desk = desk();
        desk.modifiers = super::ALT;
        desk.press(&[ALT]);
        let typed = [(ALT, true), (ALT, false)];
        desk.keys.own.expect(&typed, desk.now);
        desk.stroke(typed[1]);
        desk.pass(millis(300));
        desk.modifiers = 0;
        desk.pass(millis(300));
        assert_eq!(desk.events(), [mods(false, true), mods(false, false)]);
    }
}
