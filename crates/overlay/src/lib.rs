//! The price-check popup and settings panel, each on its own `wlr-layer-shell`
//! overlay surface. [`run`] builds both, shares one Wayland loop and EGL
//! display, and routes events to whichever surface owns them.

#![allow(unsafe_code)]

use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context as _, Result};
use glutin::display::Display;
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    reexports::calloop::{
        channel::{channel as loop_channel, Event as ChannelEvent},
        ping::make_ping,
        timer::{TimeoutAction, Timer},
        EventLoop, LoopHandle,
    },
    reexports::calloop_wayland_source::WaylandSource,
    registry::RegistryState,
    seat::{relative_pointer::RelativePointerState, SeatState},
    shell::{wlr_layer::LayerShell, WaylandSurface},
};
use wayland_client::{
    backend::WaylandError,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_surface},
    Connection, QueueHandle,
};
use wayland_protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1;

use ui::{Hotkey, QuickModeApp, Surface};

use crate::surface::{Placement, Shared, WinSurface, POPUP_INIT_WIDTH};

mod handlers;
mod input_map;
mod single;
mod surface;

/// Minimum spacing between egui-driven repaints (~30fps). egui animations
/// (spinners, scroll easing) ask to repaint every frame; this clamp keeps that
/// off the monitor refresh rate so an open popup can't peg the GPU.
const ANIMATION_FRAME: Duration = Duration::from_millis(33);

/// Minimum spacing between input-driven repaints (pointer/keyboard); held at the
/// same ~30fps cap. Also coalesces high-polling-rate mice.
const INPUT_FRAME: Duration = Duration::from_millis(33);

const RECREATE_MIN_DELAY: Duration = Duration::from_millis(100);
const RECREATE_MAX_DELAY: Duration = Duration::from_secs(30);
const RECREATE_STABLE: Duration = Duration::from_secs(10);

const GL_FAILURE_LIMIT: u32 = 5;
const GL_FAILURE_WINDOW: Duration = Duration::from_mins(1);
const POE2_OUTPUT_TTL: Duration = Duration::from_secs(2);

const GAME_POLL: Duration = Duration::from_secs(2);
const TOAST_DURATION: Duration = Duration::from_secs(4);
const TOAST_BOTTOM: i32 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Which {
    Popup,
    Settings,
}

