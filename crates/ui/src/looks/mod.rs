mod common;
mod dial;
pub(crate) mod direct_keys;
mod floating;
mod ledger;
mod market;
mod picker;
mod strip;
mod trade_site;
mod two_pane;
mod which;

pub(crate) use common::actions::run_chat_macro;
pub(crate) use common::icons::retain_icons;
pub(crate) use common::updates::Updates;

use egui::{Area, Context, Id, Pos2, Response, Sense};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::View;
use crate::QuickModeApp;
use common::icons::IconRegistry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Popup,
    Settings,
    Toast,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Market,
    TradeSite,
    TwoPane,
    Strip,
    Ledger,
    Dial,
    Floating,
}

struct Design {
    id: &'static str,
    name: &'static str,
    line: &'static str,
    picture: &'static [u8],
    style: fn(&Context),
    width: fn(&QuickModeApp, Surface) -> u32,
    show: fn(&mut QuickModeApp, &Context, Surface, f32) -> SurfaceFrame,
    // Set: opens in the upper third and grows downwards. Unset: opens centred.
    resting_height: Option<u32>,
}

impl Look {
    pub const ALL: [Look; 7] = [
        Look::Market,
        Look::TradeSite,
        Look::TwoPane,
        Look::Strip,
        Look::Ledger,
        Look::Dial,
        Look::Floating,
    ];

    fn design(self) -> &'static Design {
        match self {
            Look::Market => &market::DESIGN,
            Look::TradeSite => &trade_site::DESIGN,
            Look::TwoPane => &two_pane::DESIGN,
            Look::Strip => &strip::DESIGN,
            Look::Ledger => &ledger::DESIGN,
            Look::Dial => &dial::DESIGN,
            Look::Floating => &floating::DESIGN,
        }
    }

    pub fn id(self) -> &'static str {
        self.design().id
    }

    pub fn is_retired(id: &str) -> bool {
        id.trim().eq_ignore_ascii_case("tooltip")
    }

    pub fn from_id(id: &str) -> Option<Self> {
        if Look::is_retired(id) {
            return Some(Look::TradeSite);
        }
        let id = id.trim();
        Look::ALL
            .into_iter()
            .find(|look| look.id().eq_ignore_ascii_case(id))
    }

    fn label(self) -> String {
        format!("Look: {}", self.design().name)
    }
}

impl Serialize for Look {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for Look {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let look = value.as_str().and_then(Look::from_id);
        if look.is_none() {
            tracing::warn!(%value, "unknown look in config.json; using the default");
        }
        Ok(look.unwrap_or_default())
    }
}

const LOOK_TIP: &str = "Choose your look";

struct Screens<'a, T> {
    app: &'a mut QuickModeApp,
    theme: T,
}

#[derive(Default)]
pub(crate) struct States {
    dial: dial::State,
    floating: floating::State,
    ledger: ledger::State,
    market: market::State,
    strip: strip::State,
    trade_site: trade_site::State,
    two_pane: two_pane::State,
    tallest: Option<f32>,
}

impl States {
    fn tallest(&self) -> f32 {
        self.tallest.unwrap_or(1300.0)
    }

    pub(crate) fn popped(&mut self) {
        self.floating.shown();
        self.market.let_go();
    }

    pub(crate) fn item_copied(&mut self) {
        self.two_pane.view = two_pane::View::default();
    }

    pub(crate) fn next_item(&mut self) {
        self.ledger.next_item();
        self.market.next_item();
    }
}

pub struct SurfaceFrame {
    pub height: f32,
    pub grabbed: bool,
    // The parts that take the mouse; empty means all of it.
    pub solid: Vec<egui::Rect>,
}

impl SurfaceFrame {
    fn of(surface: &Response) -> Self {
        let grabbed = surface.dragged_by(egui::PointerButton::Primary)
            && surface.ctx.input(|i| i.pointer.is_decidedly_dragging());
        SurfaceFrame {
            height: surface.rect.height(),
            grabbed,
            solid: Vec::new(),
        }
    }
}

fn surface_area() -> Area {
    Area::new(Id::unique("surface"))
        .fixed_pos(Pos2::ZERO)
        .sense(Sense::drag())
}

#[derive(Clone, Copy, PartialEq)]
enum Dress {
    Look(Look),
    Picker,
    DirectKeys,
    Which,
}

fn wear(ctx: &Context, wanted: Dress) -> bool {
    let worn = Id::unique("dress");
    let last = ctx.data(|d| d.get_temp::<Dress>(worn));
    if last == Some(wanted) {
        return false;
    }
    let kept = Id::unique("kept for the way back");
    let back = ctx
        .data(|d| d.get_temp::<(Dress, egui::Memory)>(kept))
        .filter(|(dress, _)| *dress == wanted);
    let keep = last
        .filter(|_| wanted == Dress::DirectKeys)
        .map(|last| (last, ctx.memory(Clone::clone)));
    let icons = ctx.data(|d| d.get_temp::<IconRegistry>(Id::NULL));
    ctx.memory_mut(|m| *m = back.map_or_else(egui::Memory::default, |(_, memory)| memory));
    ctx.clear_animations();
    match wanted {
        Dress::Look(look) => (look.design().style)(ctx),
        Dress::Picker | Dress::DirectKeys | Dress::Which => picker::configure_style(ctx),
    }
    ctx.data_mut(|d| {
        d.insert_temp(worn, wanted);
        if let Some(keep) = keep {
            d.insert_temp(kept, keep);
        }
        if let Some(icons) = icons {
            d.insert_temp(Id::NULL, icons);
        }
    });
    true
}

