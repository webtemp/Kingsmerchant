//! Clipboard reads for POE2 interop. Reads POE2's X11 CLIPBOARD directly via
//! `xclip`; read-only so POE2 keeps selection ownership.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::signal::{killpg, Signal};
use nix::unistd::Pid;

// xclip -o blocks forever if the selection owner never answers.
const CHILD_TIMEOUT: Duration = Duration::from_millis(500);
const CHILD_POLL: Duration = Duration::from_millis(2);
const SELF_EVENT_GRACE: Duration = Duration::from_millis(250);
const RECONNECT_MIN: Duration = Duration::from_secs(1);
const RECONNECT_MAX: Duration = Duration::from_secs(30);

/// Read the X11 CLIPBOARD selection as UTF-8 text. `Ok(None)` when empty/no text.
pub fn read_clipboard_text() -> anyhow::Result<Option<String>> {
    let child = Command::new("xclip")
        .args(["-selection", "clipboard", "-out", "-target", "UTF8_STRING"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .context("failed to run `xclip` (is it installed and is DISPLAY set?)")?;
    let (status, stdout) = wait_bounded(child).context("xclip timed out reading the clipboard")?;

    if !status.success() || stdout.is_empty() {
        return Ok(None);
    }

    Ok(Some(String::from_utf8_lossy(&stdout).into_owned()))
}

/// Read clipboard text for pasting into our own fields: Wayland clipboard first
/// (`wl-paste`), falling back to X11.
pub fn read_paste_text() -> anyhow::Result<Option<String>> {
    if let Some(text) = wl_paste_text() {
        if !text.is_empty() {
            return Ok(Some(text));
        }
    }
    read_clipboard_text()
}

/// Read the Wayland clipboard via `wl-paste`; `None` falls through to the X11 read.
fn wl_paste_text() -> Option<String> {
    let child = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/plain"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .inspect_err(
            |e| tracing::warn!(error = %e, "could not run wl-paste (is wl-clipboard installed?)"),
        )
        .ok()?;
    let (status, stdout) = wait_bounded(child)?;
    if !status.success() || stdout.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&stdout).into_owned())
}

/// Open a URL in the user's default browser via `xdg-open`.
pub fn open_url(url: &str) -> anyhow::Result<()> {
    let child = Command::new("xdg-open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to run `xdg-open` (is xdg-utils installed?)")?;
    // Reap off-thread so the short-lived xdg-open doesn't linger as a zombie.
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

/// Write UTF-8 text to the X11 CLIPBOARD selection (for the chat-paste buttons).
/// POE2 reads X11 so we must write there; one-shot, POE2 reclaims on its next copy.
pub fn write_clipboard_text(text: &str) -> anyhow::Result<()> {
    let claim = OWNER.claim_self_write(Instant::now() + CHILD_TIMEOUT + SELF_EVENT_GRACE);
    let written = xclip_write(text);
    if written.is_err() {
        OWNER.cancel_self_write(claim);
    }
    written
}

fn xclip_write(text: &str) -> anyhow::Result<()> {
    let mut child = Command::new("xclip")
        .args(["-selection", "clipboard", "-in"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .context("failed to run `xclip` for write (is it installed?)")?;
    let written = child
        .stdin
        .take()
        .context("xclip stdin unavailable")
        .and_then(|mut stdin| {
            stdin
                .write_all(text.as_bytes())
                .context("failed to write to xclip stdin")
        });
    let exited = wait_bounded(child);
    written?;
    let (status, _) = exited.context("xclip timed out writing the clipboard")?;
    // Non-zero exit means the selection wasn't taken; fail loudly to avoid stale paste.
    anyhow::ensure!(
        status.success(),
        "xclip exited with {status} while writing the clipboard"
    );
    Ok(())
}

pub(crate) fn wait_bounded(mut child: Child) -> Option<(ExitStatus, Vec<u8>)> {
    let deadline = Instant::now() + CHILD_TIMEOUT;
    let stdout = match child.stdout.take() {
        Some(pipe) => read_until(pipe, deadline),
        None => Some(Vec::new()),
    };
    if let Some(stdout) = stdout {
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Some((status, stdout)),
                Ok(None) if Instant::now() < deadline => thread::sleep(CHILD_POLL),
                _ => break,
            }
        }
    }
    // Children lead their own group, so this also kills forked helpers (wl-paste's `cat`).
    let _ = killpg(Pid::from_raw(child.id() as i32), Signal::SIGKILL);
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn read_until(mut pipe: ChildStdout, deadline: Instant) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.as_millis() == 0 {
            return None;
        }
        let mut fds = [PollFd::new(pipe.as_fd(), PollFlags::POLLIN)];
        let timeout = PollTimeout::try_from(left).unwrap_or(PollTimeout::MAX);
        match poll(&mut fds, timeout) {
            Ok(0) => return None,
            Ok(_) => match pipe.read(&mut chunk) {
                Ok(0) => return Some(out),
                Ok(n) => out.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            },
            Err(nix::errno::Errno::EINTR) => {}
            Err(_) => return None,
        }
    }
}