/// Launch the overlay: build the egui app + tray, bind the layer surfaces, run
/// the Wayland event loop until closed.
pub fn run() -> Result<()> {
    // Default verbosity from config; `RUST_LOG` still wins. Write-free read.
    let log_filter = ui::resolve_log_filter(&ui::config::Config::load_no_write().log_level);
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| log_filter.into()),
        )
        .init();

    let _lock = match single::acquire() {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            eprintln!("Kingsmerchant is already running (see the tray icon).");
            return Ok(());
        }
        Err(e) => {
            tracing::warn!(error = %e, "could not check whether another copy is running");
            None
        }
    };

    // One egui context per surface (independent layout + GL).
    let popup_ctx = egui::Context::default();
    ui::install_loaders(&popup_ctx);
    let settings_ctx = egui::Context::default();
    ui::install_loaders(&settings_ctx);

    let (hk_tx, hk_rx) = channel::<Hotkey>();
    let hotkeys = ui::spawn_hotkey_watcher(popup_ctx.clone(), hk_tx.clone());

    // Tray on its own thread; menu clicks forward into the hotkey channel.
    let tray = match platform::spawn_tray() {
        Ok((handle, actions)) => {
            let tx = hk_tx.clone();
            let ctx = popup_ctx.clone();
            std::thread::spawn(move || {
                for action in actions {
                    let hk = match action {
                        platform::TrayAction::OpenSettings => Hotkey::OpenSettings,
                        platform::TrayAction::Quit => Hotkey::Quit,
                    };
                    if tx.send(hk).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            Some(handle)
        }
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "tray disabled");
            None
        }
    };
    let quick = ui::build_app(hk_rx, tray, hotkeys).context("building price-check app")?;
    quick.dress(&popup_ctx, Surface::Popup);
    quick.dress(&settings_ctx, Surface::Settings);

    // Config hot-reload, started after build_app to avoid a spurious reload.
    ui::spawn_config_watcher(popup_ctx.clone(), hk_tx);

    let conn = Connection::connect_to_env().context("connect to Wayland")?;
    let (globals, mut event_queue) = registry_queue_init(&conn).context("registry init")?;
    let qh = event_queue.handle();

    // calloop drives the loop so it can sleep when idle and be woken by a repaint
    // ping (egui asked to repaint) or a timer (a delayed egui animation), instead
    // of busy-rendering via perpetual frame callbacks.
    let mut event_loop: EventLoop<'static, App> =
        EventLoop::try_new().context("create event loop")?;
    let loop_handle = event_loop.handle();

    let compositor =
        CompositorState::bind(&globals, &qh).map_err(|e| anyhow!("wl_compositor: {e}"))?;
    let layer_shell =
        LayerShell::bind(&globals, &qh).map_err(|e| anyhow!("wlr layer shell unavailable: {e}"))?;

    let popup = WinSurface::new(
        &compositor,
        &layer_shell,
        &qh,
        popup_ctx,
        "kingsmerchant",
        "popup",
        POPUP_INIT_WIDTH,
    );
    let settings = WinSurface::new(
        &compositor,
        &layer_shell,
        &qh,
        settings_ctx,
        "kingsmerchant-settings",
        "settings",
        quick.surface_width(Surface::Settings),
    );

    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        relative_pointer_state: RelativePointerState::bind(&globals, &qh),
        conn: conn.clone(),
        compositor,
        layer_shell,
        display: None,
        pointer: None,
        relative_pointer: None,
        keyboard: None,
        kbd_modifiers: egui::Modifiers::default(),
        focused: None,
        popup,
        settings,
        toast: None,
        quick,
        bootstrapping: true,
        exit: false,
        loop_handle: loop_handle.clone(),
        next_repaint: None,
        timer_deadline: None,
        timer_gen: 0,
        last_render_at: None,
        qh: qh.clone(),
        recreate_backoff: RECREATE_MIN_DELAY,
        recreate_armed: false,
        last_recreate_at: None,
        gl_failures: 0,
        gl_failure_since: None,
        fatal: None,
        poe2_output_cache: None,
    };

    // Pin the surfaces to POE2's monitor before any draw, so the compositor can't
    // drift them to another output mid-session. While `bootstrapping`, configure
    // events don't draw, so no GL exists yet and re-homing the surface is safe.
    // Two roundtrips: bind + receive each output's logical geometry.
    event_queue
        .roundtrip(&mut app)
        .context("output roundtrip")?;
    event_queue
        .roundtrip(&mut app)
        .context("output roundtrip")?;
    if let Some(output) = app.refresh_poe2_output() {
        app.popup
            .pin_to_output(&app.compositor, &app.layer_shell, &qh, Some(&output));
        app.settings
            .pin_to_output(&app.compositor, &app.layer_shell, &qh, Some(&output));
        tracing::info!("overlay pinned to POE2's monitor");
    } else {
        tracing::info!(
            "POE2 monitor not resolved (game not running?) — overlay uses compositor default"
        );
    }
    app.bootstrapping = false;

    // Ping only for zero delay, or off-thread so the loop can arm the timer.
    let (repaint_ping, repaint_source) = make_ping().context("create repaint ping")?;
    loop_handle
        .insert_source(repaint_source, |(), (), app| app.on_repaint_request())
        .map_err(|e| anyhow!("insert repaint ping: {e}"))?;
    let main_thread = std::thread::current().id();
    for surf in [&app.popup, &app.settings] {
        let ping = repaint_ping.clone();
        let wake = Arc::clone(&surf.wake);
        surf.egui_ctx.set_request_repaint_callback(move |info| {
            let Some(at) = Instant::now().checked_add(info.delay) else {
                return;
            };
            if wake.request(at)
                && (info.delay.is_zero() || std::thread::current().id() != main_thread)
            {
                ping.ping();
            }
        });
        // Requests made before the callback existed may have shut egui's gate silently.
        surf.wake.request(Instant::now());
    }
    repaint_ping.ping();

    let (game_tx, game_rx) = loop_channel();
    loop_handle
        .insert_source(game_rx, |event, (), app| {
            if let ChannelEvent::Msg(()) = event {
                app.show_toast();
            }
        })
        .map_err(|e| anyhow!("insert game watcher: {e}"))?;
    std::thread::spawn(move || {
        wait_until_stable(platform::poe2_window_geometry, GAME_POLL);
        let _ = game_tx.send(());
    });

    WaylandSource::new(conn.clone(), event_queue)
        .insert(loop_handle)
        .map_err(|e| anyhow!("insert wayland source: {e}"))?;

    tracing::info!("overlay running (hidden) — Ctrl+C on an item in POE2 to pop it");
    while !app.exit {
        event_loop.dispatch(None, &mut app).context("dispatch")?;
        app.schedule_wakes();
        // Flush requests queued by renders driven from ping/timer wake-ups (the
        // Wayland source only flushes when it itself runs).
        match app.conn.flush() {
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            res => res.context("flush wayland")?,
        }
    }
    app.fatal.map_or(Ok(()), Err)
}

