use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

struct Bus(Child);

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn private_session_bus() -> Option<(Bus, String)> {
    let mut child = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut address = String::new();
    BufReader::new(child.stdout.take()?)
        .read_line(&mut address)
        .ok()?;
    let bus = Bus(child);
    let address = address.trim().to_string();
    (!address.is_empty()).then_some((bus, address))
}

#[test]
fn tray_spawns_while_watcher_is_absent() {
    let Some((_bus, address)) = private_session_bus() else {
        eprintln!("dbus-daemon unavailable; skipping");
        return;
    };
    std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address);
    let spawned = platform_linux::spawn_tray();
    assert!(
        spawned.is_ok(),
        "tray must wait for a late StatusNotifierWatcher, got {:?}",
        spawned.err()
    );
}
