//! Renders the real UI to PNGs with canned trade data. Run it through `run.sh` beside this file.

#![allow(clippy::many_single_char_names)]

mod mock;
mod raster;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use mock::Mode;
use ui::config::Config;
use ui::{Hotkey, HotkeyHandle, QuickModeApp};

const LAYOUT_HEIGHT: f32 = 1600.0;
const MIN_HEIGHT: u32 = 80;
const MAX_HEIGHT: u32 = 1300;
const FRAME: Duration = Duration::from_millis(16);
const ITEMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../parser/tests/items");

#[derive(Clone, Copy, PartialEq)]
enum Surface {
    Popup,
    Settings,
    Toast,
}

const SCENES: &[&str] = &[
    "idle", "reading", "missed", "rare", "ring", "sceptre", "normal", "magic", "gem", "currency",
    "exchange", "loading", "empty", "error", "limited", "notitem", "settings", "toast",
];

struct Scene {
    surface: Surface,
    item: Option<PathBuf>,
    mock: Mode,
}

fn scene(name: &str) -> Result<Scene> {
    let file = |f: &str| Some(PathBuf::from(ITEMS).join(f));
    let popup = |item, mock| Scene {
        surface: Surface::Popup,
        item,
        mock,
    };
    Ok(match name {
        "idle" | "reading" | "missed" | "notitem" => popup(None, Mode::Normal),
        "rare" => popup(file("rare_gloves_fractured.txt"), Mode::Normal),
        "ring" => popup(file("rare_ring.txt"), Mode::Normal),
        "sceptre" => popup(file("rare_sceptre_crafted.txt"), Mode::Normal),
        "normal" => popup(file("normal_bow.txt"), Mode::Normal),
        "magic" => popup(file("magic_jewel.txt"), Mode::Normal),
        "gem" => popup(file("skill_gem_corrupted.txt"), Mode::Normal),
        "currency" => popup(file("currency_vaal_orb.txt"), Mode::Normal),
        "exchange" => popup(file("currency_vaal_orb.txt"), Mode::NoScout),
        "loading" => popup(file("rare_ring.txt"), Mode::Stall),
        "empty" => popup(file("rare_ring.txt"), Mode::Empty),
        "error" => popup(file("rare_ring.txt"), Mode::Error),
        "limited" => popup(file("rare_ring.txt"), Mode::RateLimited),
        "settings" => Scene {
            surface: Surface::Settings,
            item: None,
            mock: Mode::Normal,
        },
        "toast" => Scene {
            surface: Surface::Toast,
            item: None,
            mock: Mode::Normal,
        },
        other => match other.strip_prefix("item:") {
            Some(path) => popup(Some(PathBuf::from(path)), Mode::Normal),
            None => bail!("unknown scene `{other}`; try one of {SCENES:?} or item:<path>"),
        },
    })
}

struct Preview {
    app: QuickModeApp,
    ctx: egui::Context,
    surface: Surface,
    events: Vec<egui::Event>,
    modifiers: egui::Modifiers,
    painter: raster::Painter,
    start: Instant,
    height: u32,
    last: Vec<egui::ClippedPrimitive>,
}

impl Preview {
    fn new(
        scene: &Scene,
        config: Config,
        hotkey_rx: std::sync::mpsc::Receiver<Hotkey>,
    ) -> Result<Self> {
        let base = mock::serve(scene.mock)?;
        let rt = tokio::runtime::Runtime::new()?;
        let impersonate = Arc::new(RwLock::new(trade_api::ImpersonateSettings {
            enabled: false,
            cf_clearance: None,
        }));
        let transport = trade_api::ImpersonateTransport::new(
            trade_api::ReqwestTransport::new("ui-preview")?,
            Arc::clone(&impersonate),
        )?;
        let (stats, items, currencies) = rt
            .block_on(trade_api::fetch_definitions(&transport, &base))
            .context("loading definitions")?;
        let leagues = rt.block_on(trade_api::fetch_leagues(&transport, &base))?;
        let mut client_config = trade_api::ClientConfig::new(&config.league);
        client_config.base_url.clone_from(&base);
        client_config.scout_base_url.clone_from(&base);
        client_config.estimate_base_url = base;
        let client = Arc::new(trade_api::TradeClient::new(
            transport,
            client_config,
            stats,
            items,
            currencies,
        ));
        let hotkeys = HotkeyHandle::detached(&config);
        let app = QuickModeApp::new(
            rt,
            client,
            config,
            leagues,
            hotkey_rx,
            None,
            hotkeys,
            impersonate,
        );
        let ctx = egui::Context::default();
        ui::install_loaders(&ctx);
        ui::configure_style(&ctx);
        Ok(Preview {
            app,
            ctx,
            surface: scene.surface,
            events: Vec::new(),
            modifiers: egui::Modifiers::default(),
            painter: raster::Painter::default(),
            start: Instant::now(),
            height: MIN_HEIGHT,
            last: Vec::new(),
        })
    }