/// The `wl_output` whose logical rect contains POE2's window centre, so the
/// surfaces can be pinned to the monitor the game is on. `None` if POE2 isn't
/// found or no output's geometry covers it (e.g. mixed-DPI coordinate mismatch).
fn poe2_output(output_state: &OutputState) -> Option<wl_output::WlOutput> {
    let (x, y, w, h) = platform::poe2_window_geometry()?;
    let (cx, cy) = (x + w / 2, y + h / 2);
    for output in output_state.outputs() {
        let Some(info) = output_state.info(&output) else {
            continue;
        };
        if let (Some((ox, oy)), Some((ow, oh))) = (info.logical_position, info.logical_size) {
            if cx >= ox && cx < ox + ow && cy >= oy && cy < oy + oh {
                return Some(output);
            }
        }
    }
    None
}

// The game's window moves and resizes while it starts, so require two matching probes.
fn wait_until_stable<T: PartialEq>(mut probe: impl FnMut() -> Option<T>, interval: Duration) {
    let mut last = None;
    loop {
        let current = probe();
        if current.is_some() && current == last {
            return;
        }
        last = current;
        std::thread::sleep(interval);
    }
}

struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    relative_pointer_state: RelativePointerState,
    conn: Connection,
    compositor: CompositorState,
    layer_shell: LayerShell,
    /// Shared EGL display, created lazily by the first surface that inits GL.
    display: Option<Display>,
    pointer: Option<wl_pointer::WlPointer>,
    /// Held only to keep the relative-pointer object (drag deltas) alive.
    relative_pointer: Option<zwp_relative_pointer_v1::ZwpRelativePointerV1>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    kbd_modifiers: egui::Modifiers,
    /// Which surface currently holds keyboard focus.
    focused: Option<Which>,
    popup: WinSurface,
    settings: WinSurface,
    toast: Option<WinSurface>,
    quick: QuickModeApp,
    /// True until the surfaces are pinned to their output at startup; suppresses
    /// drawing (hence GL init) so pinning happens before any painter exists.
    bootstrapping: bool,
    exit: bool,
    /// calloop handle, used to arm the repaint timer for egui animations.
    loop_handle: LoopHandle<'static, App>,
    /// When the next paint is due. Plain data: handlers update this (coalescing
    /// to the soonest deadline) and the repaint timer renders when it arrives.
    /// `None` means nothing is scheduled and the loop is free to sleep.
    next_repaint: Option<Instant>,
    /// The instant the currently-armed repaint timer will fire, or `None` if no
    /// timer is live. Lets [`App::request_repaint_at`] skip arming a fresh timer
    /// when an existing one already covers the deadline (see that method).
    timer_deadline: Option<Instant>,
    /// Generation stamp for the repaint timer. Bumped whenever a new timer is
    /// armed; a timer callback whose captured generation no longer matches is
    /// stale (superseded by an earlier-deadline timer) and drops itself. This is
    /// how we move a deadline earlier without ever calling `loop_handle.remove`
    /// on a timer whose event may already be queued — the slot-reuse race that
    /// dropped wake-ups and produced "non-existence source" warnings in 0.12.0.
    timer_gen: u64,
    /// When the last paint happened, to throttle the repaint rate (see
    /// [`App::render_throttled`]).
    last_render_at: Option<Instant>,
    qh: QueueHandle<App>,
    recreate_backoff: Duration,
    recreate_armed: bool,
    last_recreate_at: Option<Instant>,
    gl_failures: u32,
    gl_failure_since: Option<Instant>,
    fatal: Option<anyhow::Error>,
    poe2_output_cache: Option<(Instant, Option<wl_output::WlOutput>)>,
}

