use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use evdev::KeyCode;

use crate::input::{modifier_bit, MODIFIER_KEYS};

const ECHO_WAIT: Duration = Duration::from_secs(1);

pub(crate) static OWN_KEYS: OwnKeys = OwnKeys::new();

pub(crate) type Stroke = (KeyCode, bool);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SeenBy {
    X11,
    OwnWindow,
}

pub(crate) struct OwnKeys {
    expected: Mutex<[VecDeque<(Stroke, Instant)>; 2]>,
    held_modifiers: AtomicU8,
}

impl OwnKeys {
    pub(crate) const fn new() -> Self {
        OwnKeys {
            expected: Mutex::new([VecDeque::new(), VecDeque::new()]),
            held_modifiers: AtomicU8::new(0),
        }
    }

    pub(crate) fn expect(&self, strokes: &[Stroke], now: Instant) {
        let mut expected = self.expected.lock().unwrap_or_else(PoisonError::into_inner);
        for echoes in expected.iter_mut() {
            echoes.retain(|(_, until)| *until > now);
            echoes.extend(strokes.iter().map(|stroke| (*stroke, now + ECHO_WAIT)));
        }
    }

    pub(crate) fn take(&self, seen_by: SeenBy, stroke: Stroke, now: Instant) -> bool {
        let mut expected = self.expected.lock().unwrap_or_else(PoisonError::into_inner);
        let echoes = &mut expected[seen_by as usize];
        echoes.retain(|(_, until)| *until > now);
        let Some(at) = echoes.iter().position(|(s, _)| *s == stroke) else {
            return false;
        };
        // KWin drops strokes that change nothing, so the ones before a match never arrive.
        echoes.drain(..=at);
        true
    }

    pub(crate) fn forget(&self, seen_by: SeenBy) {
        let mut expected = self.expected.lock().unwrap_or_else(PoisonError::into_inner);
        expected[seen_by as usize].clear();
    }

    pub(crate) fn set_held_modifiers(&self, held: u8) {
        self.held_modifiers.store(held, Ordering::Relaxed);
    }

    pub(crate) fn held_modifiers(&self) -> impl Iterator<Item = KeyCode> {
        let held = self.held_modifiers.load(Ordering::Relaxed);
        MODIFIER_KEYS
            .into_iter()
            .filter_map(move |(key, bit)| (held & bit != 0).then_some(key))
    }

    // Releasing the Ctrl the user holds would release it for the game and for us too.
    pub(crate) fn free_ctrl(&self) -> KeyCode {
        let held = self.held_modifiers.load(Ordering::Relaxed);
        if held & modifier_bit(KeyCode::KEY_LEFTCTRL) == 0 {
            KeyCode::KEY_LEFTCTRL
        } else {
            KeyCode::KEY_RIGHTCTRL
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SeenBy::{OwnWindow, X11};
    use super::*;

    const ENTER: KeyCode = KeyCode::KEY_ENTER;
    const C: KeyCode = KeyCode::KEY_C;
    const CTRL: KeyCode = KeyCode::KEY_LEFTCTRL;

    #[test]
    fn each_typed_stroke_is_taken_once() {
        let own = OwnKeys::new();
        let now = Instant::now();
        own.expect(&[(ENTER, true), (ENTER, false)], now);
        assert!(!own.take(X11, (C, true), now));
        assert!(own.take(X11, (ENTER, true), now));
        assert!(!own.take(X11, (ENTER, true), now), "the user's own Enter");
        assert!(own.take(X11, (ENTER, false), now));
        assert!(!own.take(X11, (ENTER, false), now));
    }

    #[test]
    fn strokes_the_compositor_dropped_are_skipped() {
        let own = OwnKeys::new();
        let now = Instant::now();
        own.expect(&[(CTRL, true), (C, true), (C, false), (CTRL, false)], now);
        assert!(own.take(X11, (C, true), now));
        assert!(!own.take(X11, (CTRL, true), now), "a real Ctrl press");
        assert!(own.take(X11, (C, false), now));
        assert!(own.take(X11, (CTRL, false), now));
    }

    #[test]
    fn strokes_that_never_come_back_expire() {
        let own = OwnKeys::new();
        let now = Instant::now();
        own.expect(&[(ENTER, true)], now);
        assert!(!own.take(X11, (ENTER, true), now + ECHO_WAIT));
        assert!(own.expected.lock().unwrap()[X11 as usize].is_empty());
    }

    #[test]
    fn x11_and_our_own_window_each_see_a_typed_stroke() {
        let own = OwnKeys::new();
        let now = Instant::now();
        own.expect(&[(ENTER, true)], now);
        assert!(own.take(X11, (ENTER, true), now));
        assert!(own.take(OwnWindow, (ENTER, true), now));
        assert!(!own.take(OwnWindow, (ENTER, true), now));
        own.expect(&[(ENTER, true)], now);
        own.forget(OwnWindow);
        assert!(!own.take(OwnWindow, (ENTER, true), now));
        assert!(own.take(X11, (ENTER, true), now));
    }

    #[test]
    fn ctrl_is_typed_with_the_key_the_user_is_not_holding() {
        let own = OwnKeys::new();
        assert_eq!(own.free_ctrl(), KeyCode::KEY_LEFTCTRL);
        assert_eq!(own.held_modifiers().count(), 0);
        own.set_held_modifiers(modifier_bit(CTRL) | modifier_bit(KeyCode::KEY_RIGHTALT));
        assert_eq!(own.free_ctrl(), KeyCode::KEY_RIGHTCTRL);
        assert_eq!(
            own.held_modifiers().collect::<Vec<_>>(),
            [CTRL, KeyCode::KEY_RIGHTALT]
        );
    }
}
