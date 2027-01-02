//! The EGL/egui/glutin rendering layer: one [`WinSurface`] per overlay surface.

use std::num::{NonZeroU32, NonZeroUsize};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context as _, Result};
use glutin::config::{ConfigTemplateBuilder, GlConfig};
use glutin::context::{
    ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext, PossiblyCurrentGlContext,
};
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use smithay_client_toolkit::{
    compositor::{CompositorState, Region},
    output::OutputState,
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface},
        WaylandSurface,
    },
};
use wayland_client::{protocol::wl_output, Connection, Proxy, QueueHandle};

use crate::App;

/// Initial popup width before content measurement grows it; settings is fixed.
pub(crate) const POPUP_INIT_WIDTH: u32 = 470;
const INITIAL_HEIGHT: u32 = 200;
/// Vertical space egui lays content out in while measuring; then shrunk to fit.
const LAYOUT_HEIGHT: f32 = 1600.0;
const MIN_HEIGHT: u32 = 80;
const MAX_HEIGHT: u32 = 1300;
/// Deadband so measurement jitter doesn't thrash `set_size`.
const HEIGHT_DEADBAND: u32 = 8;
/// A height change this large (opening a surface, a section expanding) is applied
/// on the same frame instead of waiting two frames to settle, so the surface
/// never flashes at a stale size.
const BIG_JUMP: u32 = 64;

struct Perf {
    frames: u32,
    shown_frames: u32,
    max_ms: f32,
    setsize: u32,
    since: Instant,
}

/// Whether to emit the per-second `perf` log; default off.
static PERF_ENABLED: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_perf_metrics_enabled(on: bool) {
    PERF_ENABLED.store(on, Ordering::Relaxed);
}

fn perf_enabled() -> bool {
    PERF_ENABLED.load(Ordering::Relaxed)
}

fn perf() -> &'static std::sync::Mutex<Perf> {
    static P: OnceLock<std::sync::Mutex<Perf>> = OnceLock::new();
    P.get_or_init(|| {
        std::sync::Mutex::new(Perf {
            frames: 0,
            shown_frames: 0,
            max_ms: 0.0,
            setsize: 0,
            since: Instant::now(),
        })
    })
}

fn perf_note_setsize() {
    if !perf_enabled() {
        return;
    }
    if let Ok(mut p) = perf().lock() {
        p.setsize += 1;
    }
}

fn perf_note_frame(shown: bool, ms: f32) {
    if !perf_enabled() {
        return;
    }
    let Ok(mut p) = perf().lock() else { return };
    p.frames += 1;
    if shown {
        p.shown_frames += 1;
    }
    p.max_ms = p.max_ms.max(ms);
    if p.since.elapsed() >= std::time::Duration::from_secs(1) {
        tracing::info!(
            target: "perf",
            fps = p.frames,
            shown_fps = p.shown_frames,
            max_frame_ms = format!("{:.1}", p.max_ms),
            set_size = p.setsize,
            "PERF"
        );
        *p = Perf {
            frames: 0,
            shown_frames: 0,
            max_ms: 0.0,
            setsize: 0,
            since: Instant::now(),
        };
    }
}

/// Seconds since process start, fed to egui as `RawInput::time` for click
/// interval timing.
fn elapsed_seconds() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// How many of a surface's first visible frames pre-warm the font atlas.
const WARMUP_FRAMES: u8 = 3;
/// Accented-Latin range baked into the font atlas up front to avoid tofu boxes.
const WARMUP_TEXT: &str = "\
\u{00A1}\u{00A2}\u{00A3}\u{00A4}\u{00A5}\u{00A6}\u{00A7}\u{00A8}\u{00A9}\u{00AA}\u{00AB}\u{00AC}\u{00AD}\u{00AE}\u{00AF}\u{00B0}\u{00B1}\u{00B2}\u{00B3}\u{00B4}\u{00B5}\u{00B6}\u{00B7}\u{00B8}\u{00B9}\u{00BA}\u{00BB}\u{00BC}\u{00BD}\u{00BE}\u{00BF}\
ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ\
ĀāĂăĄąĆćĈĉĊċČčĎďĐđĒēĔĕĖėĘęĚěĜĝĞğĠġĢģĤĥĦħĨĩĪīĬĭĮįİıĲĳĴĵĶķĸĹĺĻļĽľĿŀŁłŃńŅņŇňŉŊŋŌōŎŏŐőŒœŔŕŖŗŘřŚśŜŝŞşŠšŢţŤťŦŧŨũŪūŬŭŮůŰűŲųŴŵŶŷŸŹźŻżŽž";