impl App {
    fn which(&self, surface: &wl_surface::WlSurface) -> Option<Which> {
        if !self.popup.closed && surface == self.popup.layer.wl_surface() {
            Some(Which::Popup)
        } else if !self.settings.closed && surface == self.settings.layer.wl_surface() {
            Some(Which::Settings)
        } else {
            None
        }
    }

    fn surf_mut(&mut self, which: Which) -> &mut WinSurface {
        match which {
            Which::Popup => &mut self.popup,
            Which::Settings => &mut self.settings,
        }
    }

    fn surf(&self, which: Which) -> &WinSurface {
        match which {
            Which::Popup => &self.popup,
            Which::Settings => &self.settings,
        }
    }

    /// Whether a surface needs painting this wake-up: it is visible, or it was
    /// visible on its last paint and so still owes one frame to clear itself
    /// off-screen (drop its input region, hide). Once a hidden surface has
    /// committed that clearing frame it stops needing draws, so the loop goes
    /// fully idle — no more empty hidden frames spinning at the ping rate (the
    /// `shown_fps=0 fps=17` churn in 0.12.0).
    fn needs_draw(&self, which: Which) -> bool {
        let s = self.surf(which);
        !s.closed && s.configured && (s.shown || s.last_drawn_shown)
    }

    fn on_surface_closed(&mut self, which: Which) {
        tracing::warn!(?which, "layer surface closed by compositor; recreating");
        if self.focused == Some(which) {
            self.focused = None;
        }
        self.surf_mut(which).mark_closed();
        self.schedule_recreate();
    }

    fn schedule_recreate(&mut self) {
        if self.recreate_armed {
            return;
        }
        if self
            .last_recreate_at
            .is_some_and(|t| t.elapsed() >= RECREATE_STABLE)
        {
            self.recreate_backoff = RECREATE_MIN_DELAY;
        }
        let delay = self.recreate_backoff;
        self.recreate_backoff = (delay * 2).min(RECREATE_MAX_DELAY);
        match self
            .loop_handle
            .insert_source(Timer::from_duration(delay), |_, (), app| {
                app.recreate_armed = false;
                app.recreate_closed();
                TimeoutAction::Drop
            }) {
            Ok(_) => self.recreate_armed = true,
            Err(e) => tracing::warn!(error = %e, "could not arm surface recreate timer"),
        }
    }

    fn recreate_closed(&mut self) {
        if !self.popup.closed && !self.settings.closed {
            return;
        }
        if self.output_state.outputs().next().is_none() {
            tracing::info!("no outputs; overlay surfaces wait for one to appear");
            return;
        }
        let output = self.refresh_poe2_output();
        let App {
            popup,
            settings,
            compositor,
            layer_shell,
            qh,
            ..
        } = self;
        for surf in [popup, settings] {
            if surf.closed {
                surf.pin_to_output(compositor, layer_shell, qh, output.as_ref());
            }
        }
        self.last_recreate_at = Some(Instant::now());
        tracing::info!(pinned = output.is_some(), "overlay surfaces recreated");
    }

