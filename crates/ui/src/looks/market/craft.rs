use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align2, Color32, Context, Galley, Id, Key, Modifiers, Rect, Sense, TextureId, Ui,
    Vec2,
};
use egui_phosphor::fill as ph;
use trade_api::Affix;

use super::super::common::dropdown;
use super::filters::ROW_H;
use super::kit::{
    self, bar_at, caps, dim, elided, entry, fitted_lines, galley, icon_button, mix, plain,
    put_galley, runs, strip, tip, tip_beside, well_at, write, Entry, Glow, IconButton, ASH, CREAM,
    SOOT, TAN, VALUE,
};
use super::origin::{capitalised, without_roll_ranges};
use super::Screens;
use crate::craft::{Choice, Outcome, RowCraft, Slot, Tier};
use crate::model::fmt_figure;

pub(super) const IMAGINED: Color32 = Color32::from_rgb(0xff, 0x9c, 0xc6);
pub(super) const CRAFT_W: f32 = 27.0;
pub(super) const COMPARISON_H: f32 = 40.0;
const ENTRY_H: f32 = 30.0;
const LIST_H: f32 = 10.0 * ENTRY_H;
const HEAD_H: f32 = 30.0;
const SEARCH_H: f32 = 32.0;
const CHIP: Vec2 = vec2(23.0, 20.0);
const MINUTE: Duration = Duration::from_mins(1);
const CHIP_GAP: f32 = 24.0;
const PADDING: f32 = 6.0;

type Figure = (TextureId, Arc<Galley>);

pub(super) enum Act {
    Open(RowCraft),
    Forget(usize),
    Tier(usize, usize),
}

fn craft_spot(row: Rect) -> Rect {
    let at = pos2(row.right() - CRAFT_W * 0.5, row.center().y);
    Rect::from_center_size(at, Vec2::splat(22.0))
}

fn mod_line(m: &parser::Modifier) -> String {
    let lines = m.stats.iter().map(|s| without_roll_ranges(s));
    lines.collect::<Vec<_>>().join(", ")
}

fn ago(minutes: u64) -> String {
    match minutes / 60 {
        0 => format!("({minutes} min ago)"),
        hours => format!("({hours} h ago)"),
    }
}

fn name_of(affix: Affix) -> &'static str {
    match affix {
        Affix::Prefix => "prefix",
        Affix::Suffix => "suffix",
    }
}

pub(super) fn tier_tag(affix: Affix, tier: u32) -> String {
    let slot = match affix {
        Affix::Prefix => 'P',
        Affix::Suffix => 'S',
    };
    format!("{slot}{tier}")
}

pub(super) fn offer_ink(hot: bool) -> Color32 {
    if hot {
        CREAM
    } else {
        mix(IMAGINED, TAN, 0.25)
    }
}

fn tier_help(tier: &Tier) -> String {
    let need = if tier.reachable {
        format!("Item level {} or more", tier.level)
    } else {
        format!("Needs item level {}, higher than this item's", tier.level)
    };
    format!(
        "Tier {}, \"{}\"\n{}\n{need}",
        tier.number(),
        tier.name(),
        tier.text
    )
}

