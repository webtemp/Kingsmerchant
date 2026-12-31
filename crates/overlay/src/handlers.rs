//! Wayland trait impls for [`App`] and the `delegate_*!` macro wiring.

use std::time::Instant;

use smithay_client_toolkit::{
    compositor::CompositorHandler,
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers as SctkModifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        relative_pointer::{RelativeMotionEvent, RelativePointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
};
use wayland_client::{
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
    Connection, QueueHandle,
};
use wayland_protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1;

use crate::input_map::{format_binding, keysym_to_binding_key, map_button, map_keysym, BTN_LEFT};
use crate::{App, Which, ANIMATION_FRAME};

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.which(surface).is_some() {
            self.render_throttled(ANIMATION_FRAME);
        }
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        match self.which(surface) {
            Some(Which::Popup) => self.popup.current_output = Some(output.clone()),
            Some(Which::Settings) => self.settings.current_output = Some(output.clone()),
            None => {}
        }
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.is_toast(layer.wl_surface()) {
            self.hide_toast();
        } else if let Some(which) = self.which(layer.wl_surface()) {
            self.on_surface_closed(which);
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self.is_toast(layer.wl_surface()) {
            if let Some(toast) = &mut self.toast {
                toast.on_configure(configure.new_size);
            }
        } else if let Some(which) = self.which(layer.wl_surface()) {
            self.surf_mut(which).on_configure(configure.new_size);
        } else {
            return;
        }
        // Hold off drawing until the surfaces are pinned to their output, so GL
        // only ever inits on the pinned surface (see `App::bootstrapping`).
        if self.bootstrapping {
            return;
        }
        self.render_throttled(ANIMATION_FRAME);
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            if let Ok(pointer) = self.seat_state.get_pointer(qh, &seat) {
                self.relative_pointer = self
                    .relative_pointer_state
                    .get_relative_pointer(&pointer, qh)
                    .ok();
                self.pointer = Some(pointer);
            }
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            if let Ok(kbd) = self.seat_state.get_keyboard(qh, &seat, None) {
                self.keyboard = Some(kbd);
            }
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        let mut drag_ended = false;
        if capability == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
            if let Some(which) = self.focused.take() {
                self.quick.hotkeys().window_left(false);
                self.surf_mut(which).kbd_focus = false;
                drag_ended |= self.end_drag(which);
            }
        }
        if capability == Capability::Pointer {
            if let Some(rp) = self.relative_pointer.take() {
                rp.destroy();
            }
            if let Some(p) = self.pointer.take() {
                p.release();
            }
            for which in [Which::Popup, Which::Settings] {
                drag_ended |= self.end_drag(which);
            }
        }
        if drag_ended {
            self.repaint_input();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut popup_dropped: Option<(i32, i32)> = None;
        for event in events {
            let Some(which) = self.which(&event.surface) else {
                continue;
            };
            let pos = egui::pos2(event.position.0 as f32, event.position.1 as f32);
            let alt = self.quick.alt_held();
            let surf = self.surf_mut(which);
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if !surf.dragging {
                        surf.events.push(egui::Event::PointerMoved(pos));
                    }
                }
                PointerEventKind::Leave { .. } => {
                    let dropped = surf.end_drag();
                    if which == Which::Popup && dropped.is_some() {
                        popup_dropped = dropped;
                    }
                    surf.events.push(egui::Event::PointerGone);
                }
                PointerEventKind::Press { button, .. } => {
                    if button == BTN_LEFT && alt {
                        surf.dragging = true;
                    } else if let Some(b) = map_button(button) {
                        surf.events.push(egui::Event::PointerButton {
                            pos,
                            button: b,
                            pressed: true,
                            modifiers: egui::Modifiers::default(),
                        });
                    }
                }
                PointerEventKind::Release { button, .. } => {
                    if button == BTN_LEFT && surf.dragging {
                        let dropped = surf.end_drag();
                        if which == Which::Popup {
                            popup_dropped = dropped;
                        }
                    } else if let Some(b) = map_button(button) {
                        surf.events.push(egui::Event::PointerButton {
                            pos,
                            button: b,
                            pressed: false,
                            modifiers: egui::Modifiers::default(),
                        });
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let dy = -vertical.absolute as f32;
                    if dy != 0.0 {
                        surf.events.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, dy),
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                            modifiers: egui::Modifiers::default(),
                        });
                    }
                }
            }
        }
        if let Some((x, y)) = popup_dropped {
            self.quick.set_fixed_position(x, y);
        }
        if !events.is_empty() {
            self.repaint_input();
        }
    }
}