    fn refresh_poe2_output(&mut self) -> Option<wl_output::WlOutput> {
        let output = poe2_output(&self.output_state);
        self.poe2_output_cache = Some((Instant::now(), output.clone()));
        output
    }

    fn poe2_output_cached(&mut self) -> Option<wl_output::WlOutput> {
        match &self.poe2_output_cache {
            Some((at, output)) if at.elapsed() < POE2_OUTPUT_TTL => output.clone(),
            _ => self.refresh_poe2_output(),
        }
    }

    fn repin_to_poe2(&mut self, which: Which) {
        let surf = self.surf(which);
        if surf.shown || surf.closed {
            return;
        }
        let Some(output) = self.poe2_output_cached() else {
            return;
        };
        if self.surf(which).pinned_output.as_ref() == Some(&output) {
            return;
        }
        tracing::info!(?which, "re-pinning overlay surface to POE2's monitor");
        if self.focused == Some(which) {
            self.focused = None;
        }
        let App {
            popup,
            settings,
            compositor,
            layer_shell,
            qh,
            ..
        } = self;
        let surf = match which {
            Which::Popup => popup,
            Which::Settings => settings,
        };
        surf.mark_closed();
        surf.pin_to_output(compositor, layer_shell, qh, Some(&output));
    }

    fn on_gl_failure(&mut self, which: Which, err: &anyhow::Error) {
        let now = Instant::now();
        if self
            .gl_failure_since
            .is_none_or(|t| now.saturating_duration_since(t) > GL_FAILURE_WINDOW)
        {
            self.gl_failures = 0;
            self.gl_failure_since = Some(now);
        }
        self.gl_failures += 1;
        tracing::error!(
            error = %format!("{err:#}"),
            ?which,
            failures = self.gl_failures,
            "overlay GL failed"
        );
        if self.gl_failures >= GL_FAILURE_LIMIT {
            self.fatal = Some(anyhow!(
                "overlay GL failed {} times in a row; last: {err:#}",
                self.gl_failures
            ));
            self.exit = true;
            return;
        }
        if self.focused == Some(which) {
            self.focused = None;
        }
        let surf = self.surf_mut(which);
        surf.mark_closed();
        surf.unmap();
        self.schedule_recreate();
    }

    /// Paint after an input/state change in a Wayland handler (pointer, keyboard,
    /// drag), at the snappier [`INPUT_FRAME`] rate so interaction isn't bound to
    /// the animation cap.
    fn repaint_input(&mut self) {
        self.render_throttled(INPUT_FRAME);
    }

    /// Repaint-ping handler: render if an egui deadline is due, else arm the timer.
    fn on_repaint_request(&mut self) {
        match self.earliest_wake() {
            Some(at) if at <= Instant::now() => self.render_throttled(ANIMATION_FRAME),
            Some(_) => self.schedule_wakes(),
            None => {}
        }
    }

    fn earliest_wake(&self) -> Option<Instant> {
        [self.popup.wake.due(), self.settings.wake.due()]
            .into_iter()
            .flatten()
            .min()
    }

    fn schedule_wakes(&mut self) {
        if let Some(at) = self.earliest_wake() {
            let ready = self
                .last_render_at
                .map_or(at, |last| last + ANIMATION_FRAME);
            self.request_repaint_at(at.max(ready));
        }
    }

    /// Pump channels, then paint every surface that needs it — but no more than
    /// once per `min_interval`. egui's spinner (and other animations) call
    /// `request_repaint` every frame, which pings us every frame; without this
    /// throttle that would render at the monitor refresh rate. If we painted too
    /// recently, defer via the repaint timer — collapsing any number of requests
    /// into one capped paint. Input passes a small `min_interval` for
    /// responsiveness; egui's own animations re-arm at the slower
    /// [`ANIMATION_FRAME`] below.
    fn render_throttled(&mut self, min_interval: Duration) {
        // Always pump first so a hidden popup can pop / settings can open / quit
        // is honoured even when nothing is on screen.
        let cutoff = Instant::now();
        self.pump();
        let now = Instant::now();
        if let Some(last) = self.last_render_at {
            let since = now.saturating_duration_since(last);
            if since < min_interval {
                self.request_repaint_at(now + min_interval.saturating_sub(since));
                return;
            }
        }
        self.last_render_at = Some(now);
        let delay = self.render_due(cutoff);
        // egui wants to keep animating → schedule the next paint (capped to the
        // animation rate, independent of how snappily input rendered).
        if delay < Duration::MAX {
            self.request_repaint_at(now + delay.max(ANIMATION_FRAME));
        }
        self.schedule_wakes();
    }

