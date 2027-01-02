//! Renders the real UI to PNGs with canned trade data. Run it through `run.sh` beside this file.

#![allow(clippy::many_single_char_names)]

mod mock;
mod raster;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use mock::{Mode, Scan, Trouble};
use ui::config::Config;
use ui::{Hotkey, HotkeyHandle, Look, QuickModeApp, Surface};

const LAYOUT_HEIGHT: f32 = 1600.0;
const MIN_HEIGHT: u32 = 80;
const MAX_HEIGHT: u32 = 1300;
const FRAME: Duration = Duration::from_millis(16);
const ITEMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../parser/tests/items");

const PATHS: &str = "item:<path>, craft:<path>, craftwait:<path>, craftaway:<path>";

const SCENES: &[&str] = &[
    "idle",
    "reading",
    "missed",
    "rare",
    "ring",
    "unidentified",
    "sceptre",
    "normal",
    "magic",
    "gem",
    "currency",
    "exchange",
    "loading",
    "empty",
    "error",
    "limited",
    "notitem",
    "settings",
    "looks",
    "toast",
    "unpriced",
    "pageslow",
    "pagefail",
    "pageunpriced",
    "pagelimited",
    "craft",
    "craftwait",
    "craftaway",
];

fn usual_steps(scene: &str) -> &'static [&'static str] {
    match scene.split(':').next().unwrap_or_default() {
        "craft" => &["press:ask-advisor", "wait:8000"],
        "craftwait" | "craftaway" => &["press:ask-advisor", "wait:4500"],
        _ => &[],
    }
}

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
    let second_page = |trouble| popup(file("rare_ring.txt"), Mode::SecondPage(trouble));
    Ok(match name {
        "idle" | "reading" | "missed" | "notitem" => popup(None, Mode::Normal),
        "rare" => popup(file("rare_gloves_fractured.txt"), Mode::Normal),
        "unidentified" => popup(file("unique_jewel_unidentified.txt"), Mode::Normal),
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
        "unpriced" => popup(file("rare_ring.txt"), Mode::FirstUnpriced),
        "pageslow" => second_page(Trouble::Slow),
        "pagefail" => second_page(Trouble::FailsOnce),
        "pageunpriced" => second_page(Trouble::Unpriced),
        "pagelimited" => second_page(Trouble::Limited),
        "settings" | "looks" => Scene {
            surface: Surface::Settings,
            item: None,
            mock: Mode::Normal,
        },
        "toast" => Scene {
            surface: Surface::Toast,
            item: None,
            mock: Mode::Normal,
        },
        other => {
            let (kind, path) = other.split_once(':').unwrap_or((other, ""));
            let open = file("rare_helmet_open_prefixes.txt");
            let own = (!path.is_empty()).then(|| PathBuf::from(path));
            let mock = match kind {
                "item" if own.is_some() => Mode::Normal,
                "craft" => Mode::Crafting(Scan::Finishes),
                "craftwait" => Mode::Crafting(Scan::Waits),
                "craftaway" => Mode::Crafting(Scan::TurnedAway),
                _ => bail!("unknown scene `{other}`; try one of {SCENES:?} or {PATHS}"),
            };
            popup(own.or(open), mock)
        }
    })
}

// Like the overlay, every surface has its own egui context.
struct Screen {
    ctx: egui::Context,
    painter: raster::Painter,
    last: Vec<egui::ClippedPrimitive>,
    size: (u32, u32),
}

impl Screen {
    fn new(icons: bool) -> Self {
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
        if icons {
            ui::install_loaders(&ctx);
        }
        Screen {
            ctx,
            painter: raster::Painter::default(),
            last: Vec::new(),
            size: (0, MIN_HEIGHT),
        }
    }
}

struct Preview {
    app: QuickModeApp,
    screens: [Screen; 3],
    surface: Surface,
    events: Vec<egui::Event>,
    modifiers: egui::Modifiers,
    clock: Duration,
    next_frame: Duration,
    tallest: u32,
}

impl Preview {
    fn new(
        scene: &Scene,
        config: Config,
        hotkey_rx: std::sync::mpsc::Receiver<Hotkey>,
        options: &Options,
    ) -> Result<Self> {
        let base = mock::serve(scene.mock, options.art)?;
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
        client_config.market_base_url = format!("{base}/market");
        client_config.names_base_url.clone_from(&base);
        client_config.estimate_base_url = base;
        let client = Arc::new(trade_api::TradeClient::new(
            transport,
            client_config,
            stats,
            items,
            currencies,
        ));
        client.set_poesessid(config.poesessid.clone());
        let hotkeys = HotkeyHandle::detached(&config);
        let mut app = QuickModeApp::new(
            rt,
            client,
            config,
            leagues,
            hotkey_rx,
            None,
            hotkeys,
            impersonate,
        );
        if let Some(version) = &options.update {
            app.offer_update(version.clone());
        }
        if let Some(mods) = mock::saved_mods() {
            app.offer_mods(mods);
        }
        if let Some(icons) = mock::saved_icons().filter(|_| options.icons) {
            app.offer_icons(icons);
        }
        Ok(Preview {
            app,
            screens: [(); 3].map(|()| Screen::new(options.icons)),
            surface: scene.surface,
            events: Vec::new(),
            modifiers: egui::Modifiers::default(),
            clock: Duration::ZERO,
            next_frame: Duration::ZERO,
            tallest: options.screen.min(MAX_HEIGHT),
        })
    }