    fn width(&self) -> u32 {
        match self.surface {
            Surface::Popup => self.app.surface_width(),
            Surface::Settings => ui::SETTINGS_WIDTH,
            Surface::Toast => ui::TOAST_WIDTH,
        }
    }

    fn frame(&mut self) {
        let width = self.width() as f32;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, LAYOUT_HEIGHT),
            )),
            events: std::mem::take(&mut self.events),
            focused: true,
            modifiers: self.modifiers,
            time: Some(self.start.elapsed().as_secs_f64()),
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        self.app.pump(&ctx);
        let (fill, stroke) = (self.app.overlay_fill(), self.app.overlay_stroke());
        let mut measured = 0.0;
        let mut grabbed = false;
        let app = &mut self.app;
        let surface = self.surface;
        let full = ctx.run(input, |c| {
            let frame = ui::show_surface(c, width, fill, stroke, |ui| match surface {
                Surface::Popup => app.content(ui),
                Surface::Settings => app.settings_content(ui),
                Surface::Toast => app.toast_content(ui),
            });
            measured = frame.height;
            grabbed = frame.grabbed;
        });
        self.height = (measured.ceil() as u32).clamp(MIN_HEIGHT, MAX_HEIGHT);
        if grabbed {
            eprintln!("app asked to: move the popup");
        }
        self.painter.update_textures(&full.textures_delta);
        self.last = ctx.tessellate(full.shapes, full.pixels_per_point);
        for what in self.app_requests() {
            eprintln!("app asked to: {what}");
        }
    }

    fn app_requests(&mut self) -> Vec<&'static str> {
        [
            (self.app.take_close_request(), "close popup"),
            (self.app.take_settings_request(), "open settings"),
            (self.app.take_settings_close_request(), "close settings"),
            (self.app.take_quit_request(), "quit"),
        ]
        .into_iter()
        .filter_map(|(on, what)| on.then_some(what))
        .collect()
    }

    fn run_for(&mut self, time: Duration) {
        let end = Instant::now() + time;
        loop {
            self.frame();
            if Instant::now() >= end {
                break;
            }
            std::thread::sleep(FRAME);
        }
    }

    fn pointer(&mut self, pos: egui::Pos2) {
        self.events.push(egui::Event::PointerMoved(pos));
        self.frame();
        self.frame();
    }

    fn button(&mut self, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
        self.events.push(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: self.modifiers,
        });
        self.frame();
    }

    fn click(&mut self, pos: egui::Pos2, button: egui::PointerButton) {
        self.pointer(pos);
        self.button(pos, button, true);
        self.button(pos, button, false);
    }

    fn key(&mut self, name: &str) -> Result<()> {
        let key = egui::Key::from_name(name).with_context(|| format!("unknown key `{name}`"))?;
        for pressed in [true, false] {
            self.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: self.modifiers,
            });
            self.frame();
        }
        Ok(())
    }

    fn op(&mut self, op: &str, hotkey: &Sender<Hotkey>) -> Result<()> {
        let (kind, arg) = op.split_once(':').unwrap_or((op, ""));
        match kind {
            "hover" => {
                let p = point(arg)?;
                self.pointer(p);
                self.run_for(Duration::from_millis(900));
            }
            "click" => {
                self.click(point(arg)?, egui::PointerButton::Primary);
                self.run_for(Duration::from_millis(300));
            }
            "rclick" => {
                self.click(point(arg)?, egui::PointerButton::Secondary);
                self.run_for(Duration::from_millis(300));
            }
            "drag" => {
                let (a, b) = arg.split_once('>').context("drag:x,y>x,y")?;
                let (a, b) = (point(a)?, point(b)?);
                self.pointer(a);
                self.button(a, egui::PointerButton::Primary, true);
                self.pointer(a.lerp(b, 0.5));
                self.pointer(b);
                self.button(b, egui::PointerButton::Primary, false);
                self.run_for(Duration::from_millis(200));
            }
            "scroll" => {
                let v: Vec<f32> = numbers(arg)?;
                let [x, y, dy] = v[..] else {
                    bail!("scroll:x,y,dy")
                };
                self.pointer(egui::pos2(x, y));
                self.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, dy),
                    modifiers: self.modifiers,
                });
                self.run_for(Duration::from_millis(400));
            }
            "text" => {
                self.events.push(egui::Event::Text(arg.to_string()));
                self.run_for(Duration::from_millis(100));
            }
            "key" => self.key(arg)?,
            "mods" => {
                self.modifiers = egui::Modifiers {
                    ctrl: arg.contains("ctrl"),
                    command: arg.contains("ctrl"),
                    alt: arg.contains("alt"),
                    shift: arg.contains("shift"),
                    mac_cmd: false,
                };
                let _ = hotkey.send(Hotkey::Mods {
                    ctrl: self.modifiers.ctrl,
                    alt: self.modifiers.alt,
                });
                self.frame();
            }
            "wait" => self.run_for(Duration::from_millis(arg.parse()?)),
            _ => bail!("unknown step `{op}`"),
        }
        Ok(())
    }

    fn save(&self, out: &std::path::Path, bare: bool) -> Result<()> {
        let image = self
            .painter
            .paint(&self.last, self.width(), self.height, bare);
        image
            .save(out)
            .with_context(|| format!("writing {}", out.display()))?;
        println!("{} ({}x{})", out.display(), self.width(), self.height);
        Ok(())
    }
}