    /// Record that a paint is wanted no later than `when`, coalescing to the
    /// soonest outstanding deadline, and ensure a timer is armed to service it.
    ///
    /// A live timer that already fires at or before `when` is left untouched —
    /// this is what collapses a high-polling-rate mouse's thousands of events
    /// into at most one timer per frame, instead of the per-event arm/disarm
    /// churn that drove the calloop slot version into the tens of thousands.
    /// Only when the deadline moves *earlier* than the armed timer do we arm a
    /// fresh one (via [`App::arm_timer`], which supersedes the old via the
    /// generation stamp rather than removing it).
    fn request_repaint_at(&mut self, when: Instant) {
        let due = match self.next_repaint {
            Some(d) if d <= when => d,
            _ => {
                self.next_repaint = Some(when);
                when
            }
        };
        let need_timer = match self.timer_deadline {
            Some(d) => due < d, // armed timer fires too late
            None => true,       // no timer live
        };
        if need_timer {
            self.arm_timer(due);
        }
    }

    /// Arm a repaint timer to fire at `due`. The timer is never removed from the
    /// outside; it lives until its own callback returns [`TimeoutAction::Drop`]
    /// (idle, or superseded). The generation stamp captured by the callback lets
    /// a later, earlier-deadline timer supersede this one without a `remove`.
    fn arm_timer(&mut self, due: Instant) {
        self.timer_gen = self.timer_gen.wrapping_add(1);
        let gen = self.timer_gen;
        let delay = due.saturating_duration_since(Instant::now());
        match self
            .loop_handle
            .insert_source(Timer::from_duration(delay), move |_, (), app| {
                app.on_repaint_timer(gen)
            }) {
            Ok(_) => self.timer_deadline = Some(due),
            Err(e) => {
                self.timer_deadline = None;
                tracing::warn!(error = %e, "could not arm repaint timer");
            }
        }
    }

    /// Repaint-timer callback. Renders if the deadline has arrived, then either
    /// reschedules itself to the next deadline (no new source — the cheap path
    /// for a continuing animation) or drops itself when idle/superseded.
    fn on_repaint_timer(&mut self, gen: u64) -> TimeoutAction {
        // Superseded by a newer, earlier-deadline timer: let this one die.
        if gen != self.timer_gen {
            return TimeoutAction::Drop;
        }
        let now = Instant::now();
        match self.next_repaint {
            Some(due) if now >= due => {
                // Clear before rendering: `render_throttled` may set a new
                // deadline (and even arm a fresh timer, bumping `timer_gen`).
                self.next_repaint = None;
                self.render_throttled(ANIMATION_FRAME);
                // Re-arming inside the render above supersedes us — bow out.
                if gen != self.timer_gen {
                    return TimeoutAction::Drop;
                }
                if let Some(next) = self.next_repaint {
                    self.timer_deadline = Some(next);
                    TimeoutAction::ToInstant(next)
                } else {
                    self.timer_deadline = None;
                    TimeoutAction::Drop
                }
            }
            // Fired early (deadline still in the future): wait for it.
            Some(due) => {
                self.timer_deadline = Some(due);
                TimeoutAction::ToInstant(due)
            }
            // Nothing pending: go idle.
            None => {
                self.timer_deadline = None;
                TimeoutAction::Drop
            }
        }
    }

    fn is_toast(&self, surface: &wl_surface::WlSurface) -> bool {
        self.toast
            .as_ref()
            .is_some_and(|t| t.layer.wl_surface() == surface)
    }

