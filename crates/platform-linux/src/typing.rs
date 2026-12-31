use std::os::fd::AsFd;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use evdev::{uinput::VirtualDevice, AttributeSet, KeyCode, KeyEvent};
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::input::{keycode, select_raw_keys, MODIFIER_KEYS};
use crate::own_keys::{OwnKeys, Stroke, OWN_KEYS};

const ECHO_PATIENCE: Duration = Duration::from_millis(500);

static TYPER: Mutex<Option<Typer>> = Mutex::new(None);

enum Typer {
    Uinput(VirtualDevice),
    XTest(Box<XTest>),
}

pub(crate) fn tap(key: KeyCode) -> [Stroke; 2] {
    [(key, true), (key, false)]
}

pub(crate) fn tap_with(ctrl: KeyCode, key: KeyCode) -> [Stroke; 4] {
    [(ctrl, true), (key, true), (key, false), (ctrl, false)]
}

pub(crate) fn get_ready() -> Result<()> {
    with_typer(|_| Ok(()))
}

pub(crate) fn type_keys(strokes: &[Stroke]) -> Result<()> {
    with_typer(|typer| {
        OWN_KEYS.expect(strokes, Instant::now());
        match typer {
            Typer::Uinput(device) => {
                let mut typed = Ok(());
                for &(key, pressed) in strokes {
                    // After a failure still release, so no key is left stuck down.
                    if typed.is_ok() || !pressed {
                        typed = typed.and(
                            device
                                .emit(&[*KeyEvent::new(key, i32::from(pressed))])
                                .context("emit key event"),
                        );
                    }
                }
                typed
            }
            Typer::XTest(xtest) => xtest.emit(strokes),
        }
    })
}

fn with_typer(act: impl FnOnce(&mut Typer) -> Result<()>) -> Result<()> {
    let mut slot = TYPER.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(&*slot, Some(Typer::XTest(xtest)) if !xtest.is_connected()) {
        *slot = None;
    }
    let typer = match &mut *slot {
        Some(typer) => typer,
        empty => empty.insert(first_working(
            || virtual_keyboard().map(Typer::Uinput),
            || XTest::connect(None, &OWN_KEYS).map(|xtest| Typer::XTest(Box::new(xtest))),
        )?),
    };
    let allowed = match typer {
        Typer::Uinput(_) => Ok(true),
        Typer::XTest(xtest) => xtest.is_allowed(),
    };
    let done = match allowed {
        Ok(true) => act(typer),
        // Keeps the connection: a new one would have to ask KDE again.
        Ok(false) => anyhow::bail!(
            "KDE has not allowed typing yet: choose Allow in its \"Remote Control\" window, then try again"
        ),
        Err(err) => Err(err),
    };
    if done.is_err() && matches!(typer, Typer::XTest(_)) {
        *slot = None;
    }
    done
}

fn first_working<T>(
    uinput: impl FnOnce() -> Result<T>,
    xtest: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let denied = match uinput() {
        Ok(typer) => return Ok(typer),
        Err(err) => format!("{err:#}"),
    };
    tracing::info!(uinput = %denied, "typing through X11 instead of a virtual keyboard");
    xtest().with_context(|| format!("no virtual keyboard ({denied}), and X11 cannot type either"))
}

fn virtual_keyboard() -> Result<VirtualDevice> {
    let mut keys = AttributeSet::<KeyCode>::new();
    let modifiers = MODIFIER_KEYS.map(|(key, _)| key);
    let typed = [
        KeyCode::KEY_ENTER,
        KeyCode::KEY_A,
        KeyCode::KEY_V,
        KeyCode::KEY_C,
    ];
    for key in modifiers.into_iter().chain(typed) {
        keys.insert(key);
    }
    let device = VirtualDevice::builder()
        .context("open /dev/uinput")?
        .name("kingsmerchant-virtual-kbd")
        .with_keys(&keys)
        .context("declare virtual keyboard keys")?
        .build()
        .context("create uinput keyboard")?;
    // Let the compositor enumerate the new device before it's first used.
    thread::sleep(Duration::from_millis(250));
    Ok(device)
}

