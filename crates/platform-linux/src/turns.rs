//! Keeps chat pastes and item copies from using the clipboard at the same time.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

static CLIPBOARD: Turns = Turns::new();

pub(crate) fn chat_turn() -> ChatTurn<'static> {
    CLIPBOARD.chat()
}

pub fn begin_item_copy() -> ItemCopy {
    CLIPBOARD.copy()
}

struct State {
    copies: usize,
    chats_waiting: usize,
    chatting: bool,
}

pub(crate) struct Turns {
    state: Mutex<State>,
    changed: Condvar,
}

impl Turns {
    const fn new() -> Self {
        Turns {
            state: Mutex::new(State {
                copies: 0,
                chats_waiting: 0,
                chatting: false,
            }),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait_while<'a>(
        &self,
        state: MutexGuard<'a, State>,
        busy: impl Fn(&State) -> bool,
    ) -> MutexGuard<'a, State> {
        self.changed
            .wait_while(state, |s| busy(s))
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn chat(&self) -> ChatTurn<'_> {
        self.queue_chat(self.state());
        ChatTurn(self)
    }

    fn queue_chat(&self, mut state: MutexGuard<'_, State>) {
        state.chats_waiting += 1;
        let mut state = self.wait_while(state, |s| s.chatting || s.copies > 0);
        state.chats_waiting -= 1;
        state.chatting = true;
    }

    pub(crate) fn copy(&'static self) -> ItemCopy {
        self.state().copies += 1;
        ItemCopy(self)
    }
}

pub(crate) struct ChatTurn<'a>(&'a Turns);

impl ChatTurn<'_> {
    pub(crate) fn copy_pressed(&self) -> bool {
        self.0.state().copies > 0
    }

    pub(crate) fn let_copies_finish(&self) {
        let mut state = self.0.state();
        state.chatting = false;
        self.0.changed.notify_all();
        self.0.queue_chat(state);
    }
}

impl Drop for ChatTurn<'_> {
    fn drop(&mut self) {
        self.0.state().chatting = false;
        self.0.changed.notify_all();
    }
}

pub struct ItemCopy(&'static Turns);

impl ItemCopy {
    pub fn wait_for_chat(&self) {
        drop(self.0.wait_while(self.0.state(), |s| s.chatting));
    }

    pub fn chat_waiting(&self) -> bool {
        self.0.state().chats_waiting > 0
    }

    // Returns once queued chat commands are out, so a popup opened next can't take their keys.
    pub fn finish(self) {
        let turns = self.0;
        drop(self);
        drop(turns.wait_while(turns.state(), |s| s.chatting || s.chats_waiting > 0));
    }
}

impl Drop for ItemCopy {
    fn drop(&mut self) {
        self.0.state().copies -= 1;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::thread;
    use std::time::Duration;

    use super::*;

    const SOON: Duration = Duration::from_secs(5);
    const STILL: Duration = Duration::from_millis(80);

    pub(crate) fn turns() -> &'static Turns {
        Box::leak(Box::new(Turns::new()))
    }

    #[test]
    fn a_chat_waits_for_every_pending_copy() {
        let turns = turns();
        let (first, second) = (turns.copy(), turns.copy());
        let (tx, rx) = channel();
        let chat = thread::spawn(move || {
            let _turn = turns.chat();
            tx.send(()).unwrap();
        });
        drop(first);
        assert_eq!(rx.recv_timeout(STILL), Err(RecvTimeoutError::Timeout));
        assert!(second.chat_waiting());
        drop(second);
        rx.recv_timeout(SOON).unwrap();
        chat.join().unwrap();
    }

    #[test]
    fn a_copy_waits_out_a_chat_in_progress() {
        let turns = turns();
        let chat = turns.chat();
        let copy = turns.copy();
        assert!(chat.copy_pressed());
        let (tx, rx) = channel();
        let reader = thread::spawn(move || {
            copy.wait_for_chat();
            tx.send(()).unwrap();
        });
        assert_eq!(rx.recv_timeout(STILL), Err(RecvTimeoutError::Timeout));
        drop(chat);
        rx.recv_timeout(SOON).unwrap();
        reader.join().unwrap();
        assert!(!turns.chat().copy_pressed());
    }

    #[test]
    fn a_finished_copy_lets_the_queued_chat_go_first() {
        let turns = turns();
        let copy = turns.copy();
        let (tx, rx) = channel();
        let chat_tx = tx.clone();
        let chat = thread::spawn(move || {
            let _turn = turns.chat();
            thread::sleep(STILL);
            chat_tx.send("chat").unwrap();
        });
        while !copy.chat_waiting() {
            thread::yield_now();
        }
        copy.finish();
        tx.send("popup").unwrap();
        chat.join().unwrap();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["chat", "popup"]);
    }

    #[test]
    fn finishing_with_no_chat_returns_at_once() {
        turns().copy().finish();
    }
}