impl Screens<'_> {
    pub(super) fn craft_button(
        &self,
        ui: &mut Ui,
        r: Rect,
        id: Id,
        craft: &RowCraft,
    ) -> Option<Act> {
        let r = craft_spot(r);
        let (icon, quiet, help) = match craft {
            RowCraft::None => return None,
            RowCraft::Imagined(at) => return self.forget_button(ui, r, id, *at),
            RowCraft::Swap(_) => (
                ph::ARROWS_LEFT_RIGHT,
                true,
                "See the price with another mod instead of this one",
            ),
            RowCraft::Shared { .. } => (
                ph::STACK,
                false,
                "Several mods add up to this. Change or take off each of them",
            ),
        };
        let b = IconButton {
            icon,
            glow: Glow::Amber,
            enabled: true,
            quiet,
            help: if self.picks_for(craft) { "" } else { help },
        };
        let clicked = icon_button(ui, r, id.with("swap"), &b).clicked();
        clicked.then(|| Act::Open(craft.clone()))
    }

    fn forget_button(&self, ui: &mut Ui, r: Rect, id: Id, at: usize) -> Option<Act> {
        let help = match (self.app.swapped_out(at), self.app.imagined_tiers(at)) {
            (Some(real), _) => format!("Bring back {}", mod_line(real)),
            (None, Some((tier, choice))) => {
                format!("Take off {}", mod_line(&choice.tiers[tier].modifier))
            }
            (None, None) => String::new(),
        };
        let b = IconButton {
            icon: ph::X,
            glow: Glow::Red,
            enabled: true,
            quiet: false,
            help: &help,
        };
        let clicked = icon_button(ui, r, id.with("forget"), &b).clicked();
        clicked.then_some(Act::Forget(at))
    }

    pub(super) fn tier_button(&self, ui: &mut Ui, r: Rect, id: Id, at: usize) -> Option<Act> {
        let (current, choice) = self.app.imagined_tiers(at)?;
        let resp = ui
            .interact(r, id.with("tier"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let list = id.with("tiers");
        let open = egui::Popup::is_id_open(ui.ctx(), list);
        let hot = resp.hovered() || open;
        well_at(ui.painter(), r, hot);
        let tag = tier_tag(choice.affix, choice.tiers[current].number());
        let ink = if hot { CREAM } else { IMAGINED };
        write(
            ui.painter(),
            r.center(),
            Align2::CENTER_CENTER,
            &tag,
            caps(13.0),
            ink,
        );
        if !open {
            tip(&resp, "Choose another tier");
        }
        if resp.clicked() {
            egui::Popup::toggle_id(ui.ctx(), list);
        }
        let mut picked = None;
        dropdown::below(ui, list, &resp, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (i, tier) in choice.tiers.iter().enumerate() {
                if tier_line(ui, tier, i == current) {
                    picked = Some(i);
                }
            }
        });
        picked
            .filter(|tier| *tier != current)
            .map(|tier| Act::Tier(at, tier))
    }

    pub(super) fn craft_act(&mut self, act: Act, ctx: &Context) {
        match act {
            Act::Open(row) if self.picks_for(&row) => self.app.craft.close_picker(),
            Act::Open(row) => self.app.craft.open_row_picker(row),
            Act::Forget(at) => {
                self.app.craft.close_picker();
                self.app.forget_imagined(at, ctx);
            }
            Act::Tier(at, tier) => self.app.set_imagined_tier(at, tier, ctx),
        }
    }

    pub(super) fn add_row(&mut self, ui: &mut Ui) -> Option<Rect> {
        let free: Vec<(Affix, usize)> = [Affix::Prefix, Affix::Suffix]
            .into_iter()
            .map(|affix| (affix, self.app.free_slots(affix)))
            .filter(|(_, n)| *n > 0)
            .collect();
        if free.is_empty() {
            return None;
        }
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
        let gap = 6.0;
        let count = free.len() as f32;
        let w = (area.width() - gap * (count - 1.0)) / count;
        let open = self.app.craft.picker().and_then(|p| p.slot);
        for (i, (affix, n)) in free.into_iter().enumerate() {
            let left = area.left() + i as f32 * (w + gap);
            let r = Rect::from_min_size(pos2(left, area.top()), vec2(w, ROW_H - 1.0));
            let resp = ui
                .interact(r, Id::unique(("add-mod", affix)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let slot = Slot::Free(affix);
            let hot = resp.hovered() || open == Some(slot);
            let p = ui.painter();
            strip(p, r, hot);
            let ink = offer_ink(hot);
            let words = format!("Add a {}", name_of(affix));
            let words = kit::lead(p, r.left_center(), (ph::PLUS, ink), (&words, ink));
            let at = pos2(words.right() + 7.0, r.center().y);
            let left = format!("({n} free)");
            write(p, at, Align2::LEFT_CENTER, &left, plain(13.5), ASH);
            if open != Some(slot) {
                tip(&resp, "See what this item would sell for with one more mod");
            }
            if resp.clicked() {
                if open == Some(slot) {
                    self.app.craft.close_picker();
                } else {
                    self.app.craft.open_picker(slot);
                }
            }
        }
        let slot = self.app.craft.picker()?.slot?;
        matches!(slot, Slot::Free(_)).then_some(area)
    }

    pub(super) fn picker(&mut self, ui: &mut Ui, anchor: Rect) -> Option<Act> {
        let ctx = ui.ctx().clone();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.app.craft.escape_picker();
            return None;
        }
        let step = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (up, down, enter) = (step(Key::ArrowUp), step(Key::ArrowDown), step(Key::Enter));
        let open = self.app.craft.picker_mut()?;
        let opened = std::mem::take(&mut open.opened);
        let (mut slot, row) = (open.slot, open.row.clone());
        let (mut search, mut at) = (open.search.clone(), open.at);
        // A search that finds less must not make the popup jump.
        let mut tallest = open.tallest;
        let list = if slot.is_some() {
            SEARCH_H + LIST_H
        } else {
            0.0
        };
        let tall = HEAD_H + lines_of(&row) as f32 * ENTRY_H + list + 2.0 * PADDING;
        let lowest = self.app.looks.tallest() - 10.0;
        let top = anchor.bottom().min(lowest - tall).max(0.0);
        let (mut picked, mut act) = (None, None);
        let area = egui::Area::new(Id::unique("mod-picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(anchor.left(), top))
            .show(&ctx, |ui| {
                let back = ui.painter().add(egui::Shape::Noop);
                let inner = anchor.width() - 2.0 * PADDING;
                let frame = egui::Frame::NONE.inner_margin(PADDING).show(ui, |ui| {
                    ui.set_width(inner);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let chosen = self.picker_head(ui, slot, &row, &mut act);
                    let focus = opened || chosen != slot;
                    slot = chosen;
                    let Some(slot) = slot else {
                        return;
                    };
                    let before = search.clone();
                    search_field(ui, &mut search, focus);
                    let choices = self.app.choices(slot, &search);
                    if search != before {
                        at = 0;
                    }
                    let last = choices.len().saturating_sub(1);
                    at = match (up, down) {
                        (true, _) => at.saturating_sub(1),
                        (_, true) => at + 1,
                        _ => at,
                    }
                    .min(last);
                    if enter {
                        let chosen = choices.get(at);
                        picked = chosen.and_then(|(i, c)| Some((*i, c.default_tier()?)));
                    }
                    let moved = up || down;
                    let from = ui.cursor().top();
                    picked = picked.or(choice_list(ui, &choices, &mut at, moved));
                    let used = ui.cursor().top() - from;
                    tallest = tallest.max(used);
                    ui.add_space(tallest - used);
                });
                let r = frame.response.rect;
                let fill = vec![
                    egui::Shape::rect_filled(r, 0.0, Color32::from_rgb(5, 5, 6)),
                    egui::Shape::rect_stroke(
                        r.shrink(0.5),
                        0.0,
                        egui::Stroke::new(1.0_f32, dim(IMAGINED, 0.55)),
                        egui::StrokeKind::Middle,
                    ),
                ];
                ui.painter().set(back, egui::Shape::Vec(fill));
            });
        if let Some(open) = self.app.craft.picker_mut() {
            (open.slot, open.search, open.at) = (slot, search, at);
            open.tallest = tallest;
        }
        let inside = |p| area.response.rect.contains(p) || craft_spot(anchor).contains(p);
        let outside = !opened
            && ctx.input(|i| {
                let pos = i.pointer.interact_pos();
                i.pointer.any_click() && pos.is_some_and(|p| !inside(p))
            });
        if let (Some((choice, tier)), Some(slot)) = (picked, slot) {
            self.app.craft.close_picker();
            self.app.imagine(slot, choice, tier, &ctx);
        } else if outside {
            self.app.craft.close_picker();
        }
        act
    }

    fn picker_head(
        &self,
        ui: &mut Ui,
        slot: Option<Slot>,
        row: &RowCraft,
        act: &mut Option<Act>,
    ) -> Option<Slot> {
        let line = |i: usize| {
            let own = self
                .app
                .item
                .as_ref()
                .and_then(|item| item.modifiers.get(i));
            own.map_or_else(String::new, mod_line)
        };
        let title = match (row, slot) {
            (RowCraft::Shared { .. }, _) => "These mods add up to it".to_string(),
            (RowCraft::Swap(own), _) if own.len() > 1 => "Swap one of these".to_string(),
            (_, Some(Slot::Swap(i))) => format!("Swap {}", line(i)),
            (_, Some(Slot::Free(affix))) => format!("Add a {}", name_of(affix)),
            (_, None) => String::new(),
        };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
        let p = ui.painter();
        bar_at(p, r.with_max_y(r.bottom() - 2.0));
        let mid = r.center().y - 1.5;
        let right = pos2(r.right() - 9.0, mid);
        let note = "tier 1 is the best";
        let note = write(p, right, Align2::RIGHT_CENTER, note, plain(13.0), ASH);
        let room = note.left() - r.left() - 24.0;
        let title = elided(p, &title, caps(16.0), CREAM, room);
        put_galley(p, pos2(r.left() + 10.0, mid), Align2::LEFT_CENTER, title);
        let (own, imagined): (&[usize], &[usize]) = match row {
            RowCraft::Shared { own, imagined } => (own, imagined),
            RowCraft::Swap(own) if own.len() > 1 => (own, &[]),
            _ => return slot,
        };
        for at in imagined {
            *act = act.take().or(self.imagined_line(ui, *at));
        }
        let mut out = slot;
        for i in own {
            let (r, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), ENTRY_H), Sense::click());
            let on = slot == Some(Slot::Swap(*i));
            let p = ui.painter();
            strip(p, r.with_max_y(r.bottom() - 1.0), resp.hovered());
            let ink = if on { CREAM } else { ASH };
            let dot = pos2(r.left() + 16.0, r.center().y);
            let mark = if on { ph::RADIO_BUTTON } else { ph::CIRCLE };
            write(p, dot, Align2::CENTER_CENTER, mark, plain(14.0), ink);
            let words = match imagined {
                [] => line(*i),
                _ => format!("Swap {}", line(*i)),
            };
            let words = elided(p, &words, caps(15.0), ink, r.width() - 40.0);
            let at = pos2(r.left() + 32.0, r.center().y);
            put_galley(p, at, Align2::LEFT_CENTER, words);
            if resp.clicked() {
                out = Some(Slot::Swap(*i));
            }
        }
        out
    }

    fn imagined_line(&self, ui: &mut Ui, at: usize) -> Option<Act> {
        let (current, choice) = self.app.imagined_tiers(at)?;
        let id = Id::unique(("shared-mod", at));
        let line = TierLine {
            id,
            choice,
            current,
            marked: true,
            spare: CRAFT_W,
        };
        let (r, pointed) = line.show(ui);
        let forget = self.forget_button(ui, craft_spot(r), id, at);
        forget.or(match pointed {
            Pointed::Picked(tier) if tier != current => Some(Act::Tier(at, tier)),
            _ => None,
        })
    }

    pub(super) fn craft_bar(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(prices) = self.app.comparison() else {
            return;
        };
        ui.add_space(6.0);
        let size = vec2(ui.available_width(), COMPARISON_H - 6.0);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        strip(ui.painter(), r, false);
        let mark = r.with_max_x(r.left() + 3.0);
        ui.painter().rect_filled(mark, 0.0, IMAGINED);
        let button = vec2(112.0, 27.0);
        let button = Rect::from_min_size(r.right_center() - vec2(button.x + 4.0, 13.5), button);
        let back = kit::button_at(
            ui,
            button,
            Id::unique("real-item"),
            "Real Item",
            Glow::Amber,
        );
        tip(&back, "Take every imagined mod off again");

        let with = if prices.now.is_some() {
            "with these mods"
        } else {
            "With these mods"
        };
        let (then, words) = match &prices.then {
            Outcome::Price(then) => (Some(then), with.to_string()),
            Outcome::Waiting => (None, format!("{with}\u{2026}")),
            Outcome::Unpriced => (None, format!("{with} no price")),
            Outcome::Failed => (None, format!("{with} the search failed")),
        };
        let p = ui.painter();
        let word = |words: &str| kit::galley(p, words, caps(15.0), TAN);
        let mut parts = Vec::new();
        if let Some(now) = &prices.now {
            parts.push((word("Now"), Some(now), VALUE));
            if let Some(minutes) = prices.minutes {
                let age = kit::galley(p, &ago(minutes), plain(13.5), ASH);
                parts.push((age, None, ASH));
            }
        }
        let of_now = parts.len();
        parts.push((word(&words), then, IMAGINED));
        let laid_out = |named: bool| {
            let galleys = parts.iter().map(|(words, price, color)| {
                let price = price.map(|price| {
                    let figure = fmt_figure(price.amount);
                    let name = format!(" {}", capitalised(&price.currency));
                    let name = if named { name } else { String::new() };
                    let runs_of = [
                        (&*figure, plain(17.0), *color),
                        (&*name, caps(15.0), *color),
                    ];
                    let coin = kit::coin(ctx, &price.currency);
                    (coin, runs(p, &runs_of, 200.0))
                });
                (words.clone(), price)
            });
            galleys.collect::<Vec<_>>()
        };
        let (coin, gap, apart) = (22.0, 6.0, 11.0);
        let width = |row: &[(Arc<Galley>, Option<Figure>)]| {
            let price = |g: &Arc<Galley>| gap + coin + 4.0 + g.size().x;
            let part = row
                .iter()
                .map(|(w, p)| w.size().x + apart + p.as_ref().map_or(0.0, |(_, g)| price(g)));
            part.sum::<f32>() - apart
        };
        let left = r.left() + 13.0;
        let mut row = laid_out(true);
        if width(&row) > button.left() - 6.0 - left {
            row = laid_out(false);
        }
        let (mut x, mid) = (left, r.center().y);
        let mut now = Rect::NOTHING;
        for (i, (words, price)) in row.into_iter().enumerate() {
            x = put_galley(p, pos2(x, mid), Align2::LEFT_CENTER, words).right();
            if let Some((tex, figure)) = price {
                kit::orb(p, pos2(x + gap + coin * 0.5, mid), coin, tex);
                let at = pos2(x + gap + coin + 4.0, mid);
                x = put_galley(p, at, Align2::LEFT_CENTER, figure).right();
            }
            if i + 1 == of_now {
                now = Rect::from_x_y_ranges(left..=x, r.y_range());
            }
            x += apart;
        }
        if prices.minutes.is_some() {
            let resp = ui.interact(now, Id::unique("now-price"), Sense::hover());
            tip(&resp, "Press Search on the real item to refresh this price");
        }
        if prices.now.is_some() {
            self.app.wake_at(ctx, Instant::now() + MINUTE);
        }
        if back.clicked() {
            self.app.forget_all_imagined(ctx);
        }
    }
}

fn search_field(ui: &mut Ui, search: &mut String, focus: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), SEARCH_H), Sense::hover());
    let field = Entry {
        id: Id::unique("mod-search"),
        hint: "Search mods, for example: life",
        center: false,
        password: false,
        live: true,
    };
    let well = r.with_max_y(r.bottom() - 5.0);
    entry(ui, well, search, &field);
    if focus {
        ui.memory_mut(|m| m.request_focus(field.id));
    }
}