/// Where to place a surface on its output.
#[derive(Clone, Copy)]
pub(crate) enum Placement {
    Center,
    // A popup taller than `resting` keeps the same top edge.
    UpperThird {
        resting: u32,
    },
    BottomCenter {
        bottom: i32,
    },
    /// Fixed top-left position in output-logical pixels.
    Fixed {
        x: i32,
        y: i32,
    },
}

#[derive(Default)]
pub(crate) struct WakeSlot(Mutex<Option<Instant>>);

impl WakeSlot {
    pub(crate) fn request(&self, at: Instant) -> bool {
        let mut due = self.lock();
        if due.is_some_and(|d| d <= at) {
            return false;
        }
        *due = Some(at);
        true
    }

    pub(crate) fn due(&self) -> Option<Instant> {
        *self.lock()
    }

    fn clear_due(&self, cutoff: Instant) {
        let mut due = self.lock();
        if due.is_some_and(|d| d <= cutoff) {
            *due = None;
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Instant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// GL state for one surface, created lazily on the first configure.
pub(crate) struct Gl {
    pub(crate) context: PossiblyCurrentContext,
    pub(crate) gl_surface: Surface<WindowSurface>,
    painter: egui_glow::Painter,
}

impl Drop for Gl {
    /// Free the painter's GL objects; context must be current first. Best-effort.
    fn drop(&mut self) {
        if self.context.make_current(&self.gl_surface).is_ok() {
            self.painter.destroy();
        }
    }
}

/// Shared, per-frame resources a surface needs to draw, borrowed from [`App`].
pub(crate) struct Shared<'a> {
    pub(crate) conn: &'a Connection,
    pub(crate) compositor: &'a CompositorState,
    pub(crate) output_state: &'a OutputState,
    pub(crate) display: &'a mut Option<Display>,
    pub(crate) kbd_modifiers: egui::Modifiers,
    pub(crate) wake_cutoff: Instant,
}

/// One `wlr-layer-shell` overlay surface (popup or settings panel) with its own
/// GL context and egui context.
pub(crate) struct WinSurface {
    /// Short identity for logs ("popup" / "settings").
    label: &'static str,
    /// Layer-shell namespace, kept so the surface can be rebuilt on a pinned output.
    namespace: &'static str,
    pub(crate) layer: LayerSurface,
    pub(crate) egui_ctx: egui::Context,
    pub(crate) wake: Arc<WakeSlot>,
    pub(crate) gl: Option<Gl>,
    pub(crate) events: Vec<egui::Event>,
    pub(crate) kbd_focus: bool,
    pub(crate) width: u32,
    pub(crate) height: u32,
    desired_width: u32,
    desired_height: u32,
    /// The output the surface is on (from `surface_enter`), used to center it.
    pub(crate) current_output: Option<wl_output::WlOutput>,
    pub(crate) pinned_output: Option<wl_output::WlOutput>,
    pub(crate) margin_left: i32,
    pub(crate) margin_top: i32,
    /// User has moved this surface since it was shown (suppresses re-placement).
    pub(crate) dragged: bool,
    /// A move is in progress (left button held).
    pub(crate) dragging: bool,
    moved: bool,
    pub(crate) shown: bool,
    /// Whether the last painted frame was a shown frame. Lets the event loop give
    /// a just-hidden surface one final clearing frame, then leave it fully idle
    /// (see [`crate::App::needs_draw`]).
    pub(crate) last_drawn_shown: bool,
    /// Kept alive until the next commit so the compositor reads the region.
    input_region: Option<Region>,
    /// Last applied rects, to skip no-op input region updates.
    applied_input: Option<Vec<[i32; 4]>>,
    solid: Vec<egui::Rect>,
    applied_kbd: Option<bool>,
    /// Remaining frames to pre-warm the font atlas (see [`WARMUP_FRAMES`]).
    warm_frames: u8,
    /// Last frame's measured target height; resize only once it has settled.
    last_want_h: u32,
    pub(crate) closed: bool,
    pub(crate) configured: bool,
    /// Click-through and never focused, even while shown.
    pub(crate) passive: bool,
    gl_lost: bool,
}

impl WinSurface {
    /// Create a hidden, click-through layer surface, anchored top-left.
    pub(crate) fn new(
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        qh: &QueueHandle<App>,
        egui_ctx: egui::Context,
        namespace: &'static str,
        label: &'static str,
        width: u32,
    ) -> Self {
        // `draw` can only lay a frame out once.
        egui_ctx.options_mut(|o| o.max_passes = NonZeroUsize::MIN);
        let surface = compositor.create_surface(qh);
        let layer =
            layer_shell.create_layer_surface(qh, surface, Layer::Overlay, Some(namespace), None);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // Anchor top-left; we center via computed margins.
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(width, INITIAL_HEIGHT);
        layer.commit();
        WinSurface {
            label,
            namespace,
            layer,
            egui_ctx,
            wake: Arc::default(),
            gl: None,
            events: Vec::new(),
            kbd_focus: false,
            width,
            height: INITIAL_HEIGHT,
            desired_width: width,
            desired_height: INITIAL_HEIGHT,
            current_output: None,
            pinned_output: None,
            margin_left: 0,
            margin_top: 0,
            dragged: false,
            dragging: false,
            moved: false,
            shown: false,
            last_drawn_shown: false,
            input_region: None,
            applied_input: None,
            solid: Vec::new(),
            applied_kbd: None,
            warm_frames: WARMUP_FRAMES,
            last_want_h: INITIAL_HEIGHT,
            closed: false,
            configured: false,
            passive: false,
            gl_lost: false,
        }
    }

    pub(crate) fn mark_closed(&mut self) {
        if self.gl.take().is_some() {
            self.gl_lost = true;
        }
        self.closed = true;
        self.configured = false;
        self.kbd_focus = false;
        self.dragging = false;
        self.moved = false;
        self.events.clear();
    }

    pub(crate) fn on_configure(&mut self, (width, height): (u32, u32)) {
        self.configured = true;
        if width != 0 && height != 0 {
            self.width = width;
            self.height = height;
        }
        if let Some(gl) = self.gl.as_ref() {
            gl.gl_surface.resize(
                &gl.context,
                NonZeroU32::new(self.width).expect("surface width is non-zero"),
                NonZeroU32::new(self.height).expect("surface height is non-zero"),
            );
        }
    }

    pub(crate) fn end_drag(&mut self) -> Option<(i32, i32)> {
        if !std::mem::take(&mut self.dragging) {
            return None;
        }
        // egui saw the press but none of the move, so it still needs the release.
        let pos = self.egui_ctx.input(|i| i.pointer.latest_pos());
        self.events.push(egui::Event::PointerButton {
            pos: pos.unwrap_or_default(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        std::mem::take(&mut self.moved).then_some((self.margin_left, self.margin_top))
    }

    pub(crate) fn drag_by(&mut self, dx: i32, dy: i32) {
        self.margin_left = (self.margin_left + dx).max(0);
        self.margin_top = (self.margin_top + dy).max(0);
        self.dragged = true;
        self.moved = true;
    }

    pub(crate) fn unmap(&self) {
        self.layer.wl_surface().attach(None, 0, 0);
        self.layer.commit();
    }

    /// Rebuild the surface pinned to `output`, so the compositor can't drift it to
    /// another monitor (a layer surface's output is fixed at creation). Must run
    /// with no GL state — the `debug_assert` enforces `gl` is unset, so it never
    /// tears a live painter from egui's texture state (a `GL_INVALID_OPERATION`).
    pub(crate) fn pin_to_output(
        &mut self,
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        qh: &QueueHandle<App>,
        output: Option<&wl_output::WlOutput>,
    ) {
        debug_assert!(self.gl.is_none(), "pin_to_output must run before GL init");

        let surface = compositor.create_surface(qh);
        let layer = layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some(self.namespace),
            output,
        );
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(self.desired_width, self.desired_height);
        layer.commit();

        self.layer = layer;
        // Seed the centring output so the first frame lands right, before `surface_enter`.
        self.current_output = output.cloned();
        self.pinned_output = output.cloned();
        // Fresh surface: force cached applied-state to re-apply, re-warm the atlas.
        self.applied_input = None;
        self.applied_kbd = None;
        self.input_region = None;
        self.warm_frames = WARMUP_FRAMES;
        self.closed = false;
        self.configured = false;
        if self.gl_lost {
            for loader in self.egui_ctx.loaders().texture.lock().iter() {
                loader.forget_all();
            }
        }
    }

    /// Build the EGL context + egui painter, creating the shared display on
    /// first use.
    fn init_gl(&mut self, shared: &mut Shared) -> Result<()> {
        let surface_ptr = self
            .layer
            .wl_surface()
            .id()
            .as_ptr()
            .cast::<std::ffi::c_void>();
        let raw_window = RawWindowHandle::Wayland(WaylandWindowHandle::new(
            NonNull::new(surface_ptr).context("null wl_surface ptr")?,
        ));

        if shared.display.is_none() {
            let display_ptr = shared
                .conn
                .backend()
                .display_ptr()
                .cast::<std::ffi::c_void>();
            let raw_display = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                NonNull::new(display_ptr).context("null wl_display ptr")?,
            ));
            // SAFETY: `raw_display` wraps the live `wl_display` from `App`'s
            // `Connection`, which outlives every GL object derived from it.
            let display = unsafe { Display::new(raw_display, DisplayApiPreference::Egl) }
                .context("create EGL display")?;
            *shared.display = Some(display);
        }
        let display = shared
            .display
            .as_ref()
            .expect("EGL display populated above");

        let template = ConfigTemplateBuilder::new()
            .compatible_with_native_window(raw_window)
            .with_alpha_size(8)
            .build();
        // SAFETY: `display` is the valid EGL display from above; `template`
        // carries only the live `wl_surface` handle for this surface.
        let config = unsafe { display.find_configs(template) }
            .context("find_configs")?
            .filter(|c| c.alpha_size() == 8)
            .min_by_key(glutin::config::GlConfig::num_samples)
            .context("no RGBA8 EGL config")?;

        let context_attrs = ContextAttributesBuilder::new().build(Some(raw_window));
        // SAFETY: `config` came from this `display`; `raw_window` is the live
        // `wl_surface`.
        let not_current = unsafe { display.create_context(&config, &context_attrs) }
            .context("create GL context")?;

        let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
            raw_window,
            NonZeroU32::new(self.width).expect("surface width is non-zero"),
            NonZeroU32::new(self.height).expect("surface height is non-zero"),
        );
        // SAFETY: `config` belongs to `display`; `surf_attrs` carries the live
        // `raw_window` plus non-zero width/height.
        let gl_surface = unsafe { display.create_window_surface(&config, &surf_attrs) }
            .context("create window surface")?;

        let context = not_current
            .make_current(&gl_surface)
            .context("make_current")?;

        // Don't block `swap_buffers` on the compositor's vblank: paints are
        // already paced by our own timer, so vsync-waiting here only adds latency
        // jitter (worst when the GPU is busy with the game). Best-effort.
        if let Err(e) = gl_surface.set_swap_interval(&context, SwapInterval::DontWait) {
            tracing::debug!(error = %e, "set_swap_interval(DontWait) unsupported");
        }

        // SAFETY: the context is current, so `get_proc_address` resolves valid
        // GL function pointers; glow only invokes the loader during construction.
        let glow = unsafe {
            glow::Context::from_loader_function_cstr(|s| display.get_proc_address(s).cast())
        };
        let mut painter = egui_glow::Painter::new(Arc::new(glow), "", None, false)
            .map_err(|e| anyhow!("egui_glow painter: {e}"))?;
        if self.gl_lost {
            let atlas = self
                .egui_ctx
                .fonts(|fonts| egui::ImageData::from(fonts.image()));
            painter.set_texture(
                egui::TextureId::default(),
                &egui::epaint::ImageDelta::full(atlas, egui::TextureOptions::LINEAR),
            );
            self.gl_lost = false;
        }

        self.gl = Some(Gl {
            context,
            gl_surface,
            painter,
        });
        tracing::info!(surface = self.label, "overlay GL surface ready");
        Ok(())
    }

    /// Lay out, size, place, and paint this surface for one frame.
    ///
    /// Returns the delay egui wants before the next paint: `ZERO`/small means it
    /// is animating, `MAX` means idle. The caller schedules the next paint (at a
    /// capped rate) — there is no perpetual frame-callback loop.
    pub(crate) fn draw(
        &mut self,
        shared: &mut Shared,
        want_width: u32,
        place: Placement,
        // The height to keep room for while the top edge stays where it is.
        held: Option<f32>,
        render: impl FnOnce(&egui::Context, f32, f32) -> ui::SurfaceFrame,
    ) -> Result<Duration> {
        let perf_t0 = Instant::now();
        if self.gl.is_none() {
            self.init_gl(shared)?;
        }

        self.apply_keyboard_interactivity();
        if !self.shown {
            self.dragged = false;
            self.dragging = false;
        }

        if self.egui_ctx.input(|i| i.modifiers) != shared.kbd_modifiers {
            let changed = egui::Event::ModifiersChanged(shared.kbd_modifiers);
            self.events.insert(0, changed);
        }

        // Lay content out in a tall space to measure natural height, then shrink.
        let width = want_width as f32;
        let output = self.output_size(shared);
        let tallest = tallest_on(output);
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(width, LAYOUT_HEIGHT),
            )),
            events: std::mem::take(&mut self.events),
            focused: self.kbd_focus,
            // Real wall-clock time, else double/triple-click never registers.
            time: Some(elapsed_seconds()),
            ..Default::default()
        };

        let ctx = self.egui_ctx.clone();
        let shown = self.shown;
        let warm = shown && self.warm_frames > 0;
        if warm {
            self.warm_frames -= 1;
        }
        let mut measured = 0.0_f32;
        let mut grabbed = false;
        // `ctx.run_pass` wants `FnMut` but `render` is `FnOnce`; `take` hands it out once.
        let mut render = Some(render);
        self.wake.clear_due(shared.wake_cutoff);
        let mut full = ctx.run_pass(raw_input, |c| {
            if !shown {
                return;
            }
            // Pre-warm the font atlas in a throwaway transparent Area.
            if warm {
                egui::Area::new(egui::Id::unique("atlas-warmup"))
                    .fixed_pos(egui::pos2(0.0, 0.0))
                    .interactable(false)
                    .show(c, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(WARMUP_TEXT).color(egui::Color32::TRANSPARENT),
                            )
                            .selectable(false),
                        );
                    });
            }
            if let Some(render) = render.take() {
                let frame = render(c, width, tallest as f32);
                measured = frame.height;
                grabbed = frame.grabbed;
                self.solid = frame.solid;
            }
        });

        self.dragging |= grabbed;

        // Bridge egui's copy/cut out to the system clipboard.
        for command in &full.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                if let Err(e) = platform::write_clipboard_text(text) {
                    tracing::warn!(error = %e, "clipboard write (copy/cut) failed");
                }
            }
        }

        // Auto-height: resize to measured content (not while dragging, with a
        // shrink deadband), and only once the height has settled across two
        // frames so reflow wobble can't drive a configure↔set_size feedback loop.
        let mut height_pending = false;
        if shown && measured > 0.0 && !self.dragging {
            let want_h = (measured.ceil() as u32).clamp(MIN_HEIGHT, MAX_HEIGHT);
            let settled = want_h == self.last_want_h;
            self.last_want_h = want_h;
            let diff = want_h.abs_diff(self.desired_height);
            let height_changed = diff > HEIGHT_DEADBAND;
            // Apply at once for a big jump (open / section expand) so it never
            // flashes at a stale size; small adjustments still settle across two
            // frames to avoid reflow wobble driving a configure↔set_size loop.
            if want_width != self.desired_width || (height_changed && (settled || diff > BIG_JUMP))
            {
                self.desired_height = want_h;
                self.desired_width = want_width;
                self.layer.set_size(want_width, want_h);
                perf_note_setsize();
            } else if height_changed {
                // Measured a new height but it hasn't settled across two frames
                // yet, so we can't apply it. Force the next frame now (below) so
                // the resize converges in a few ms — otherwise, with on-demand
                // rendering, the surface stalls at its stale (too-small) height
                // until the next event arrives, which can be ~1s away. That was
                // the "settings opens top-first, the rest a second later" bug.
                height_pending = true;
            }
        }

        // Placement every visible frame: follow a drag, else apply the place.
        if shown {
            let fixed = matches!(place, Placement::Fixed { .. });
            if !self.dragging {
                let size = (self.desired_width, self.desired_height);
                let at = (self.margin_left, self.margin_top);
                let to = if self.dragged && !fixed {
                    keep_on_output(at, size, output)
                } else {
                    position(place, size, output)
                };
                let room = held.map(|room| self.desired_height.max(room.ceil() as u32));
                self.margin_left = to.0;
                self.margin_top = room.map_or(to.1, |room| held_top(at.1, room, output.1));
            }
            self.apply_margin();
        }

        self.apply_input_region(shared);

        let ppp = full.pixels_per_point;
        let primitives = ctx.tessellate(full.shapes, ppp);
        let size = [self.width, self.height];

        let gl = self.gl.as_mut().expect("gl initialised at the top of draw");
        gl.context
            .make_current(&gl.gl_surface)
            .context("make_current in draw")?;
        gl.painter.clear(size, [0.0, 0.0, 0.0, 0.0]);
        gl.painter
            .paint_and_update_textures(size, ppp, &primitives, &mut full.textures_delta);
        gl.gl_surface
            .swap_buffers(&gl.context)
            .context("swap_buffers")?;

        // egui reports when it next wants to paint; the event loop schedules it
        // (at a capped rate, so a visible spinner can't peg the GPU at the
        // monitor's refresh rate). No frame-callback loop: that was the old
        // always-on spin that rendered ~100fps even while hidden. While the
        // auto-height is still converging we ask for an immediate next frame so
        // the surface reaches its final size without waiting for an event.
        let repaint_delay = if height_pending {
            Duration::ZERO
        } else {
            full.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(Duration::MAX, |v| v.repaint_delay)
        };
        self.layer.commit();
        perf_note_frame(shown, perf_t0.elapsed().as_secs_f32() * 1000.0);
        Ok(repaint_delay)
    }

    /// Run egui without presenting, only to keep its repaint bookkeeping alive.
    /// egui fires its repaint callback (which wakes our loop) only when the
    /// requested delay drops below the viewport's `repaint_delay`, and that delay
    /// resets to `MAX` only by running a pass. Skip the pass while hidden and the
    /// delay latches at `ZERO`, so every later `request_repaint` is a silent
    /// no-op — the loop goes deaf and the popup can never be popped.
    ///
    /// Any texture delta the pass produces (notably the font atlas, built on the
    /// first pass) is uploaded to GL here; otherwise egui counts it delivered and
    /// a later real paint references an atlas the painter never got — the surface
    /// renders all black. We never swap or commit, so nothing is presented and no
    /// frame callback is requested: the surface stays idle.
    pub(crate) fn pump_egui(&mut self, shared: &mut Shared) -> Result<()> {
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(self.width as f32, LAYOUT_HEIGHT),
            )),
            events: std::mem::take(&mut self.events),
            time: Some(elapsed_seconds()),
            ..Default::default()
        };
        self.wake.clear_due(shared.wake_cutoff);
        let mut full = self.egui_ctx.run_pass(raw_input, |_| {});
        if self.closed {
            self.gl_lost |= !full.textures_delta.set.is_empty();
            full.textures_delta.clear();
            return Ok(());
        }
        if full.textures_delta.is_empty() {
            return Ok(());
        }
        let res = self.upload_textures(shared, &mut full);
        if res.is_err() {
            self.gl_lost |= !full.textures_delta.set.is_empty();
            full.textures_delta.clear();
        }
        res
    }

    fn upload_textures(&mut self, shared: &mut Shared, full: &mut egui::FullOutput) -> Result<()> {
        if self.gl.is_none() {
            self.init_gl(shared)?;
        }
        let gl = self.gl.as_mut().expect("gl initialised above");
        gl.context
            .make_current(&gl.gl_surface)
            .context("make_current in pump_egui")?;
        gl.painter.paint_and_update_textures(
            [self.width, self.height],
            full.pixels_per_point,
            &[],
            &mut full.textures_delta,
        );
        Ok(())
    }

    pub(crate) fn rewarm(&mut self) {
        self.warm_frames = WARMUP_FRAMES;
    }

    /// Take keyboard focus on-demand while shown, drop it when hidden.
    fn apply_keyboard_interactivity(&mut self) {
        let interactive = self.shown && !self.passive;
        if self.applied_kbd == Some(interactive) {
            return;
        }
        self.layer.set_keyboard_interactivity(if interactive {
            KeyboardInteractivity::OnDemand
        } else {
            KeyboardInteractivity::None
        });
        if !interactive {
            self.kbd_focus = false;
        }
        self.applied_kbd = Some(interactive);
    }

    /// Input region = the painted parts when visible, empty when hidden (clicks
    /// pass through).
    fn input_rects(&self) -> Vec<[i32; 4]> {
        if !self.shown || self.passive {
            return Vec::new();
        }
        if self.solid.is_empty() {
            return vec![[0, 0, self.width as i32, self.height as i32]];
        }
        let covering = |r: &egui::Rect| {
            let (x, y) = (r.left().floor() as i32, r.top().floor() as i32);
            let (right, bottom) = (r.right().ceil() as i32, r.bottom().ceil() as i32);
            [x, y, right - x, bottom - y]
        };
        self.solid.iter().map(covering).collect()
    }

    fn apply_input_region(&mut self, shared: &Shared) {
        let rects = self.input_rects();
        if self.applied_input.as_ref() == Some(&rects) {
            return;
        }
        if let Ok(region) = Region::new(shared.compositor) {
            for [x, y, w, h] in &rects {
                region.add(*x, *y, *w, *h);
            }
            self.layer.set_input_region(Some(region.wl_region()));
            self.input_region = Some(region);
            self.applied_input = Some(rects);
        }
    }

    fn apply_margin(&self) {
        self.layer
            .set_margin(self.margin_top, 0, 0, self.margin_left);
    }

    /// Logical size of the output the surface is on (falls back to 1080p).
    fn output_size(&self, shared: &Shared) -> (i32, i32) {
        let output = self
            .current_output
            .clone()
            .or_else(|| shared.output_state.outputs().next());
        if let Some(output) = output {
            if let Some(info) = shared.output_state.info(&output) {
                if let Some(size) = info.logical_size {
                    return size;
                }
                if let Some(mode) = info.modes.iter().find(|m| m.current) {
                    return mode.dimensions;
                }
            }
        }
        (1920, 1080)
    }
}