pub(crate) struct XTest {
    conn: RustConnection,
    root: u32,
    own: &'static OwnKeys,
    allowed: bool,
}

impl XTest {
    pub(crate) fn connect(display: Option<&str>, own: &'static OwnKeys) -> Result<Self> {
        let (conn, screen) = crate::x11::connect(display)?;
        conn.xtest_get_version(2, 2)
            .context("XTest")?
            .reply()
            .context("XTest")?;
        let root = conn.setup().roots[screen].root;
        Ok(XTest {
            conn,
            root,
            own,
            allowed: false,
        })
    }

    pub(crate) fn emit(&self, strokes: &[Stroke]) -> Result<()> {
        for &(key, pressed) in strokes {
            let kind = if pressed {
                KEY_PRESS_EVENT
            } else {
                KEY_RELEASE_EVENT
            };
            self.conn
                .xtest_fake_input(kind, keycode(key), 0, self.root, 0, 0, 0)?;
        }
        self.conn.sync().context("type through X11")
    }

    // KDE replays keys typed before the user allows it, so try a harmless one first.
    pub(crate) fn is_allowed(&mut self) -> Result<bool> {
        if !self.allowed {
            select_raw_keys(&self.conn, self.root, true)?;
            let probe = tap(KeyCode::KEY_RIGHTCTRL);
            self.own.expect(&probe, Instant::now());
            self.emit(&probe)?;
            self.allowed = self.came_back(keycode(KeyCode::KEY_RIGHTCTRL))?;
            select_raw_keys(&self.conn, self.root, false)?;
        }
        Ok(self.allowed)
    }

    fn is_connected(&self) -> bool {
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(_)) => {}
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
    }

    fn came_back(&self, code: u8) -> Result<bool> {
        let deadline = Instant::now() + ECHO_PATIENCE;
        loop {
            while let Some(event) = self.conn.poll_for_event()? {
                if matches!(event, Event::XinputRawKeyRelease(e) if e.detail == u32::from(code)) {
                    return Ok(true);
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            let mut fds = [PollFd::new(self.conn.stream().as_fd(), PollFlags::POLLIN)];
            let timeout = PollTimeout::try_from(left).unwrap_or(PollTimeout::MAX);
            let polled = poll(&mut fds, timeout);
            ensure!(
                !matches!(polled, Err(e) if e != nix::errno::Errno::EINTR),
                "waiting for X11"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    #[test]
    fn the_virtual_keyboard_comes_first() {
        let typer = first_working(|| Ok("uinput"), || panic!("X11 is not needed"));
        assert_eq!(typer.unwrap(), "uinput");
        let typer = first_working(|| Err(anyhow!("denied")), || Ok("xtest"));
        assert_eq!(typer.unwrap(), "xtest");
    }

    #[test]
    fn without_any_way_to_type_both_reasons_are_told() {
        let neither = first_working::<()>(|| Err(anyhow!("denied")), || Err(anyhow!("no display")));
        let told = format!("{:#}", neither.unwrap_err());
        assert!(
            told.contains("denied") && told.contains("no display"),
            "{told}"
        );
    }

    #[test]
    fn strokes_are_balanced() {
        assert_eq!(
            tap_with(KeyCode::KEY_LEFTCTRL, KeyCode::KEY_V),
            [
                (KeyCode::KEY_LEFTCTRL, true),
                (KeyCode::KEY_V, true),
                (KeyCode::KEY_V, false),
                (KeyCode::KEY_LEFTCTRL, false)
            ]
        );
        assert_eq!(
            tap(KeyCode::KEY_ENTER),
            [(KeyCode::KEY_ENTER, true), (KeyCode::KEY_ENTER, false)]
        );
    }
}
