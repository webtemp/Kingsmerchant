//! Linux platform layer: X11 or evdev hotkeys, X11 clipboard, uinput or XTest
//! typing, xdotool window polling, and the system tray.

mod access;
pub mod clipboard;
pub mod inject;
pub mod input;
mod own_keys;
mod screen;
pub mod tray;
mod turns;
mod typing;
pub mod window;
mod x11;

pub use access::{input_group_command, keyboard_access, KeyboardAccess};
pub use clipboard::{
    clipboard_generation, open_url, read_clipboard_text, read_paste_text, write_clipboard_text,
};
pub use inject::{copy_item_under_cursor, send_chat_command, warm_up as warm_up_injection};
pub use input::{watch_hotkeys, Binding, HotkeyBindings, HotkeyControl, HotkeyEvent, KeySource};
pub use screen::{can_read_screen, shoot_row_under_cursor, RowShot};
pub use tray::{spawn_tray, TrayAction, TrayHandle, TrayState};
pub use turns::{begin_item_copy, ItemCopy};
pub use window::{focus_poe2, is_poe2_active, poe2_window_geometry};