impl QuickModeApp {
    fn dress_for(&self, surface: Surface) -> Dress {
        if surface == Surface::Settings && self.picking_look {
            Dress::Picker
        } else if surface == Surface::Settings && self.asking_direct_keys.is_some() {
            Dress::DirectKeys
        } else if surface == Surface::Popup && self.unnamed.is_some() {
            Dress::Which
        } else {
            Dress::Look(self.config.look)
        }
    }

    // Call before each pass: a changed look wipes the context's memory.
    pub fn dress(&self, ctx: &Context, surface: Surface) -> bool {
        wear(ctx, self.dress_for(surface))
    }

    pub fn show(&mut self, ctx: &Context, surface: Surface, width: f32) -> SurfaceFrame {
        common::coins::share(ctx, &self.client);
        match self.dress_for(surface) {
            Dress::Look(look) => (look.design().show)(self, ctx, surface, width),
            Dress::Picker => picker::show(self, ctx, width),
            Dress::DirectKeys => direct_keys::show(self, ctx, width),
            Dress::Which => which::show(self, ctx, width),
        }
    }

    pub fn surface_width(&self, surface: Surface) -> u32 {
        match self.dress_for(surface) {
            Dress::Look(look) => (look.design().width)(self, surface),
            Dress::Picker => picker::WIDTH,
            Dress::DirectKeys => direct_keys::WIDTH,
            Dress::Which => which::width(self.unnamed.as_ref().map_or(0, |u| u.names.len())),
        }
    }

    pub fn resting_height(&self) -> Option<u32> {
        self.config.look.design().resting_height
    }

    // Call before `show`: how tall a surface can be and still be on screen.
    pub fn limit_height(&mut self, tallest: f32) {
        self.looks.tallest = Some(tallest);
    }

    // Set: the popup's top edge stays where it is, with room for this height below it.
    pub fn held_height(&self) -> Option<f32> {
        self.looks.market.held_height()
    }

    pub fn open_look_picker(&mut self) {
        self.picking_look = true;
        self.recording_hotkey = None;
        self.settings_requested = true;
    }

    pub(crate) fn pick_look(&mut self, look: Look, ctx: &Context) {
        let changed = look != self.config.look;
        self.config.set_look(look);
        if changed {
            self.look_changed(ctx);
        }
        self.save_settings(None);
    }

    pub(crate) fn look_changed(&mut self, ctx: &Context) {
        self.looks = States::default();
        // Only the Market look can show and undo them.
        self.drop_advice();
        self.forget_all_imagined(ctx);
        self.view = View::Item;
        tracing::info!(look = self.config.look.id(), "look changed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_unknown_ones_are_refused() {
        for look in Look::ALL {
            assert_eq!(Look::from_id(look.id()), Some(look));
        }
        assert_eq!(Look::from_id(" Two-Pane "), Some(Look::TwoPane));
        assert_eq!(Look::from_id(" Tooltip "), Some(Look::TradeSite));
        assert_eq!(Look::from_id("d"), None);
        assert_eq!(Look::default(), Look::Market);
    }

    #[test]
    fn the_keyboard_page_leads_back_to_the_same_place() {
        let ctx = Context::default();
        let tab = Id::unique("tab");
        let look = Dress::Look(Look::Market);
        wear(&ctx, look);
        ctx.data_mut(|d| d.insert_temp(tab, 3));
        wear(&ctx, Dress::DirectKeys);
        assert_eq!(ctx.data(|d| d.get_temp::<i32>(tab)), None);
        wear(&ctx, look);
        assert_eq!(ctx.data(|d| d.get_temp::<i32>(tab)), Some(3));
        wear(&ctx, Dress::DirectKeys);
        wear(&ctx, Dress::Look(Look::Dial));
        assert_eq!(ctx.data(|d| d.get_temp::<i32>(tab)), None);
    }

    #[test]
    fn changing_dress_leaves_no_trace_of_the_last_one() {
        let ctx = Context::default();
        let leftover = Id::unique("scroll offset");
        let icons = |ctx: &Context| ctx.data(|d| d.get_temp::<IconRegistry>(Id::NULL)).is_some();
        ctx.data_mut(|d| d.insert_temp(Id::NULL, IconRegistry::default()));
        let looks = Look::ALL.map(Dress::Look);
        for dress in looks.into_iter().chain([Dress::Picker, looks[0]]) {
            ctx.data_mut(|d| d.insert_temp(leftover, 40.0_f32));
            assert!(wear(&ctx, dress));
            assert!(!wear(&ctx, dress));
            assert_eq!(ctx.data(|d| d.get_temp::<f32>(leftover)), None);
            assert!(icons(&ctx));

            let fresh = Context::default();
            wear(&fresh, dress);
            assert_eq!(
                format!("{:?}", ctx.global_style()),
                format!("{:?}", fresh.global_style())
            );
        }
    }
}