struct OwnerWatch {
    gen: AtomicU64,
    live: AtomicBool,
    self_writes: Mutex<Vec<Instant>>,
}

impl OwnerWatch {
    const fn new() -> Self {
        Self {
            gen: AtomicU64::new(0),
            live: AtomicBool::new(false),
            self_writes: Mutex::new(Vec::new()),
        }
    }

    fn generation(&self) -> Option<u64> {
        self.live
            .load(Ordering::SeqCst)
            .then(|| self.gen.load(Ordering::SeqCst))
    }

    fn claim_self_write(&self, deadline: Instant) -> Instant {
        self.claims().push(deadline);
        deadline
    }

    fn cancel_self_write(&self, claim: Instant) {
        let mut claims = self.claims();
        if let Some(i) = claims.iter().position(|d| *d == claim) {
            claims.remove(i);
        }
    }

    fn owner_changed(&self, set_owner: bool, now: Instant) {
        if set_owner {
            let mut claims = self.claims();
            claims.retain(|d| *d > now);
            if !claims.is_empty() {
                claims.remove(0);
                return;
            }
        }
        self.gen.fetch_add(1, Ordering::SeqCst);
    }

    fn claims(&self) -> std::sync::MutexGuard<'_, Vec<Instant>> {
        self.self_writes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

static OWNER: OwnerWatch = OwnerWatch::new();
static OWNER_WATCH: Once = Once::new();

/// Count of foreign CLIPBOARD owner changes (XFixes); bumps on every copy, even of identical
/// text, but not on our own writes. `None` while XFixes is unreachable (reconnects in the background).
pub fn clipboard_generation() -> Option<u64> {
    OWNER_WATCH.call_once(|| {
        let first = connect_owner_watch(None)
            .inspect_err(|e| {
                tracing::warn!(error = %format!("{e:#}"), "clipboard owner watch unavailable; retrying");
            })
            .ok();
        OWNER.live.store(first.is_some(), Ordering::SeqCst);
        let spawned = thread::Builder::new()
            .name("clipboard-owner-watch".into())
            .spawn(move || {
                run_watch(
                    &OWNER,
                    first,
                    || connect_owner_watch(None),
                    pump_owner_events,
                    |d| {
                        thread::sleep(d);
                        true
                    },
                );
            });
        if let Err(e) = spawned {
            OWNER.live.store(false, Ordering::SeqCst);
            tracing::warn!(error = %e, "clipboard owner watch disabled");
        }
    });
    OWNER.generation()
}

fn run_watch<C>(
    state: &OwnerWatch,
    mut conn: Option<C>,
    mut connect: impl FnMut() -> anyhow::Result<C>,
    mut pump: impl FnMut(&OwnerWatch, &C) -> anyhow::Error,
    mut sleep: impl FnMut(Duration) -> bool,
) {
    let mut backoff = RECONNECT_MIN;
    loop {
        if let Some(c) = conn.take() {
            state.live.store(true, Ordering::SeqCst);
            backoff = RECONNECT_MIN;
            let e = pump(state, &c);
            state.live.store(false, Ordering::SeqCst);
            tracing::warn!(error = %format!("{e:#}"), "clipboard owner watch lost; reconnecting");
        }
        if !sleep(backoff) {
            return;
        }
        backoff = (backoff * 2).min(RECONNECT_MAX);
        match connect() {
            Ok(c) => {
                tracing::info!("clipboard owner watch reconnected");
                conn = Some(c);
            }
            Err(e) => {
                tracing::debug!(error = %format!("{e:#}"), "clipboard owner watch reconnect failed");
            }
        }
    }
}

// The socket file in /tmp can vanish while the X server runs on; its abstract name can't.
fn connect_abstract(
    display: Option<&str>,
) -> anyhow::Result<(x11rb::rust_connection::RustConnection, usize)> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixStream};
    use x11rb::rust_connection::{DefaultStream, RustConnection};

    let parsed = x11rb_protocol::parse_display::parse_display(display)?;
    anyhow::ensure!(
        matches!(parsed.host.as_str(), "" | "unix"),
        "not a local display"
    );
    let name = format!("/tmp/.X11-unix/X{}", parsed.display);
    let stream = UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?)?;
    let (stream, (family, address)) = DefaultStream::from_unix_stream(stream)?;
    let (auth_name, auth_data) = x11rb_protocol::xauth::get_auth(family, &address, parsed.display)
        .unwrap_or(None)
        .unwrap_or_default();
    let screen = usize::from(parsed.screen);
    let conn =
        RustConnection::connect_to_stream_with_auth_info(stream, screen, auth_name, auth_data)?;
    Ok((conn, screen))
}