    fn show_toast(&mut self) {
        let ctx = egui::Context::default();
        self.quick.dress(&ctx, Surface::Toast);
        let output = self.refresh_poe2_output();
        let mut toast = WinSurface::new(
            &self.compositor,
            &self.layer_shell,
            &self.qh,
            ctx,
            "kingsmerchant-toast",
            "toast",
            self.quick.surface_width(Surface::Toast),
        );
        if output.is_some() {
            toast.pin_to_output(
                &self.compositor,
                &self.layer_shell,
                &self.qh,
                output.as_ref(),
            );
        }
        toast.passive = true;
        toast.shown = true;
        self.toast = Some(toast);
        tracing::info!(pinned = output.is_some(), "game detected; showing toast");
        let timer = Timer::from_duration(TOAST_DURATION);
        if let Err(e) = self.loop_handle.insert_source(timer, |_, (), app| {
            app.hide_toast();
            TimeoutAction::Drop
        }) {
            tracing::warn!(error = %e, "could not arm toast timer");
            self.hide_toast();
        }
    }

    fn hide_toast(&mut self) {
        if let Some(mut toast) = self.toast.take() {
            toast.mark_closed();
        }
    }

    fn draw_toast(&mut self, cutoff: Instant) -> Duration {
        let App {
            toast,
            quick,
            conn,
            compositor,
            output_state,
            display,
            ..
        } = self;
        let Some(toast) = toast.as_mut().filter(|t| t.configured) else {
            return Duration::MAX;
        };
        let mut shared = Shared {
            conn,
            compositor,
            output_state,
            display,
            kbd_modifiers: egui::Modifiers::default(),
            wake_cutoff: cutoff,
        };
        let place = Placement::BottomCenter {
            bottom: TOAST_BOTTOM,
        };
        let width = quick.surface_width(Surface::Toast);
        if quick.dress(&toast.egui_ctx, Surface::Toast) {
            toast.rewarm();
        }
        let drawn = toast.draw(&mut shared, width, place, None, |ctx, width, _| {
            quick.show(ctx, Surface::Toast, width)
        });
        drawn.unwrap_or_else(|e| {
            tracing::warn!(error = %format!("{e:#}"), "toast draw failed");
            self.hide_toast();
            Duration::MAX
        })
    }

    /// Re-activate the POE2 window after hiding a surface (the compositor won't
    /// hand keyboard focus back on its own). Best-effort, off the UI thread.
    fn refocus_game() {
        std::thread::spawn(|| {
            platform::focus_poe2();
        });
    }

    /// Pump the worker channels and apply any show/hide/quit requests. Runs on
    /// every wake-up — including while hidden — so a price-check result or hotkey
    /// can pop the popup, open settings, or quit without a surface being visible.
    /// Drawing is decided separately (see [`App::needs_draw`] / [`App::render_due`]).
    fn pump(&mut self) {
        // Always pump on the popup's egui context (where price results render).
        self.quick.pump(&self.popup.egui_ctx);
        surface::set_perf_metrics_enabled(self.quick.perf_metrics_enabled());
        if self.quick.take_pop_request() {
            self.repin_to_poe2(Which::Popup);
            self.popup.shown = true;
            self.settings.shown = false;
        }
        if self.quick.take_close_request() {
            let was_shown = self.popup.shown || self.settings.shown;
            self.popup.shown = false;
            self.settings.shown = false;
            // Hand focus back to the game only if something was actually open.
            if was_shown {
                Self::refocus_game();
            }
        }
        if self.quick.take_settings_request() {
            self.repin_to_poe2(Which::Settings);
            self.settings.shown = true;
            self.popup.shown = false;
        }
        if self.quick.take_settings_close_request() {
            self.settings.shown = false;
            Self::refocus_game();
        }
        if self.quick.take_quit_request() {
            self.exit = true;
        }
    }