fn numbers(s: &str) -> Result<Vec<f32>> {
    s.split(',')
        .map(|n| {
            n.trim()
                .parse::<f32>()
                .with_context(|| format!("bad number `{n}`"))
        })
        .collect()
}

fn point(s: &str) -> Result<egui::Pos2> {
    let [x, y] = numbers(s)?[..] else {
        bail!("expected x,y, got `{s}`")
    };
    Ok(egui::pos2(x, y))
}

fn render(
    name: &str,
    out: &std::path::Path,
    steps: &[String],
    theme: Option<&str>,
    bare: bool,
) -> Result<()> {
    let scene = scene(name)?;
    let mut config = Config {
        league: "Standard".to_string(),
        league_pinned: true,
        ..Config::default()
    };
    if let Some(path) = theme {
        config.theme = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    }
    let (tx, rx) = channel();
    let mut preview = Preview::new(&scene, config, rx)?;
    preview.run_for(Duration::from_millis(50));
    match name {
        "reading" => tx.send(Hotkey::CopyStarted)?,
        "missed" => tx.send(Hotkey::Missed)?,
        "notitem" => tx.send(Hotkey::Item {
            text: "just some text".to_string(),
        })?,
        _ => {}
    }
    if let Some(path) = &scene.item {
        let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
        tx.send(Hotkey::Item { text })?;
    }
    preview.run_for(Duration::from_millis(1500));
    for step in steps {
        preview.op(step, &tx)?;
    }
    preview.save(out, bare)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut positional, mut steps, mut theme, mut bare) = (Vec::new(), Vec::new(), None, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--step" => steps.push(args.next().context("--step needs a value")?),
            "--theme" => theme = Some(args.next().context("--theme needs a file")?),
            "--bare" => bare = true,
            _ => positional.push(arg),
        }
    }
    match &positional[..] {
        [all, dir] if all == "all" => {
            std::thread::scope(|s| {
                let jobs: Vec<_> = SCENES
                    .iter()
                    .map(|name| {
                        let out = PathBuf::from(dir).join(format!("{name}.png"));
                        let theme = theme.as_deref();
                        s.spawn(move || render(name, &out, &[], theme, bare))
                    })
                    .collect();
                jobs.into_iter()
                    .try_for_each(|j| j.join().expect("scene thread panicked"))
            })
        }
        [name, out] => render(name, &PathBuf::from(out), &steps, theme.as_deref(), bare),
        _ => bail!("usage: ui-preview <scene|all> <out.png|dir> [--step hover:x,y]... [--theme file.json] [--bare]\nscenes: {SCENES:?} or item:<path>\nsteps: hover:x,y click:x,y rclick:x,y drag:x,y>x,y scroll:x,y,dy text:abc key:Enter mods:ctrl,alt wait:ms"),
    }
}
