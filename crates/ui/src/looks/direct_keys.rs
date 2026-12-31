use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Color32, Context, CursorIcon, FontId, Id, Margin, Rect, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use egui_phosphor::regular as ph;
use platform::KeyboardAccess;

use super::picker::{bold, button, plain, text, EDGE, GROUND, INK, PICKED, SOFT, WARN, WELL};
use super::{surface_area, SurfaceFrame};
use crate::QuickModeApp;

pub(super) const WIDTH: u32 = 680;
const PAD: f32 = 28.0;
const HEAD: f32 = 66.0;
const INDENT: f32 = 26.0;
const RECHECK: Duration = Duration::from_secs(1);
const COPIED_FOR: Duration = Duration::from_secs(2);
const GOOD: Color32 = Color32::from_rgb(0x7f, 0xd8, 0x8f);

pub(crate) struct Asking {
    access: KeyboardAccess,
    checked: Instant,
    copied: Option<Instant>,
}

impl Asking {
    pub(crate) fn new(access: KeyboardAccess) -> Self {
        Asking {
            access,
            checked: Instant::now(),
            copied: None,
        }
    }
}

pub(super) fn show(app: &mut QuickModeApp, ctx: &Context, width: f32) -> SurfaceFrame {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.settings_close_requested = true;
    }
    let now = Instant::now();
    let (access, copied) = match &mut app.asking_direct_keys {
        Some(asking) => {
            if now.duration_since(asking.checked) >= RECHECK {
                asking.access = platform::keyboard_access();
                asking.checked = now;
            }
            let copied = asking.copied.is_some_and(|at| at.elapsed() < COPIED_FOR);
            (asking.access, copied)
        }
        None => (KeyboardAccess::Missing, false),
    };
    app.wake_at(ctx, now + RECHECK);
    let area = surface_area().show(ctx, |ui| {
        egui::Frame::NONE
            .fill(GROUND)
            .stroke(Stroke::new(1.0_f32, EDGE))
            .corner_radius(10.0)
            .inner_margin(Margin {
                bottom: 22,
                ..Margin::symmetric(PAD as i8, 0)
            })
            .show(ui, |ui| {
                ui.set_width(width - 2.0 * PAD);
                head(app, ui);
                about(ui);
                state(ui, access);
                steps(app, ui, access, copied);
                if access != KeyboardAccess::Ready {
                    too_early(ui);
                }
                foot(app, ui, access);
            });
    });
    SurfaceFrame::of(&area.response)
}

fn head(app: &mut QuickModeApp, ui: &mut Ui) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD), Sense::hover());
    let close = Rect::from_center_size(pos2(row.right() - 15.0, row.center().y), Vec2::splat(30.0));
    if button(ui, close, ph::X, "close").clicked() {
        app.settings_close_requested = true;
    }
    let title = text(ui, "Read the keyboard directly", bold(21.0), INK, 500.0);
    let at = pos2(row.left(), row.center().y - title.size().y / 2.0);
    ui.painter().galley(at, title, INK);
}

fn about(ui: &mut Ui) {
    words(
        ui,
        "You only need this if your hotkeys don't work. If Ctrl+C on an item opens the popup, \
         leave it off.",
        bold(15.0),
        INK,
    );
    ui.add_space(8.0);
    words(
        ui,
        "Normally the app hears your keys the same way the game does. With this on, it reads your \
         keyboard itself. Linux blocks that until you add your user to the \"input\" group. That \
         also lets every other program you run read your keys, so only do it if you need it.",
        plain(14.5),
        SOFT,
    );
    ui.add_space(16.0);
}

fn state(ui: &mut Ui, access: KeyboardAccess) {
    let (icon, color, line) = match access {
        KeyboardAccess::Ready => (
            ph::CHECK_CIRCLE,
            GOOD,
            "Your computer already allows this. You can turn it on now.",
        ),
        KeyboardAccess::AfterRestart => (
            ph::ARROWS_CLOCKWISE,
            WARN,
            "Almost done: you're in the group. Now restart your computer.",
        ),
        KeyboardAccess::Missing => (
            ph::WARNING,
            WARN,
            "You're not in the group yet. Follow the steps below.",
        ),
    };
    let icon = text(ui, icon, plain(19.0), color, 40.0);
    let line = text(ui, line, bold(15.5), color, ui.available_width() - 28.0);
    let size = vec2(ui.available_width(), line.size().y.max(icon.size().y));
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let middle = |h: f32| row.center().y - h / 2.0;
    let (icon_at, line_at) = (middle(icon.size().y), middle(line.size().y));
    ui.painter().galley(pos2(row.left(), icon_at), icon, color);
    ui.painter()
        .galley(pos2(row.left() + 28.0, line_at), line, color);
    ui.add_space(16.0);
}