fn lines_of(row: &RowCraft) -> usize {
    match row {
        RowCraft::Shared { own, imagined } => own.len() + imagined.len(),
        RowCraft::Swap(own) if own.len() > 1 => own.len(),
        _ => 0,
    }
}

fn tier_line(ui: &mut Ui, tier: &Tier, current: bool) -> bool {
    let width = 430.0;
    let need = format!("item level {}", tier.level);
    let taken = kit::galley(ui.painter(), &need, plain(12.5), ASH).size().x;
    let words = |ink| {
        let room = width - taken - 56.0;
        let p = ui.painter();
        p.layout(tier.text.clone(), plain(14.0), ink, room)
    };
    let tall = (words(ASH).size().y + 9.0).max(26.0);
    let words = [CREAM, ASH, dim(SOOT, 0.8)].map(words);
    let (r, resp) = ui.allocate_exact_size(vec2(width, tall), Sense::click());
    let p = ui.painter();
    let hot = tier.reachable && resp.hovered();
    if hot {
        p.rect_filled(r, 0.0, dim(IMAGINED, 0.25));
    }
    let [bright, usual, faint] = words;
    let (ink, words) = match tier.reachable {
        true if hot || current => (CREAM, bright),
        true => (ASH, usual),
        false => (dim(SOOT, 0.8), faint),
    };
    let mid = r.center().y;
    let tag = format!("T{}", tier.number());
    let tag_ink = if current { IMAGINED } else { ink };
    let at = pos2(r.left() + 18.0, mid);
    write(p, at, Align2::CENTER_CENTER, &tag, caps(13.0), tag_ink);
    let at = pos2(r.right() - 8.0, mid);
    let color = dim(ink, 0.8);
    write(p, at, Align2::RIGHT_CENTER, &need, plain(12.5), color);
    put_galley(p, pos2(r.left() + 36.0, mid), Align2::LEFT_CENTER, words);
    if !tier.reachable {
        tip(&resp, &tier_help(tier));
    }
    tier.reachable && resp.clicked()
}

