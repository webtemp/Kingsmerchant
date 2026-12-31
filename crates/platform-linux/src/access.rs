use std::path::Path;

use nix::unistd::{access, AccessFlags, Group, Uid, User};

use crate::input::keyboard_paths;

const GROUP: &str = "input";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardAccess {
    Ready,
    AfterRestart,
    Missing,
}

pub fn keyboard_access() -> KeyboardAccess {
    let readable = keyboard_paths()
        .unwrap_or_default()
        .iter()
        .any(|path| access(path, AccessFlags::R_OK).is_ok());
    judge(readable, in_group())
}

fn judge(readable: bool, in_group: bool) -> KeyboardAccess {
    match (readable, in_group) {
        (true, _) => KeyboardAccess::Ready,
        (false, true) => KeyboardAccess::AfterRestart,
        (false, false) => KeyboardAccess::Missing,
    }
}

fn in_group() -> bool {
    let user = User::from_uid(Uid::current()).ok().flatten();
    let group = Group::from_name(GROUP).ok().flatten();
    user.zip(group)
        .is_some_and(|(user, group)| user.gid == group.gid || group.mem.contains(&user.name))
}

pub fn input_group_command() -> &'static str {
    // Bazzite and its relatives keep system groups where usermod can't change them.
    if Path::new("/usr/bin/ujust").exists() {
        "ujust add-user-to-input-group add"
    } else {
        "sudo usermod -aG input \"$USER\""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn being_added_is_not_enough_before_the_restart() {
        assert_eq!(judge(false, false), KeyboardAccess::Missing);
        assert_eq!(judge(false, true), KeyboardAccess::AfterRestart);
        assert_eq!(judge(true, true), KeyboardAccess::Ready);
        assert_eq!(judge(true, false), KeyboardAccess::Ready);
    }
}