fn steps(app: &mut QuickModeApp, ui: &mut Ui, access: KeyboardAccess, copied: bool) {
    let added = access != KeyboardAccess::Missing;
    let ready = access == KeyboardAccess::Ready;
    words(
        ui,
        "How to add your user to the \"input\" group",
        bold(15.5),
        INK,
    );
    ui.add_space(10.0);
    step(
        ui,
        1,
        added,
        "Open a terminal: press the Windows key, type Konsole and press Enter.",
    );
    step(
        ui,
        2,
        added,
        "Copy this line, paste it there with Ctrl+Shift+V and press Enter:",
    );
    command(app, ui, copied);
    step(
        ui,
        3,
        ready,
        "Restart your computer. Logging out is often not enough.",
    );
    step(ui, 4, false, "Come back here and click \"Turn it on\".");
}

fn step(ui: &mut Ui, number: usize, done: bool, line: &str) {
    let (mark, font, color) = if done {
        (ph::CHECK.to_string(), plain(16.0), GOOD)
    } else {
        (format!("{number}."), bold(14.5), INK)
    };
    let left = ui.cursor().min;
    let mark = text(ui, &mark, font, color, INDENT);
    ui.painter().galley(left, mark, color);
    indented(ui, line, plain(14.5), INK);
    ui.add_space(9.0);
}

fn command(app: &mut QuickModeApp, ui: &mut Ui, copied: bool) {
    let command = platform::input_group_command();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let row = row.with_min_x(row.left() + INDENT);
    let edge = Stroke::new(1.0_f32, EDGE);
    ui.painter().rect(row, 6.0, WELL, edge, StrokeKind::Middle);
    let line = text(ui, command, FontId::monospace(15.0), INK, row.width());
    let at = pos2(row.left() + 14.0, row.center().y - line.size().y / 2.0);
    ui.painter().galley(at, line, INK);
    let copy = Rect::from_min_max(
        pos2(row.right() - 92.0, row.top() + 6.0),
        row.max - vec2(6.0, 6.0),
    );
    let label = if copied { "Copied" } else { "Copy" };
    if button(ui, copy, label, "copy").clicked() {
        ui.ctx().copy_text(command.to_string());
        if let Some(asking) = &mut app.asking_direct_keys {
            asking.copied = Some(Instant::now());
        }
    }
    ui.add_space(8.0);
    indented(
        ui,
        "It asks for your password. You won't see it while you type, that's normal.",
        plain(14.0),
        SOFT,
    );
    ui.add_space(12.0);
}

fn too_early(ui: &mut Ui) {
    ui.add_space(5.0);
    words(
        ui,
        "If you turn it on before these steps are done, no hotkey works. You can then turn it off \
         again: open Settings from the tray icon.",
        plain(14.0),
        SOFT,
    );
}

fn foot(app: &mut QuickModeApp, ui: &mut Ui, access: KeyboardAccess) {
    ui.add_space(20.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let label = if access == KeyboardAccess::Missing {
        "Turn it on anyway"
    } else {
        "Turn it on"
    };
    let on = Rect::from_min_max(pos2(row.right() - 170.0, row.top()), row.max);
    let back = Rect::from_min_size(on.min - vec2(162.0, 0.0), vec2(150.0, 36.0));
    if button(ui, back, "Leave it off", "back").clicked() {
        app.asking_direct_keys = None;
    }
    let turn_on = if access == KeyboardAccess::Ready {
        main_button(ui, on, label)
    } else {
        button(ui, on, label, "on").clicked()
    };
    if turn_on {
        app.turn_on_direct_keys();
    }
}

fn main_button(ui: &Ui, rect: Rect, label: &str) -> bool {
    let resp = ui
        .interact(rect, Id::unique("direct-keys-on"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { INK } else { PICKED };
    ui.painter().rect_filled(rect, 6.0, fill);
    let label = text(ui, label, bold(14.5), GROUND, rect.width());
    let at = rect.center() - label.size() / 2.0;
    ui.painter().galley(at, label, GROUND);
    resp.clicked()
}

fn words(ui: &mut Ui, line: &str, font: FontId, color: Color32) {
    paragraph(ui, line, font, color, 0.0);
}

fn indented(ui: &mut Ui, line: &str, font: FontId, color: Color32) {
    paragraph(ui, line, font, color, INDENT);
}

fn paragraph(ui: &mut Ui, line: &str, font: FontId, color: Color32, indent: f32) {
    let width = ui.available_width();
    let galley = ui
        .painter()
        .layout(line.to_string(), font, color, width - indent);
    let (row, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter()
        .galley(row.min + vec2(indent, 0.0), galley, color);
}