fn choice_list(
    ui: &mut Ui,
    choices: &[(usize, &Choice)],
    at: &mut usize,
    moved: bool,
) -> Option<(usize, usize)> {
    let mut picked = None;
    egui::ScrollArea::vertical()
        .id_salt("mod-list")
        .scroll_source(dropdown::NO_DRAG)
        .max_height(LIST_H)
        .min_scrolled_height(LIST_H)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 12.0);
            if choices.is_empty() {
                let size = vec2(ui.available_width(), 2.0 * ENTRY_H);
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let words = "No mod that fits here matches that.";
                let center = Align2::CENTER_CENTER;
                write(ui.painter(), r.center(), center, words, plain(14.5), ASH);
            }
            for (n, (index, choice)) in choices.iter().enumerate() {
                let Some(current) = choice.default_tier() else {
                    continue;
                };
                let line = TierLine {
                    id: Id::unique(("mod-tier", index)),
                    choice,
                    current,
                    marked: n == *at,
                    spare: 0.0,
                };
                let (r, pointed) = line.show(ui);
                if n == *at && moved {
                    ui.scroll_to_rect(r, None);
                }
                match pointed {
                    Pointed::Not => {}
                    Pointed::At => *at = n,
                    Pointed::Picked(tier) => picked = Some((*index, tier)),
                }
            }
        });
    picked
}

