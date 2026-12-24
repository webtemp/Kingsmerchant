//! Active-window detection to gate hotkeys to POE2, via `xdotool` (POE2 runs under
//! XWayland so the X server's `_NET_ACTIVE_WINDOW` sees it).

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use crate::clipboard::wait_bounded;

const POE2_TITLE: &str = "Path of Exile 2";
const POE2_CLASS: &str = "steam_app_2694490";
const POE2_WINDOW_RE: &str = "^(Path of Exile 2|steam_app_2694490)$";

fn is_poe2_window(title: &str, class: &str) -> bool {
    title.trim().eq_ignore_ascii_case(POE2_TITLE) || class.trim().eq_ignore_ascii_case(POE2_CLASS)
}

// A wedged XWayland would otherwise hang the caller; `wait_bounded` kills it on timeout.
fn run_bounded(mut cmd: Command) -> Option<Vec<u8>> {
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let (status, stdout) = wait_bounded(child)?;
    status.success().then_some(stdout)
}

fn active_window_field(field: &str) -> Option<String> {
    let mut cmd = Command::new("xdotool");
    cmd.args(["getactivewindow", field]);
    run_bounded(cmd).map(|out| String::from_utf8_lossy(&out).into_owned())
}

fn search_poe2(action: &[&str]) -> Command {
    let mut cmd = Command::new("xdotool");
    // xdotool takes one pattern shared by all match flags; anything after it is a command.
    cmd.args([
        "search",
        "--onlyvisible",
        "--limit",
        "1",
        "--any",
        "--name",
        "--class",
        POE2_WINDOW_RE,
    ]);
    cmd.args(action);
    cmd
}

/// Whether the focused window is POE2. `false` if xdotool is unavailable or no
/// X window is active.
pub fn is_poe2_active() -> bool {
    let title = active_window_field("getwindowname").unwrap_or_default();
    if is_poe2_window(&title, "") {
        return true;
    }
    let class = active_window_field("getwindowclassname").unwrap_or_default();
    is_poe2_window("", &class)
}

/// POE2's window geometry `(x, y, w, h)` in XWayland-global pixels — which KWin
/// keeps aligned with the Wayland output layout, so the rect maps onto outputs.
/// `None` if xdotool is unavailable or no POE2 window exists.
pub fn poe2_window_geometry() -> Option<(i32, i32, i32, i32)> {
    let out = run_bounded(search_poe2(&["getwindowgeometry", "--shell"]))?;
    let text = String::from_utf8_lossy(&out);
    let (mut x, mut y, mut w, mut h) = (None, None, None, None);
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("X=") {
            x = v.trim().parse().ok();
        } else if let Some(v) = line.strip_prefix("Y=") {
            y = v.trim().parse().ok();
        } else if let Some(v) = line.strip_prefix("WIDTH=") {
            w = v.trim().parse().ok();
        } else if let Some(v) = line.strip_prefix("HEIGHT=") {
            h = v.trim().parse().ok();
        }
    }
    Some((x?, y?, w?, h?))
}

/// Bring the Path of Exile window to the foreground (best-effort, no `--sync` as
/// it can hang). Returns whether the command ran; confirm with [`is_poe2_active`].
pub fn focus_poe2() -> bool {
    run_bounded(search_poe2(&["windowactivate"])).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_bounded_returns_stdout_on_success() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf hi"]);
        assert_eq!(run_bounded(cmd).as_deref(), Some(&b"hi"[..]));
    }

    #[test]
    fn run_bounded_none_on_failure_or_missing_binary() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "exit 3"]);
        assert!(run_bounded(cmd).is_none());
        assert!(run_bounded(Command::new("definitely-not-a-real-binary")).is_none());
    }

    #[test]
    fn run_bounded_gives_up_on_a_hung_command() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 30"]);
        let start = std::time::Instant::now();
        assert!(run_bounded(cmd).is_none());
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn search_puts_the_action_right_after_the_single_pattern() {
        let cmd = search_poe2(&["windowactivate"]);
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        let pattern = args.iter().position(|a| *a == POE2_WINDOW_RE).unwrap();
        assert_eq!(args[pattern + 1..], ["windowactivate"]);
        assert!(args[pattern - 2..pattern]
            .iter()
            .all(|a| a.starts_with("--")));
    }

    #[test]
    fn matches_real_title_and_class() {
        assert!(is_poe2_window("Path of Exile 2", ""));
        assert!(is_poe2_window("path of exile 2\n", ""));
        assert!(is_poe2_window("", "steam_app_2694490"));
        assert!(is_poe2_window("anything", "steam_app_2694490\n"));
    }

    #[test]
    fn rejects_lookalikes() {
        assert!(!is_poe2_window("Discord | Path of Exile build", "discord"));
        assert!(!is_poe2_window("Updating Path of Exile 2", "steam"));
        assert!(!is_poe2_window("Path of Exile", ""));
        assert!(!is_poe2_window("Path of Exile 2 - Wiki", "firefox"));
        assert!(!is_poe2_window("", "steam_app_238960"));
        assert!(!is_poe2_window("", ""));
    }
}