fn connect_owner_watch(
    display: Option<&str>,
) -> anyhow::Result<x11rb::rust_connection::RustConnection> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
    use x11rb::protocol::xproto::ConnectionExt as _;

    let (conn, screen) = x11rb::connect(display)
        .or_else(|e| connect_abstract(display).map_err(|_| e))
        .context("X11 connect")?;
    conn.xfixes_query_version(5, 0)?.reply().context("XFixes")?;
    let root = conn.setup().roots[screen].root;
    let atom = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
    conn.xfixes_select_selection_input(
        root,
        atom,
        SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE,
    )?;
    conn.flush()?;
    Ok(conn)
}

fn pump_owner_events(
    state: &OwnerWatch,
    conn: &x11rb::rust_connection::RustConnection,
) -> anyhow::Error {
    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes::SelectionEvent;
    use x11rb::protocol::Event;

    loop {
        match conn.wait_for_event() {
            Ok(Event::XfixesSelectionNotify(ev)) => {
                state.owner_changed(
                    ev.subtype == SelectionEvent::SET_SELECTION_OWNER,
                    Instant::now(),
                );
            }
            Ok(_) => {}
            Err(e) => return e.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::Arc;

    #[test]
    fn wait_bounded_collects_output() {
        let child = Command::new("printf")
            .arg("hi")
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let (status, out) = wait_bounded(child).unwrap();
        assert!(status.success());
        assert_eq!(out, b"hi");
    }

    #[test]
    fn wait_bounded_kills_and_reaps_on_timeout() {
        let child = Command::new("sleep")
            .arg("5")
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let pid = child.id();
        let start = Instant::now();
        assert!(wait_bounded(child).is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
    }

    fn dead(pid: &str) -> bool {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return true;
        };
        stat.rsplit(')')
            .next()
            .is_some_and(|r| r.trim_start().starts_with('Z'))
    }

    fn eventually(mut cond: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if cond() {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        cond()
    }

    // Mimics wl-paste: the parent exits, a forked helper keeps stdout open and never finishes.
    #[test]
    fn wait_bounded_kills_grandchild_holding_stdout() {
        for parent in ["", "; sleep 30"] {
            let pidfile = std::env::temp_dir().join(format!(
                "km-grandchild-{}-{}",
                std::process::id(),
                parent.len()
            ));
            let child = Command::new("sh")
                .arg("-c")
                .arg(format!(
                    "sleep 30 & echo $! > {}{parent}",
                    pidfile.display()
                ))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .process_group(0)
                .spawn()
                .unwrap();
            let start = Instant::now();
            assert!(wait_bounded(child).is_none());
            assert!(start.elapsed() < Duration::from_secs(2));
            let grandchild = std::fs::read_to_string(&pidfile).unwrap();
            let _ = std::fs::remove_file(&pidfile);
            assert!(
                eventually(|| dead(grandchild.trim())),
                "grandchild survived"
            );
        }
    }

    #[test]
    fn own_writes_do_not_bump_generation() {
        let w = OwnerWatch::new();
        w.live.store(true, Ordering::SeqCst);
        let now = Instant::now();
        w.owner_changed(true, now);
        assert_eq!(w.generation(), Some(1));
        w.claim_self_write(now + Duration::from_secs(1));
        w.owner_changed(true, now);
        assert_eq!(w.generation(), Some(1));
        w.owner_changed(true, now);
        assert_eq!(w.generation(), Some(2));
    }

    #[test]
    fn stale_or_cancelled_claims_do_not_hide_foreign_copies() {
        let w = OwnerWatch::new();
        w.live.store(true, Ordering::SeqCst);
        let now = Instant::now();
        w.claim_self_write(now);
        w.owner_changed(true, now + Duration::from_millis(1));
        assert_eq!(w.generation(), Some(1));
        let claim = w.claim_self_write(now + Duration::from_secs(1));
        w.cancel_self_write(claim);
        w.owner_changed(true, now);
        assert_eq!(w.generation(), Some(2));
        w.claim_self_write(now + Duration::from_secs(1));
        w.owner_changed(false, now);
        assert_eq!(w.generation(), Some(3));
        w.owner_changed(true, now);
        assert_eq!(w.generation(), Some(3));
    }

    #[test]
    fn watch_backs_off_while_unreachable() {
        let w = OwnerWatch::new();
        let mut sleeps = Vec::new();
        run_watch(
            &w,
            None::<()>,
            || Err(anyhow::anyhow!("no display")),
            |_, &()| unreachable!(),
            |d| {
                sleeps.push(d.as_secs());
                sleeps.len() < 8
            },
        );
        assert_eq!(sleeps, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(w.generation(), None);
    }

    #[test]
    fn watch_reconnects_and_stays_monotonic() {
        let w = OwnerWatch::new();
        let mut attempts = 0;
        let mut sleeps = Vec::new();
        let mut seen = Vec::new();
        run_watch(
            &w,
            Some(()),
            || {
                attempts += 1;
                if attempts % 3 == 0 {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("down"))
                }
            },
            |w, &()| {
                seen.push(w.generation());
                w.owner_changed(true, Instant::now());
                anyhow::anyhow!("lost")
            },
            |d| {
                assert_eq!(w.generation(), None);
                sleeps.push(d.as_secs());
                sleeps.len() < 7
            },
        );
        assert_eq!(seen, [Some(0), Some(1), Some(2)]);
        assert_eq!(sleeps, [1, 2, 4, 1, 2, 4, 1]);
        w.live.store(true, Ordering::SeqCst);
        assert_eq!(w.generation(), Some(3));
    }

    fn on_path(bin: &str) -> bool {
        std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
    }

    fn start_xvfb(display: Option<&str>) -> (Child, String) {
        let mut xvfb = Command::new("Xvfb")
            .args(display)
            .args(["-displayfd", "1", "-nolisten", "tcp"])
            .args(["-screen", "0", "64x64x24"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(xvfb.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert!(!line.trim().is_empty(), "Xvfb failed to start");
        (xvfb, format!(":{}", line.trim()))
    }

    fn stop_xvfb(mut xvfb: Child) {
        let _ = nix::sys::signal::kill(Pid::from_raw(xvfb.id() as i32), Signal::SIGTERM);
        let _ = xvfb.wait();
    }

    fn xclip_copy(display: &str, text: &str) {
        let mut child = Command::new("xclip")
            .args(["-display", display, "-selection", "clipboard", "-in"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn owner_watch_connects_without_the_socket_file() {
        if !on_path("Xvfb") {
            eprintln!("skipping: Xvfb not installed");
            return;
        }
        let (xvfb, display) = start_xvfb(None);
        let file = format!("/tmp/.X11-unix/X{}", &display[1..]);
        std::fs::remove_file(file).unwrap();
        let connected = connect_owner_watch(Some(&display)).is_ok();
        stop_xvfb(xvfb);
        assert!(connected);
    }

    #[test]
    fn owner_watch_survives_x_server_restart() {
        static W: OwnerWatch = OwnerWatch::new();
        if !on_path("Xvfb") || !on_path("xclip") {
            eprintln!("skipping: Xvfb/xclip not installed");
            return;
        }
        let (xvfb, display) = start_xvfb(None);
        let stop = Arc::new(AtomicBool::new(false));
        let watcher = {
            let (display, stop) = (display.clone(), stop.clone());
            thread::spawn(move || {
                run_watch(
                    &W,
                    None,
                    || connect_owner_watch(Some(&display)),
                    pump_owner_events,
                    |_| {
                        thread::sleep(Duration::from_millis(20));
                        !stop.load(Ordering::SeqCst)
                    },
                );
            })
        };
        assert!(eventually(|| W.generation().is_some()));
        let g0 = W.generation().unwrap();
        xclip_copy(&display, "a");
        assert!(eventually(|| W.generation() == Some(g0 + 1)));

        stop_xvfb(xvfb);
        assert!(eventually(|| W.generation().is_none()));
        let (xvfb, _) = start_xvfb(Some(&display));
        assert!(eventually(|| W.generation().is_some()));
        assert_eq!(W.generation(), Some(g0 + 1));
        W.claim_self_write(Instant::now() + Duration::from_secs(5));
        xclip_copy(&display, "b");
        xclip_copy(&display, "c");
        assert!(eventually(|| W.generation() == Some(g0 + 2)));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(W.generation(), Some(g0 + 2));

        stop.store(true, Ordering::SeqCst);
        stop_xvfb(xvfb);
        watcher.join().unwrap();
    }
}