enum Pointed {
    Not,
    At,
    Picked(usize),
}

struct TierLine<'a> {
    id: Id,
    choice: &'a Choice,
    current: usize,
    marked: bool,
    spare: f32,
}

impl TierLine<'_> {
    fn show(&self, ui: &mut Ui) -> (Rect, Pointed) {
        let tiers = &self.choice.tiers;
        let width = ui.available_width();
        let tag = self.choice.tag();
        let tag = tag.map(|tag| galley(ui.painter(), tag, plain(12.5), ASH));
        let tag_w = tag.as_ref().map_or(0.0, |tag| tag.size().x + 8.0);
        let chips = tiers.len() as f32 * CHIP.x;
        let left = 12.0;
        let across = width - left - self.spare;
        let measured = |room: f32| {
            let text = tiers[self.current].line();
            fitted_lines(ui.painter(), &text, 15.0, VALUE, room)
        };
        let beside = across - chips - tag_w - 6.0 - CHIP_GAP;
        let stacked = measured(beside).elided;
        let room = if stacked { across - 8.0 } else { beside };
        let lines = measured(room).size().y;
        let tall = if stacked {
            lines + CHIP.y + 13.0
        } else {
            ENTRY_H.max(lines + 9.0)
        };
        let (area, mut resp) = ui.allocate_exact_size(vec2(width, tall), Sense::click());
        if self.spare == 0.0 {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let r = area.with_max_y(area.bottom() - 1.0);
        strip(ui.painter(), r, self.marked);
        if self.marked {
            let mark = r.with_max_x(r.left() + 3.0);
            ui.painter().rect_filled(mark, 0.0, IMAGINED);
        }

        let row = if stacked {
            r.with_min_y(r.bottom() - CHIP.y - 6.0)
        } else {
            r
        };
        let first = row.right() - self.spare - 6.0 - chips;
        if let Some(tag) = tag {
            let at = pos2(first - 8.0, row.center().y);
            put_galley(ui.painter(), at, Align2::RIGHT_CENTER, tag);
        }
        let mut shown = self.current;
        let mut picked = None;
        let mut over = resp.hovered();
        for (i, tier) in tiers.iter().enumerate() {
            let middle = pos2(first + (i as f32 + 0.5) * CHIP.x, row.center().y);
            let chip = Rect::from_center_size(middle, CHIP - vec2(3.0, 0.0));
            let hit = ui.interact(chip, self.id.with(i), Sense::click());
            let hot = hit.hovered() && tier.reachable;
            over |= hit.hovered();
            if hit.hovered() {
                shown = i;
            }
            let p = ui.painter();
            let ink = match tier.reachable {
                true if hot => CREAM,
                true if i == self.current => IMAGINED,
                true => TAN,
                false => dim(SOOT, 0.7),
            };
            if tier.reachable {
                well_at(p, chip, hot);
            }
            let number = tier.number().to_string();
            let center = Align2::CENTER_CENTER;
            write(p, chip.center(), center, &number, plain(13.0), ink);
            tip_beside(&hit, &tier_help(tier));
            if hit.clicked() && tier.reachable {
                picked = Some(i);
            }
        }

        let ink = if self.marked { CREAM } else { VALUE };
        let words = fitted_lines(ui.painter(), &tiers[shown].line(), 15.0, ink, room);
        let (at, align) = if stacked {
            (r.min + vec2(left, 4.0), Align2::LEFT_TOP)
        } else {
            (pos2(r.left() + left, r.center().y), Align2::LEFT_CENTER)
        };
        put_galley(ui.painter(), at, align, words);
        if resp.clicked() {
            picked = Some(self.current);
        }
        let pointed = match picked {
            Some(tier) => Pointed::Picked(tier),
            None if over && ui.input(|i| i.pointer.is_moving()) => Pointed::At,
            None => Pointed::Not,
        };
        (area, pointed)
    }
}