fn position(place: Placement, size: (u32, u32), output: (i32, i32)) -> (i32, i32) {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let (ow, oh) = output;
    let left = (ow - w) / 2;
    let at = match place {
        Placement::Center => (left, (oh - h) / 2),
        Placement::UpperThird { resting } => (left, (oh - resting as i32) / 3),
        Placement::BottomCenter { bottom } => (left, oh - h - bottom),
        Placement::Fixed { x, y } => (x, y),
    };
    keep_on_output(at, size, output)
}

fn tallest_on(output: (i32, i32)) -> u32 {
    (output.1.max(0) as u32).clamp(MIN_HEIGHT, MAX_HEIGHT)
}

fn held_top(top: i32, room: u32, output_height: i32) -> i32 {
    top.min(output_height - room as i32).max(0)
}

fn keep_on_output((x, y): (i32, i32), (w, h): (u32, u32), (ow, oh): (i32, i32)) -> (i32, i32) {
    (
        x.clamp(0, (ow - w as i32).max(0)),
        y.clamp(0, (oh - h as i32).max(0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_position_never_pushes_the_popup_off_the_output() {
        let output = (2560, 1440);
        let popup = (896, 522);
        assert_eq!(keep_on_output((40, 60), popup, output), (40, 60));
        assert_eq!(keep_on_output((1900, 1300), popup, output), (1664, 918));
        assert_eq!(keep_on_output((-5, -5), popup, output), (0, 0));
        assert_eq!(keep_on_output((300, 300), popup, (800, 400)), (0, 0));
    }

    #[test]
    fn a_centred_popup_sits_in_the_middle_or_against_the_top_left() {
        let output = (2560, 1440);
        assert_eq!(position(Placement::Center, (600, 700), output), (980, 370));
        assert_eq!(position(Placement::Center, (2600, 1500), output), (0, 0));
        let toast = Placement::BottomCenter { bottom: 90 };
        assert_eq!(position(toast, (320, 80), output), (1120, 1270));
    }

    #[test]
    fn an_upper_third_popup_keeps_its_top_edge_until_the_screen_runs_out() {
        let place = Placement::UpperThird { resting: 130 };
        let top = |h, oh| position(place, (640, h), (2560, oh)).1;
        assert_eq!(top(130, 1440), 436);
        assert_eq!(top(600, 1440), 436);
        assert_eq!(top(1000, 1080), 80);
        assert_eq!(top(1300, 1080), 0);
    }

    #[test]
    fn a_held_popup_only_moves_up_to_make_room() {
        assert_eq!(held_top(260, 1100, 1440), 260);
        assert_eq!(held_top(260, 1250, 1440), 190);
        assert_eq!(held_top(190, 800, 1440), 190);
        assert_eq!(held_top(80, 1080, 1080), 0);
        assert_eq!(held_top(80, 1300, 1080), 0);
    }

    #[test]
    fn a_popup_is_never_taller_than_its_output() {
        assert_eq!(tallest_on((2560, 1440)), MAX_HEIGHT);
        assert_eq!(tallest_on((1920, 1080)), 1080);
        assert_eq!(tallest_on((1280, 0)), MIN_HEIGHT);
    }

    #[test]
    fn wake_slot_keeps_earliest_and_clears_only_due() {
        let slot = WakeSlot::default();
        let t0 = Instant::now();
        let secs = Duration::from_secs;
        assert!(slot.request(t0 + secs(5)));
        assert!(!slot.request(t0 + secs(6)));
        assert!(slot.request(t0 + secs(1)));
        slot.clear_due(t0);
        assert_eq!(slot.due(), Some(t0 + secs(1)));
        slot.clear_due(t0 + secs(1));
        assert_eq!(slot.due(), None);
    }
}