    fn screen(&self) -> &Screen {
        &self.screens[self.surface as usize]
    }

    fn frame(&mut self) {
        self.clock += FRAME;
        self.app.pump(&self.screens[Surface::Popup as usize].ctx);
        self.answer_requests();
        let surface = self.surface;
        let width = self.app.surface_width(surface);
        if self.screens[surface as usize].ctx.input(|i| i.modifiers) != self.modifiers {
            let changed = egui::Event::ModifiersChanged(self.modifiers);
            self.events.insert(0, changed);
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width as f32, LAYOUT_HEIGHT),
            )),
            events: std::mem::take(&mut self.events),
            focused: true,
            time: Some(self.clock.as_secs_f64()),
            ..Default::default()
        };
        let app = &mut self.app;
        let screen = &mut self.screens[surface as usize];
        app.dress(&screen.ctx, surface);
        app.limit_height(self.tallest as f32);
        let mut measured = 0.0;
        let mut grabbed = false;
        let mut full = screen.ctx.run_pass(input, |c| {
            let frame = app.show(c, surface, width as f32);
            measured = frame.height;
            grabbed = frame.grabbed;
        });
        let height = (measured.ceil() as u32).clamp(MIN_HEIGHT, MAX_HEIGHT);
        screen.size = (width, height);
        if grabbed {
            eprintln!("app asked to: move the popup");
        }
        screen.painter.update_textures(&mut full.textures_delta);
        screen.last = screen.ctx.tessellate(full.shapes, full.pixels_per_point);
        self.next_frame = full
            .viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
    }

    fn turn_to(&mut self, surface: Surface) {
        if surface == self.surface {
            return;
        }
        let gone = egui::RawInput {
            events: vec![egui::Event::PointerGone],
            ..Default::default()
        };
        let left = &mut self.screens[self.surface as usize];
        let mut full = left.ctx.run_pass(gone, |_| {});
        left.painter.update_textures(&mut full.textures_delta);
        self.surface = surface;
    }

    fn answer_requests(&mut self) {
        if self.app.take_pop_request() && self.surface == Surface::Settings {
            eprintln!("app asked to: show popup");
            self.turn_to(Surface::Popup);
        }
        if self.app.take_close_request() {
            eprintln!("app asked to: close popup");
        }
        if self.app.take_settings_request() {
            eprintln!("app asked to: open settings");
            self.turn_to(Surface::Settings);
        }
        if self.app.take_settings_close_request() {
            eprintln!("app asked to: close settings");
        }
        if self.app.take_quit_request() {
            eprintln!("app asked to: quit");
        }
    }

    fn run_for(&mut self, time: Duration) {
        for _ in 0..time.div_duration_f32(FRAME).ceil() as u32 {
            self.frame();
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

    fn op(&mut self, op: &str, hotkey: &Sender<Hotkey>, out: &Path) -> Result<()> {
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
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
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
            "game" => {
                let event = match arg {
                    "copy" => Hotkey::CopyStarted,
                    "missed" => Hotkey::Missed,
                    "settings" => Hotkey::OpenSettings,
                    path => Hotkey::Item {
                        text: std::fs::read_to_string(PathBuf::from(ITEMS).join(path))?,
                    },
                };
                let _ = hotkey.send(event);
                self.run_for(Duration::from_millis(300));
            }
            "badconfig" => {
                let error = "expected `,` or `}` at line 12 column 3".to_string();
                hotkey.send(Hotkey::ConfigReloaded(Box::new((Err(error), 0))))?;
                self.run_for(Duration::from_millis(100));
            }
            "looks" => {
                self.app.open_look_picker();
                self.run_for(Duration::from_millis(300));
            }
            "reload" => {
                std::fs::copy(arg, Config::path())?;
                self.run_for(Duration::from_millis(1500));
            }
            "saved" => {
                std::fs::copy(Config::path(), out.with_file_name(arg))?;
            }
            "shot" => self.save(&out.with_file_name(arg), raster::Backdrop::Game, None)?,
            "press" => {
                let button = self.screen().ctx.read_response(egui::Id::unique(arg));
                let button = button.with_context(|| format!("no `{arg}` on screen"))?;
                self.click(button.rect.center(), egui::PointerButton::Primary);
                self.run_for(Duration::from_millis(300));
            }
            "wait" => self.run_for(Duration::from_millis(arg.parse()?)),
            _ => bail!("unknown step `{op}`"),
        }
        Ok(())
    }

    fn save(&self, out: &Path, backdrop: raster::Backdrop, fit: Option<(u32, u32)>) -> Result<()> {
        let screen = self.screen();
        let (width, height) = screen.size;
        let mut image = screen.painter.paint(&screen.last, width, height, backdrop);
        if let Some((w, h)) = fit {
            let scale = (w as f32 / width as f32).min(h as f32 / height as f32);
            let side = |n: u32| (n as f32 * scale).round() as u32;
            let filter = image::imageops::FilterType::Lanczos3;
            image = image::imageops::resize(&image, side(width), side(height), filter);
        }
        image
            .save(out)
            .with_context(|| format!("writing {}", out.display()))?;
        let next = match self.next_frame {
            Duration::MAX => "idle".to_string(),
            soon => format!("next frame in {soon:.1?}"),
        };
        println!("{} ({width}x{height}, {next})", out.display());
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

struct Options {
    theme: Option<String>,
    config: Option<String>,
    look: Option<String>,
    update: Option<String>,
    icons: bool,
    art: bool,
    backdrop: raster::Backdrop,
    fit: Option<(u32, u32)>,
    screen: u32,
}

impl Options {
    fn config(&self) -> Result<Config> {
        let base = match &self.config {
            Some(path) => Config::read_from(Path::new(path))?.context("no such config file")?,
            None => Config::default(),
        };
        let mut config = Config {
            league: "Standard".to_string(),
            league_pinned: true,
            ..base
        };
        if let Some(id) = &self.look {
            config.set_look(Look::from_id(id).with_context(|| {
                let known = Look::ALL.map(Look::id).join(", ");
                format!("unknown look `{id}`; try one of {known}")
            })?);
        }
        if let Some(path) = &self.theme {
            config.theme = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        }
        Ok(config)
    }
}

fn render(name: &str, out: &Path, steps: &[String], options: &Options) -> Result<()> {
    let scene = scene(name)?;
    let (tx, rx) = channel();
    let mut preview = Preview::new(&scene, options.config()?, rx, options)?;
    if steps.iter().any(|s| s.starts_with("reload:")) {
        std::fs::create_dir_all(Config::path().parent().context("no config directory")?)?;
        ui::spawn_config_watcher(preview.screen().ctx.clone(), tx.clone());
    }
    if name == "looks" {
        preview.app.open_look_picker();
    }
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
    let usual = usual_steps(name).iter().map(ToString::to_string);
    let usual: Vec<String> = usual.filter(|_| steps.is_empty()).collect();
    for step in steps.iter().chain(&usual) {
        preview.op(step, &tx, out)?;
    }
    preview.save(out, options.backdrop, options.fit)
}

const USAGE: &str = "usage: run.sh <scene|all> <out.png|dir> [--step hover:x,y]... [--look id] \
[--theme file.json] [--config file.json] [--no-icons] [--no-art] [--backdrop game|dark|light|noise|bare] [--fit WxH] \
[--screen height]
steps: hover:x,y click:x,y rclick:x,y drag:x,y>x,y scroll:x,y,dy text:abc key:Enter \
press:ask-advisor mods:ctrl,alt \
game:copy|missed|settings|<item.txt> looks: badconfig: reload:<config.json> saved:<copy.json> \
shot:<name.png> wait:ms";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut positional, mut steps) = (Vec::new(), Vec::new());
    let mut options = Options {
        theme: None,
        config: None,
        look: None,
        update: None,
        icons: true,
        art: true,
        backdrop: raster::Backdrop::Game,
        fit: None,
        screen: MAX_HEIGHT,
    };
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .with_context(|| format!("{arg} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--step" => steps.push(value()?),
            "--theme" => options.theme = Some(value()?),
            "--config" => options.config = Some(value()?),
            "--look" => options.look = Some(value()?),
            "--update" => options.update = Some(value()?),
            "--no-icons" => options.icons = false,
            "--no-art" => options.art = false,
            "--bare" => options.backdrop = raster::Backdrop::Bare,
            "--backdrop" => {
                options.backdrop = raster::Backdrop::from_name(&value()?).context(USAGE)?;
            }
            "--screen" => options.screen = value()?.parse()?,
            "--fit" => {
                let size = value()?;
                let (w, h) = size.split_once('x').context("--fit WxH")?;
                options.fit = Some((w.parse()?, h.parse()?));
            }
            _ => positional.push(arg),
        }
    }
    match &positional[..] {
        [all, dir] if all == "all" => std::thread::scope(|s| {
            let jobs: Vec<_> = SCENES
                .iter()
                .map(|name| {
                    let out = PathBuf::from(dir).join(format!("{name}.png"));
                    let (steps, options) = (&steps, &options);
                    s.spawn(move || render(name, &out, steps, options))
                })
                .collect();
            jobs.into_iter()
                .try_for_each(|j| j.join().expect("scene thread panicked"))
        }),
        [name, out] => render(name, &PathBuf::from(out), &steps, &options),
        _ => bail!("{USAGE}\nscenes: {SCENES:?} or {PATHS}"),
    }
}