impl RelativePointerHandler for App {
    fn relative_pointer_motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &zwp_relative_pointer_v1::ZwpRelativePointerV1,
        _: &wl_pointer::WlPointer,
        event: RelativeMotionEvent,
    ) {
        let dx = event.delta.0.round() as i32;
        let dy = event.delta.1.round() as i32;
        let surf = if self.popup.dragging {
            Some(&mut self.popup)
        } else if self.settings.dragging {
            Some(&mut self.settings)
        } else {
            None
        };
        if let Some(surf) = surf {
            surf.drag_by(dx, dy);
            self.repaint_input();
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        held: &[u32],
        _: &[Keysym],
    ) {
        if let Some(which) = self.which(surface) {
            self.quick.hotkeys().window_entered(held);
            self.focused = Some(which);
            self.surf_mut(which).kbd_focus = true;
            tracing::info!(?which, "keyboard focus GAINED");
            self.repaint_input();
        }
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        let Some(which) = self.which(surface) else {
            return;
        };
        self.quick.hotkeys().window_left(self.surf(which).shown);
        self.surf_mut(which).kbd_focus = false;
        self.end_drag(which);
        if self.focused == Some(which) {
            self.focused = None;
        }
        // Popup auto-closes when focus leaves; settings stays open.
        if which == Which::Popup && self.popup.shown {
            tracing::info!("popup keyboard focus lost → closing");
            self.popup.shown = false;
        }
        // Repaint so a now-hidden popup actually clears off-screen.
        self.repaint_input();
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        let hotkeys = self.quick.hotkeys();
        if self.quick.is_recording_hotkey() {
            hotkeys.window_recorded(event.raw_code, event.time);
        } else {
            hotkeys.window_key(event.raw_code, true, event.time);
        }
        self.request_repaint_at(Instant::now());
        let modifiers = self.kbd_modifiers;
        // Click-to-record hotkey capture: grab the whole combo; Esc cancels.
        if self.quick.is_recording_hotkey() {
            if event.keysym == Keysym::Escape {
                self.quick.cancel_hotkey_recording();
            } else if let Some(key) = keysym_to_binding_key(event.keysym) {
                let binding = format_binding(modifiers.ctrl, modifiers.alt, modifiers.shift, &key);
                self.quick.commit_hotkey(binding);
            }
            return;
        }
        let Some(which) = self.focused else {
            return;
        };
        // Ctrl+V: turn the shortcut into an `Event::Paste` (Wayland-first read).
        if modifiers.ctrl
            && !modifiers.alt
            && (event.keysym == Keysym::v || event.keysym == Keysym::V)
        {
            match platform::read_paste_text() {
                Ok(Some(text)) if !text.is_empty() => {
                    self.surf_mut(which).events.push(egui::Event::Paste(text));
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "clipboard read for paste failed"),
            }
            return;
        }
        if let Some(key) = map_keysym(event.keysym) {
            self.surf_mut(which).events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
        }
        // Printable text only: skip while Ctrl/Alt held and skip control chars.
        if !modifiers.ctrl && !modifiers.alt {
            if let Some(text) = event.utf8 {
                if !text.is_empty() && !text.chars().any(char::is_control) {
                    self.surf_mut(which).events.push(egui::Event::Text(text));
                }
            }
        }
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.quick
            .hotkeys()
            .window_key(event.raw_code, false, event.time);
        self.request_repaint_at(Instant::now());
        let modifiers = self.kbd_modifiers;
        let Some(which) = self.focused else {
            return;
        };
        if let Some(key) = map_keysym(event.keysym) {
            self.surf_mut(which).events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            });
        }
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: SctkModifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.quick
            .hotkeys()
            .window_modifiers(modifiers.ctrl, modifiers.alt, modifiers.shift);
        self.kbd_modifiers = egui::Modifiers {
            alt: modifiers.alt,
            ctrl: modifiers.ctrl,
            shift: modifiers.shift,
            mac_cmd: false,
            command: modifiers.ctrl,
        };
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.poe2_output_cache = None;
        self.recreate_closed();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.poe2_output_cache = None;
    }
    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.poe2_output_cache = None;
        for surf in [&mut self.popup, &mut self.settings] {
            if surf.current_output.as_ref() == Some(&output) {
                surf.current_output = None;
            }
        }
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(App);
delegate_dispatch2!(App);