    /// Draw every surface that needs it (the visible one, plus any surface still
    /// owing a clearing frame after being hidden) and return the soonest delay
    /// egui wants before the next paint. Scheduling and rate-capping are the
    /// caller's job (see [`App::render_throttled`]).
    fn render_due(&mut self, cutoff: Instant) -> Duration {
        let mut delay = Duration::MAX;
        for which in [Which::Popup, Which::Settings] {
            if self.needs_draw(which) {
                delay = delay.min(self.draw_surface(which, cutoff));
            } else {
                self.pump_hidden(which, cutoff);
            }
        }
        delay.min(self.draw_toast(cutoff))
    }

    // A due undrawn context still needs a pass, else egui's repaint gate stays shut.
    fn pump_hidden(&mut self, which: Which, cutoff: Instant) {
        let surf = self.surf(which);
        if surf.events.is_empty() && surf.wake.due().is_none_or(|d| d > cutoff) {
            return;
        }
        let App {
            popup,
            settings,
            conn,
            compositor,
            output_state,
            display,
            kbd_modifiers,
            ..
        } = self;
        let surf = match which {
            Which::Popup => popup,
            Which::Settings => settings,
        };
        let mut shared = Shared {
            conn,
            compositor,
            output_state,
            display,
            kbd_modifiers: *kbd_modifiers,
            wake_cutoff: cutoff,
        };
        if let Err(e) = surf.pump_egui(&mut shared) {
            self.on_gl_failure(which, &e);
        }
    }

    fn end_drag(&mut self, which: Which) -> bool {
        let Some((x, y)) = self.surf_mut(which).end_drag() else {
            return false;
        };
        if which == Which::Popup {
            self.quick.set_fixed_position(x, y);
        }
        true
    }

    /// Draw one surface (popup or settings); they differ only in width,
    /// placement, and content closure. Returns the delay egui wants before its
    /// next paint (see [`WinSurface::draw`]).
    fn draw_surface(&mut self, which: Which, cutoff: Instant) -> Duration {
        // Record the visibility this frame paints, so a hide transition gets
        // exactly one clearing frame and then [`App::needs_draw`] reports idle.
        self.surf_mut(which).last_drawn_shown = self.surf(which).shown;
        let (surface, place) = match which {
            Which::Popup => {
                let place = match (self.quick.position_mode(), self.quick.resting_height()) {
                    ("fixed", _) => {
                        let (x, y) = self.quick.fixed_pos();
                        Placement::Fixed { x, y }
                    }
                    (_, Some(resting)) => Placement::UpperThird { resting },
                    _ => Placement::Center,
                };
                (Surface::Popup, place)
            }
            Which::Settings => (Surface::Settings, Placement::Center),
        };

        let App {
            popup,
            settings,
            quick,
            conn,
            compositor,
            output_state,
            display,
            kbd_modifiers,
            ..
        } = self;
        let surf = match which {
            Which::Popup => popup,
            Which::Settings => settings,
        };
        let mut shared = Shared {
            conn,
            compositor,
            output_state,
            display,
            kbd_modifiers: *kbd_modifiers,
            wake_cutoff: cutoff,
        };
        if surf.shown && quick.dress(&surf.egui_ctx, surface) {
            surf.rewarm();
        }
        let want_width = quick.surface_width(surface);
        let held = quick.held_height().filter(|_| which == Which::Popup);
        let result = surf.draw(
            &mut shared,
            want_width,
            place,
            held,
            |ctx, width, tallest| {
                quick.limit_height(tallest);
                quick.show(ctx, surface, width)
            },
        );
        match result {
            Ok(delay) => {
                self.gl_failures = 0;
                self.gl_failure_since = None;
                delay
            }
            Err(e) => {
                self.on_gl_failure(which, &e);
                Duration::MAX
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wait_until_stable;
    use std::time::Duration;

    #[test]
    fn waits_for_two_matching_probes() {
        let mut probes = [None, Some(1), None, Some(1), Some(2), Some(2), Some(3)].into_iter();
        wait_until_stable(|| probes.next().expect("stopped in time"), Duration::ZERO);
        assert_eq!(probes.next(), Some(Some(3)));
    }
}
