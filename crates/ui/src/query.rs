//! Background-task plumbing for [`QuickModeApp`] and the detailed-filter state.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use parser::{Item, ModSource, Modifier, Rarity};
use tokio::task::AbortHandle;
use trade_api::{
    equal_damage, equal_resistances, is_added_damage, name_and_type, source_only_id,
    DetailedFilters, EquipmentSelection, LocalContext, MappedStat, MiscSelection, Rates,
    StatDefinitions, StatSelection,
};

use crate::answers::Answers;
use crate::model::{
    capitalised, fmt_amount, item_hash, open_affix_slots, parse_status, scaled_min, waystone_tier,
    BaseFilter, EquipmentRow, ExchangePhase, MinFilter, ModOrigin, Msg, Narrowing, Phase,
    PriceFilterState, PriceMode, ScoutPhase, SessionCheck, StatFilterRow, Unnamed,
};
use crate::{looks, CopyStatus, PriceRates, QuickModeApp, SAMPLE};

/// Pseudo stat ids for open prefix / suffix slots on craftable rares.
pub(crate) const EMPTY_PREFIX_STAT: &str = "pseudo.pseudo_number_of_empty_prefix_mods";
pub(crate) const EMPTY_SUFFIX_STAT: &str = "pseudo.pseudo_number_of_empty_suffix_mods";

/// Pseudo stat ids for unrevealed (hidden) desecrated prefix / suffix counts.
const UNREVEALED_PREFIX_STAT: &str = "pseudo.pseudo_number_of_unrevealed_prefix_mods";
const UNREVEALED_SUFFIX_STAT: &str = "pseudo.pseudo_number_of_unrevealed_suffix_mods";

/// Pseudo stat id for a tablet's remaining uses.
const USES_REMAINING_STAT: &str = "pseudo.pseudo_number_of_uses_remaining";

/// A tablet's current "N uses remaining" count; `None` for non-tablets or no line.
fn tablet_uses_remaining(item: &Item) -> Option<u32> {
    if item.item_class != "Tablet" {
        return None;
    }
    item.modifiers
        .iter()
        .flat_map(|m| &m.stats)
        .find_map(|line| {
            let n = line
                .strip_suffix(" uses remaining")
                .or_else(|| line.strip_suffix(" use remaining"))?;
            n.trim().parse::<u32>().ok()
        })
}

const MAX_ITEM_LEVEL: u32 = 100;
const MAX_QUALITY: u32 = 30;
const MAX_WAYSTONE_TIER: u32 = 16;
const MAX_SOCKETS: u32 = 6;

fn tidy_whole(text: &mut String, most: u32) {
    text.retain(|c| c.is_ascii_digit());
    if !text.is_empty() && text.parse::<u32>().map_or(true, |n| n > most) {
        *text = most.to_string();
    }
}

fn tidy_number(text: &mut String, signed: bool) {
    let mut tidy = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '0'..='9' => tidy.push(c),
            '.' | ',' if !tidy.contains('.') => tidy.push('.'),
            '-' if signed && tidy.is_empty() => tidy.push('-'),
            _ => {}
        }
    }
    if *text != tidy {
        *text = tidy;
    }
}

impl QuickModeApp {
    /// Start a fresh price check from `item_text`, rebuilding the filter panel from the item.
    pub(crate) fn start_price_check(&mut self, ctx: &egui::Context) {
        self.last_query_hash = Some(item_hash(&self.item_text));
        self.supersede_search();
        self.item_task.abort();
        self.scout_task.abort();
        self.reset_exchange();
        self.reset_estimate();
        self.icon_url = None;
        self.copy_status = None;
        self.looks.next_item();
        self.craft.next_item();
        self.drop_advice();
        self.answers = Answers::default();
        self.phase = Phase::Idle;
        self.scout_phase = ScoutPhase::Idle;
        self.unnamed = None;
        let mut item = match parser::parse_item(&self.item_text) {
            Ok(item) => item,
            Err(e) => {
                self.clear_item();
                looks::retain_icons(ctx, &[]);
                self.phase = Phase::Failed(format!("Not a POE2 item: {e}"));
                return;
            }
        };

        if item.unidentified && item.rarity == Rarity::Unique && item.name.is_none() {
            let mut names = self.uniques_like(&item);
            if names.len() > 1 {
                self.clear_item();
                looks::retain_icons(ctx, &[]);
                // Another item can have the same text, so a repeat asks again.
                self.last_query_hash = None;
                self.unnamed = Some(Unnamed { item, names });
                return;
            }
            item.name = names.pop();
        }

        // Stackables: detected via the bulk-exchange catalogue but priced from poe2scout.
        if let Some(want_id) = self.exchange_id_for(&item) {
            self.mode = PriceMode::Exchange;
            self.icon_url = self.named_icon(&item).or_else(|| {
                let known = self.client.currencies().icon(&want_id);
                known.map(str::to_string)
            });
            self.exchange_want_id = want_id;
            self.item = Some(item);
            self.spawn_scout_query(ctx);
            return;
        }
        self.icon_url = self.named_icon(&item);
        self.price_as_item(ctx, item);
    }

    fn uniques_like(&self, item: &Item) -> Vec<String> {
        let items = self.client.items();
        let base = item.base_type.as_deref();
        let base = base.and_then(|raw| items.resolve_base(raw));
        let mut names = base.map_or_else(Vec::new, |base| items.uniques_on(&base).to_vec());
        names.sort();
        names
    }

    pub(crate) fn name_unique(&mut self, ctx: &egui::Context, name: Option<&str>) {
        let Some(Unnamed { mut item, .. }) = self.unnamed.take() else {
            return;
        };
        item.name = name.map(str::to_string);
        self.icon_url = self.named_icon(&item);
        self.price_as_item(ctx, item);
        ctx.request_repaint();
    }

    /// The bulk exchange only knows catalogued ids, so anything else is searched as an item.
    pub(crate) fn price_without_scout(&mut self, ctx: &egui::Context) {
        let currencies = self.client.currencies();
        let known = currencies.name_of(&self.exchange_want_id).is_some();
        match self.item.clone() {
            Some(item) if !known => self.price_as_item(ctx, item),
            _ => self.spawn_exchange_query(ctx),
        }
    }

    pub fn offer_icons(&mut self, icons: trade_api::icons::ItemIcons) {
        self.icons = icons;
    }

    /// The picture of a unique, or else of the base, by name.
    pub(crate) fn named_icon(&self, item: &Item) -> Option<String> {
        let (name, base) = trade_api::name_and_type(item, self.client.items());
        match name {
            Some(unique) => self.icons.url(&unique),
            None => self.icons.url(base.as_ref().or(item.base_type.as_ref())?),
        }
    }

    /// Use `url` where no picture is known, or the known one will not load.
    pub(crate) fn offer_icon(&mut self, ctx: &egui::Context, url: Option<String>) {
        let works = self.icon_url.as_deref().is_some_and(|known| {
            ctx.try_load_image(known, egui::load::SizeHint::default())
                .is_ok()
        });
        if !works && url.is_some() {
            self.icon_url = url;
        }
    }

    fn price_as_item(&mut self, ctx: &egui::Context, item: Item) {
        self.mode = PriceMode::Item;

        self.item = Some(item.clone());
        self.set_up_bench();
        self.seed_rows();
        // Quality: on when above the normal 20% cap (bonus quality).
        let quality = item.quality.unwrap_or(0).min(MAX_QUALITY as i32);
        self.quality_filter = MinFilter::new(quality > 20, (quality > 0).then_some(quality as u32));
        // Item level: default-on only for Normal items (crafting bases).
        let ilvl_on = item.rarity == Rarity::Normal && item.item_level.is_some();
        self.ilvl_filter = MinFilter::new(ilvl_on, item.item_level);
        let tier = waystone_tier(&item);
        self.waystone_filter = MinFilter::new(tier.is_some(), tier);
        self.rarity_filter = match item.rarity {
            Rarity::Normal => "normal",
            Rarity::Magic => "magic",
            Rarity::Rare => "rare",
            Rarity::Unique => "unique",
            _ => "",
        }
        .to_string();
        let base = trade_api::optional_base(&item, self.client.items());
        self.base_filter = base.map(|name| BaseFilter {
            name,
            enabled: false,
        });
        self.price_filter = PriceFilterState::default();
        self.filter_dirty = false;
        // Unidentified items must search the unidentified pool — the trade API
        // returns identified items by default. Reset to Any when identified.
        if let Some(m) = self.misc.iter_mut().find(|m| m.key == "identified") {
            m.state = if item.unidentified {
                trade_api::MiscState::Exclude
            } else {
                trade_api::MiscState::Any
            };
        }
        // poeprices ML estimate is rares-only and filter-independent: fetch once per check.
        self.spawn_estimate_if_rare(ctx);
        self.spawn_query(ctx, item);
    }

    fn clear_item(&mut self) {
        self.mode = PriceMode::Item;
        self.item = None;
        self.exchange_want_id.clear();
        self.filters.clear();
        self.unfilterable_mods.clear();
        self.equipment.clear();
        self.quality_filter = MinFilter::default();
        self.ilvl_filter = MinFilter::default();
        self.waystone_filter = MinFilter::default();
        self.rarity_filter.clear();
        self.base_filter = None;
        self.price_filter = PriceFilterState::default();
        self.filter_dirty = false;
    }

    fn supersede_search(&mut self) {
        self.query_gen = self.query_gen.wrapping_add(1);
        self.pages.reset();
    }

    pub(crate) fn drop_running_search(&mut self) {
        self.supersede_search();
        self.item_task.abort();
    }

    fn reset_exchange(&mut self) {
        self.exchange_task.abort();
        self.exchange_gen = self.exchange_gen.wrapping_add(1);
        self.exchange_phase = ExchangePhase::Idle;
    }

    fn reset_estimate(&mut self) {
        self.estimate_task.abort();
        self.estimate_gen = self.estimate_gen.wrapping_add(1);
        self.estimate_league.clone_from(&self.config.league);
        self.estimate = None;
        self.estimate_loading = false;
    }

    fn spawn_estimate_if_rare(&mut self, ctx: &egui::Context) {
        let rare = self.item.as_ref().is_some_and(|i| i.rarity == Rarity::Rare);
        if self.mode == PriceMode::Item && rare {
            self.spawn_estimate(ctx);
        }
    }

    /// Fetch the poeprices.info ML estimate for the current `item_text` (rares).
    fn spawn_estimate(&mut self, ctx: &egui::Context) {
        self.estimate_loading = true;
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let text = self.item_text.clone();
        let gen = self.estimate_gen;
        let task = self.rt.spawn(async move {
            let result = client
                .price_estimate(&text)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send((gen, Msg::Estimate(Box::new(result))));
            ctx.request_repaint();
        });
        self.estimate_task.set(task.abort_handle());
    }

    /// Currency the shown price is in.
    fn priced_in(&self) -> Option<String> {
        match self.mode {
            PriceMode::Item => match &self.phase {
                Phase::Done(pc) => self.asking_price(pc).map(|p| p.currency),
                _ => None,
            },
            PriceMode::Exchange => match (&self.scout_phase, &self.exchange_phase) {
                (ScoutPhase::Done(_), _) => Some("exalted".to_string()),
                (_, ExchangePhase::Done(ex)) => Some(ex.pay_currency.clone()),
                _ => None,
            },
        }
    }

    pub(crate) fn refresh_rates(&mut self, ctx: &egui::Context) {
        self.rates_task.abort();
        self.rates_for = self.priced_in();
        if let Some(currency) = self.rates_for.clone() {
            self.rates_task.set(self.fetch_rates(currency, ctx));
        }
    }

    pub(crate) fn fetch_rates(&self, currency: String, ctx: &egui::Context) -> AbortHandle {
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let gen = self.query_gen;
        let league = self.config.league.clone();
        let task = self.rt.spawn(async move {
            if let Some(rates) = client.rates(&currency).await {
                let rates = PriceRates {
                    league,
                    currency,
                    rates,
                };
                let _ = tx.send((gen, Msg::Rates(rates)));
                ctx.request_repaint();
            }
        });
        task.abort_handle()
    }

    pub(crate) fn keep_rates(&mut self, found: PriceRates, fresh: bool) {
        let Rates {
            unit,
            chaos,
            divine,
        } = found.rates;
        let known = [
            (found.currency.as_str(), Some(unit)),
            ("chaos", chaos),
            ("divine", divine),
        ];
        let known = known
            .into_iter()
            .filter_map(|(currency, unit)| Some((currency.to_string(), unit?)));
        let units = self.units.entry(found.league.clone()).or_default();
        units.extend(known);
        if fresh && self.rates_for.as_ref() == Some(&found.currency) {
            self.rates = Some(found);
        }
    }

    // The pricing setting can move the price into another currency.
    pub(crate) fn follow_price_currency(&mut self, ctx: &egui::Context) {
        if self.priced_in() != self.rates_for {
            self.refresh_rates(ctx);
        }
    }

    /// One unit of `currency` in Exalted, while its rate is known.
    pub(crate) fn in_exalted(&self, currency: &str) -> Option<f64> {
        if currency == "exalted" {
            return Some(1.0);
        }
        self.units.get(&self.config.league)?.get(currency).copied()
    }

    /// What the exchange pays for the loaded stackable, else its value converted.
    pub(crate) fn sells_for(
        &self,
        price: &trade_api::ScoutPrice,
    ) -> [(&'static str, Option<f64>); 3] {
        let [_, chaos, divine] = self.worth("exalted", price.value);
        let own = price.sells_for;
        [
            ("exalted", Some(price.exalted)),
            ("chaos", own.chaos.or(chaos.1)),
            ("divine", own.divine.or(divine.1)),
        ]
    }

    /// `amount` of `currency` in Exalted, Chaos and Divine; each `None` while its rate is unknown.
    pub(crate) fn worth(&self, currency: &str, amount: f64) -> [(&'static str, Option<f64>); 3] {
        self.rates
            .as_ref()
            .filter(|r| r.currency == currency && r.league == self.config.league)
            .map_or(
                [("exalted", None), ("chaos", None), ("divine", None)],
                |r| r.rates.convert(amount),
            )
    }

    /// Teleport into an Instant Buyout seller's hideout via the trade API. Button-only.
    pub(crate) fn spawn_teleport(&mut self, token: String, ctx: &egui::Context) {
        self.copy_status = Some(CopyStatus::Sent("teleport".to_string()));
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let gen = self.query_gen;
        self.rt.spawn(async move {
            let result = client
                .teleport_to_hideout(&token)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send((gen, Msg::Teleport(result)));
            ctx.request_repaint();
        });
    }

    /// Validate the configured POESESSID against the server, verdict to the Settings panel.
    pub(crate) fn spawn_session_check(&mut self, ctx: &egui::Context) {
        self.session_status = SessionCheck::Checking;
        self.last_session_check = Some(Instant::now());
        self.check_covers_results =
            matches!(self.phase, Phase::Loading) && self.search_session_gen == self.session_gen;
        self.answers.expect_no_verdict();
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let gen = self.session_gen;
        self.rt.spawn(async move {
            let status = client.validate_session().await;
            let _ = tx.send((gen, Msg::SessionChecked(status)));
            ctx.request_repaint();
        });
    }

    /// The bulk-exchange currency id for a stackable item, else `None`.
    fn exchange_id_for(&self, item: &Item) -> Option<String> {
        // Only fungible commodities trade on the bulk exchange; rolled items are per-item.
        if !exchange_eligible_rarity(&item.rarity) {
            return None;
        }
        [item.name.as_deref(), item.base_type.as_deref()]
            .into_iter()
            .flatten()
            .find_map(|name| self.client.currencies().lookup(name).map(|e| e.id.clone()))
            .or_else(|| {
                // Sold on the exchange, though the trade site's catalogue leaves them out.
                let lineage = item.flags.iter().any(|f| f == "Lineage");
                let name = item.name.as_deref().filter(|_| lineage)?;
                Some(trade_api::scout::slugify(name))
            })
    }

    /// Price the loaded stackable from poe2scout (the primary source); falls back on failure.
    pub(crate) fn spawn_scout_query(&mut self, ctx: &egui::Context) {
        self.scout_task.abort();
        self.reset_exchange();
        self.phase = Phase::Idle;
        self.scout_phase = ScoutPhase::Loading;
        self.last_query_at = Some(Instant::now());
        self.search_took = None;
        // poe2scout keys on the exchange id; the name is the search-fallback hint.
        let exchange_id = self.exchange_want_id.clone();
        let name = self
            .item
            .as_ref()
            .and_then(|i| i.name.clone().or_else(|| i.base_type.clone()))
            .unwrap_or_default();
        if exchange_id.is_empty() && name.is_empty() {
            self.scout_phase = ScoutPhase::Failed("item has no id to price".to_string());
            return;
        }
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        tracing::info!(id = %exchange_id, currency = %name, "poe2scout price check");
        let gen = self.query_gen;
        let task = self.rt.spawn(async move {
            let result = client
                .scout_price(&exchange_id, &name)
                .await
                .map_err(|e| e.to_string());
            if let Err(ref e) = result {
                tracing::error!(error = %e, "poe2scout price check failed");
            }
            let _ = tx.send((gen, Msg::Scout(Box::new(result))));
            ctx.request_repaint();
        });
        self.scout_task.set(task.abort_handle());
    }

    /// Price the loaded stackable via the bulk exchange (the poe2scout fallback).
    pub(crate) fn spawn_exchange_query(&mut self, ctx: &egui::Context) {
        self.reset_exchange();
        self.exchange_phase = ExchangePhase::Loading;
        self.last_query_at = Some(Instant::now());
        self.search_took = None;
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let want = self.exchange_want_id.clone();
        let pay = self.pay_currency.clone();
        tracing::info!(want = %want, pay = %pay, "exchange check");
        let gen = self.exchange_gen;
        let task = self.rt.spawn(async move {
            let result = client
                .price_check_exchange(&want, &pay)
                .await
                .map_err(|e| e.to_string());
            if let Err(ref e) = result {
                tracing::error!(error = %e, "exchange price check failed");
            }
            let _ = tx.send((gen, Msg::Exchange(Box::new(result))));
            ctx.request_repaint();
        });
        self.exchange_task.set(task.abort_handle());
    }

    /// Re-run the price check for the already-loaded item, keeping current state.
    pub(crate) fn rerun_query(&mut self, ctx: &egui::Context) {
        self.drop_stale_advice();
        self.supersede_search();
        self.filter_dirty = false;
        // Every league switch (popup, Settings, config reload) re-prices through here.
        if self.estimate_league != self.config.league {
            self.reset_estimate();
            self.spawn_estimate_if_rare(ctx);
        }
        match self.mode {
            PriceMode::Item => {
                if let Some(item) = self.item.clone() {
                    self.spawn_query(ctx, item);
                }
            }
            PriceMode::Exchange => self.spawn_scout_query(ctx),
        }
    }

    /// Re-seed the stat + equipment filter minimums from the live "min roll %", then re-price.
    pub(crate) fn reseed_filters(&mut self, ctx: &egui::Context) {
        if self.mode != PriceMode::Item {
            return;
        }
        if self.item.is_none() {
            return;
        }
        self.drop_advice();
        self.seed_rows();
        self.rerun_query(ctx);
    }

    /// Whether the item's base carries a tier prefix (Exceptional/Advanced/…) the trade `type` omits.
    pub(crate) fn is_exceptional_base(&self, item: &Item) -> bool {
        item.base_type.as_deref().is_some_and(|raw| {
            self.client
                .items()
                .resolve_base(raw)
                .is_some_and(|resolved| resolved != raw)
        })
    }

    /// Snapshot the current panel state into the trade-api filter struct.
    pub(crate) fn detailed_filters(&self) -> DetailedFilters {
        self.detailed_with(&self.filters, &self.equipment)
    }

    pub(crate) fn has_added_damage(&self) -> bool {
        self.filters.iter().any(|r| is_added_damage(&r.id))
    }

    fn selection_of(&self, row: &StatFilterRow) -> StatSelection {
        let picked = row.selection();
        let tiers = || {
            let item = self.item.as_ref()?;
            let mods = self.craft.definitions()?;
            let magic = || name_and_type(item, self.client.items()).1;
            Some((mods, self.rolled_base(mods, item).or_else(magic)?))
        };
        let known = is_added_damage(&picked.id).then(tiers).flatten();
        let known = known.as_ref().map(|(mods, base)| (*mods, base.as_str()));
        let mut swaps = equal_damage(&picked, self.config.damage_mode, known);
        swaps.extend(equal_resistances(&picked, self.config.resistance_mode));
        StatSelection {
            twins: self.client.stats().twins(&picked.id).to_vec(),
            swaps,
            ..picked
        }
    }

    pub(crate) fn detailed_with(
        &self,
        rows: &[StatFilterRow],
        equipment: &[EquipmentRow],
    ) -> DetailedFilters {
        DetailedFilters {
            status: parse_status(&self.config.trade_status),
            stats: rows.iter().map(|row| self.selection_of(row)).collect(),
            equipment: equipment.iter().map(EquipmentRow::selection).collect(),
            misc: self
                .misc
                .iter()
                .map(|m| MiscSelection {
                    key: m.key.to_string(),
                    state: m.state,
                })
                .collect(),
            quality: self.quality_filter.value(),
            item_level: self.ilvl_filter.value(),
            waystone_tier: self.waystone_filter.value(),
            rarity: (!self.rarity_filter.is_empty()).then(|| self.rarity_filter.clone()),
            exact_base: self.exact_base(),
            price: self.price_filter.to_filter(),
            resistance_mode: self.config.resistance_mode,
            at_least: None,
        }
    }

    pub(crate) fn exact_base(&self) -> bool {
        self.base_filter.as_ref().is_some_and(|b| b.enabled)
    }

    /// Typing a bound switches its filter on and clearing it switches it off. Only a change to
    /// what is searched for starts the countdown to a new search.
    pub(crate) fn filters_edited(&mut self) {
        if self.config_file.matching_changed(&self.config) {
            self.save_settings(None);
        }
        self.tidy_bounds();
        let before = std::mem::take(&mut self.filter_texts);
        let bounds = self.filter_bounds();
        for ((enabled, text), before) in bounds.into_iter().zip(&before) {
            if text != *before {
                *enabled = text.iter().any(|t| !t.trim().is_empty());
            }
        }
        self.remember_filter_texts();
        self.filter_dirty = self.applied_filters() != self.searched;
        self.filter_changed_at = Instant::now();
        self.drop_stale_advice();
    }

    fn tidy_bounds(&mut self) {
        for f in &mut self.filters {
            tidy_number(&mut f.min, true);
            tidy_number(&mut f.max, true);
        }
        for e in &mut self.equipment {
            let most = match e.key.as_str() {
                "rune_sockets" => Some(MAX_SOCKETS),
                "block" => Some(100),
                _ => None,
            };
            for text in [&mut e.min, &mut e.max] {
                match most {
                    Some(most) => tidy_whole(text, most),
                    None => tidy_number(text, false),
                }
            }
        }
        tidy_number(&mut self.price_filter.min, false);
        tidy_number(&mut self.price_filter.max, false);
        tidy_whole(&mut self.ilvl_filter.min, MAX_ITEM_LEVEL);
        tidy_whole(&mut self.quality_filter.min, MAX_QUALITY);
        tidy_whole(&mut self.waystone_filter.min, MAX_WAYSTONE_TIER);
    }

    fn filter_bounds(&mut self) -> Vec<(&mut bool, [String; 2])> {
        let stats = self.filters.iter_mut();
        let stats = stats.map(|f| (&mut f.enabled, [f.min.clone(), f.max.clone()]));
        let equipment = self.equipment.iter_mut();
        let equipment = equipment.map(|e| (&mut e.enabled, [e.min.clone(), e.max.clone()]));
        let single = [
            &mut self.ilvl_filter,
            &mut self.quality_filter,
            &mut self.waystone_filter,
        ];
        let single = single.map(|f| (&mut f.enabled, [f.min.clone(), String::new()]));
        stats.chain(equipment).chain(single).collect()
    }

    pub(crate) fn remember_filter_texts(&mut self) {
        let texts = self.filter_bounds().into_iter().map(|(_, text)| text);
        self.filter_texts = texts.collect();
    }

    /// The filters that narrow the search, without those that are off or empty.
    pub(crate) fn applied_filters(&self) -> DetailedFilters {
        self.applied_with(&self.filters, &self.equipment)
    }

    pub(crate) fn applied_with(
        &self,
        rows: &[StatFilterRow],
        equipment: &[EquipmentRow],
    ) -> DetailedFilters {
        let mut filters = self.detailed_with(rows, equipment);
        filters.stats.retain(|s| s.enabled);
        let bounded = |e: &EquipmentSelection| e.min.is_some() || e.max.is_some();
        filters.equipment.retain(|e| e.enabled && bounded(e));
        filters
    }

    /// Spawn the background search/fetch for `item` using the current filters.
    fn spawn_query(&mut self, ctx: &egui::Context, item: Item) {
        tracing::info!(
            item = item
                .name
                .as_deref()
                .or(item.base_type.as_deref())
                .unwrap_or("?"),
            "search"
        );
        self.searched = self.applied_filters();
        self.answers.asking(self.current_search());
        self.remember_filter_texts();
        self.phase = Phase::Loading;
        self.results_anonymous = self.session_anonymity();
        self.check_covers_results = true;
        self.search_session_gen = self.session_gen;
        self.last_query_at = Some(Instant::now());
        self.search_took = None;
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let filters = self.detailed_filters();
        let gen = self.query_gen;
        let task = self.rt.spawn(async move {
            let result = client
                .price_check_detailed(&item, &filters, SAMPLE)
                .await
                .map_err(|e| e.to_string());
            if let Err(ref e) = result {
                tracing::error!(error = %e, "price check failed");
            }
            let _ = tx.send((gen, Msg::Result(Box::new(result))));
            ctx.request_repaint();
        });
        self.item_task.set(task.abort_handle());
    }

    /// Enumerate the item's mapped stats into toggleable filter rows, deduped by stat id.
    pub(crate) fn build_filter_rows(
        &self,
        item: &Item,
        imagined: impl Fn(usize) -> bool,
    ) -> Vec<StatFilterRow> {
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        let local = LocalContext::for_item(item);
        let by_mod: Vec<Vec<MappedStat>> = item
            .modifiers
            .iter()
            .map(|m| self.client.stats().map_modifier(m, local))
            .collect();
        // Most mods start ticked; implicits and configured noise mods start unticked.
        let sources = mod_sources(self.client.stats(), item);
        for mapped in self.client.stats().map_item(item) {
            if !seen.insert(mapped.id.clone()) {
                continue;
            }
            let origin = origin_of(&mapped, &sources);
            let rolled = mapped.filter_value();
            let is_implicit = mapped.stat_type == "implicit";
            let off = self
                .config
                .filter_off_by_default(&mapped.template, is_implicit);
            let pct = self.config.filter_min_percent;
            let mods: Vec<usize> = (0..by_mod.len())
                .filter(|i| by_mod[*i].iter().any(|m| same_stat(m, &mapped)))
                .collect();
            let (added, own): (Vec<usize>, Vec<usize>) = mods.iter().partition(|i| imagined(**i));
            let added_stats = added.iter().flat_map(|i| &by_mod[*i]);
            let sum: f64 = added_stats
                .filter(|m| same_stat(m, &mapped))
                .filter_map(MappedStat::filter_value)
                .sum();
            let least = rolled.map(|v| {
                let rolled = if own.is_empty() { 0.0 } else { v - sum };
                sum + scaled_min(rolled, pct)
            });
            let any_imagined = !added.is_empty();
            // A stronger reduction is a lower number.
            let falls = any_imagined || mapped.template.contains("# additional ");
            let (min, max) = match least {
                Some(v) if v < 0.0 && falls => (String::new(), fmt_amount(v)),
                Some(v) => (fmt_amount(v), String::new()),
                None => (String::new(), String::new()),
            };
            let part = |source: ModSource| -> Option<f64> {
                let from = mods
                    .iter()
                    .filter(|i| item.modifiers[**i].source == Some(source));
                let stats = from.flat_map(|i| &by_mod[*i]);
                let values = stats.filter(|m| same_stat(m, &mapped));
                values
                    .filter_map(MappedStat::filter_value)
                    .reduce(|a, b| a + b)
            };
            let narrowings = [
                ModSource::Fractured,
                ModSource::Crafted,
                ModSource::Desecrated,
            ]
            .into_iter()
            .filter(|source| {
                source_only_id(&mapped.id, *source).is_some_and(|id| self.client.stats().lists(&id))
            })
            .map(|source| Narrowing {
                source,
                min: match part(source).filter(|_| !min.is_empty()) {
                    Some(v) => fmt_amount(scaled_min(v, pct)),
                    None => min.clone(),
                },
            })
            .collect();
            rows.push(StatFilterRow {
                id: mapped.id,
                label: mapped.template,
                narrowings,
                whole_min: min.clone(),
                only: None,
                enabled: !off || any_imagined,
                min,
                max,
                is_implicit,
                origin,
                values: mapped.values,
                mods,
            });
        }

        // Granted skills: one row per skill with the exact level as min (not scaled).
        let mut at = rows
            .iter()
            .rposition(|r| r.is_implicit)
            .map_or(0, |i| i + 1);
        for prop in &item.properties {
            if prop.name != "Grants Skill" {
                continue;
            }
            let Some(mapped) = self.client.stats().map_granted_skill(&prop.value) else {
                continue;
            };
            if !seen.insert(mapped.id.clone()) {
                continue;
            }
            let level = mapped.filter_value();
            let row = StatFilterRow {
                id: mapped.id,
                label: mapped.template,
                enabled: true,
                min: level.map_or_default(fmt_amount),
                max: String::new(),
                is_implicit: false,
                origin: ModOrigin::plain(format!("Grants {}", prop.value)),
                values: mapped.values,
                ..Default::default()
            };
            rows.insert(at, row);
            at += 1;
        }

        let count_row = |id: &str, label: &str, min: String, enabled: bool| StatFilterRow {
            id: id.to_string(),
            label: label.to_string(),
            enabled,
            min,
            max: String::new(),
            is_implicit: false,
            origin: ModOrigin::plain(capitalised(label.trim_start_matches("# "))),
            ..Default::default()
        };

        // Tablet uses remaining: seed the min with the current count, ticked on (exact count).
        if let Some(uses) = tablet_uses_remaining(item) {
            rows.push(count_row(
                USES_REMAINING_STAT,
                "# uses remaining (Tablets)",
                uses.to_string(),
                true,
            ));
        }

        // Unrevealed desecrated mods: searchable by the count of hidden slots, off by default.
        let (unrev_prefix, unrev_suffix) = trade_api::unrevealed_affix_counts(item);
        if unrev_prefix > 0 {
            rows.push(count_row(
                UNREVEALED_PREFIX_STAT,
                "# Unrevealed Prefix Modifiers",
                unrev_prefix.to_string(),
                false,
            ));
        }
        if unrev_suffix > 0 {
            rows.push(count_row(
                UNREVEALED_SUFFIX_STAT,
                "# Unrevealed Suffix Modifiers",
                unrev_suffix.to_string(),
                false,
            ));
        }

        // Open affix slots on a craftable rare: min is the open count, off by default.
        let (empty_prefixes, empty_suffixes) = if item.rarity == Rarity::Rare {
            open_affix_slots(item)
        } else {
            (0, 0)
        };
        if empty_prefixes > 0 {
            rows.push(count_row(
                EMPTY_PREFIX_STAT,
                "# Empty Prefix Modifiers",
                empty_prefixes.to_string(),
                false,
            ));
        }
        if empty_suffixes > 0 {
            rows.push(count_row(
                EMPTY_SUFFIX_STAT,
                "# Empty Suffix Modifiers",
                empty_suffixes.to_string(),
                false,
            ));
        }
        rows
    }
}

pub(crate) fn affix_key(id: &str) -> (bool, &str) {
    match id.split_once('.') {
        Some(("explicit" | "crafted" | "fractured" | "desecrated", stat)) => (true, stat),
        _ => (false, id),
    }
}

fn mod_sources<'a>(stats: &StatDefinitions, item: &'a Item) -> Vec<(String, &'a Modifier, String)> {
    let ctx = LocalContext::for_item(item);
    item.modifiers
        .iter()
        .flat_map(|m| stats.map_lines(m, ctx).into_iter().map(move |l| (m, l)))
        .filter_map(|(m, line)| Some((line.stat?.id, m, line.text)))
        .collect()
}

fn origin_of(mapped: &MappedStat, sources: &[(String, &Modifier, String)]) -> ModOrigin {
    let from: Vec<(&Modifier, &str)> = sources
        .iter()
        .filter(|(id, ..)| affix_key(id) == affix_key(&mapped.id))
        .map(|(_, m, line)| (*m, line.as_str()))
        .collect();
    ModOrigin::of(&mapped.template, &mapped.values, &from)
}

fn same_stat(source: &MappedStat, row: &MappedStat) -> bool {
    let affix = |m: &MappedStat| !matches!(m.stat_type.as_str(), "implicit" | "enchant" | "rune");
    affix(source) == affix(row) && source.id.rsplit('.').next() == row.id.rsplit('.').next()
}

/// Whether an item's rarity makes it a fungible bulk-exchange commodity.
fn exchange_eligible_rarity(rarity: &Rarity) -> bool {
    !matches!(rarity, Rarity::Magic | Rarity::Rare | Rarity::Unique)
}

#[derive(Default)]
pub(crate) struct TaskSlot(Option<AbortHandle>);

impl TaskSlot {
    pub(crate) fn set(&mut self, task: AbortHandle) {
        self.abort();
        self.0 = Some(task);
    }

    pub(crate) fn abort(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_finished(rt: &tokio::runtime::Runtime, task: &AbortHandle) -> bool {
        rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while !task.is_finished() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .is_ok()
        })
    }

    #[test]
    fn task_slot_aborts_the_superseded_task() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let mut slot = TaskSlot::default();
        let first = rt.spawn(std::future::pending::<()>()).abort_handle();
        let second = rt.spawn(std::future::pending::<()>()).abort_handle();
        slot.set(first.clone());
        slot.set(second.clone());
        assert!(wait_finished(&rt, &first), "superseded task aborted");
        assert!(!second.is_finished(), "current task keeps running");

        slot.abort();
        assert!(
            wait_finished(&rt, &second),
            "abort cancels the current task"
        );
        slot.abort();
    }

    #[test]
    fn rolled_items_are_not_bulk_exchangeable() {
        assert!(!exchange_eligible_rarity(&Rarity::Magic));
        assert!(!exchange_eligible_rarity(&Rarity::Rare));
        assert!(!exchange_eligible_rarity(&Rarity::Unique));
        assert!(exchange_eligible_rarity(&Rarity::Currency));
        assert!(exchange_eligible_rarity(&Rarity::Normal));
        assert!(exchange_eligible_rarity(&Rarity::Gem));
    }

    #[test]
    fn tablet_uses_remaining_is_extracted_for_tablets_only() {
        let tablet = parser::parse_item(
            "Item Class: Tablet\nRarity: Rare\nPhoenix Myth\nAbyss Tablet\n--------\n\
             Item Level: 82\n--------\n{ Implicit Modifier }\nAdds Abysses to a Map\n\
             10 uses remaining\n",
        )
        .expect("parses");
        assert_eq!(tablet_uses_remaining(&tablet), Some(10));

        let one = parser::parse_item(
            "Item Class: Tablet\nRarity: Rare\nX\nAbyss Tablet\n--------\n\
             { Implicit Modifier }\nAdds Abysses to a Map\n1 use remaining\n",
        )
        .expect("parses");
        assert_eq!(tablet_uses_remaining(&one), Some(1));

        let ring = parser::parse_item(
            "Item Class: Rings\nRarity: Rare\nX\nSapphire Ring\n--------\n\
             { Prefix Modifier \"P\" }\n+50 to maximum Life\n",
        )
        .expect("parses");
        assert_eq!(tablet_uses_remaining(&ring), None);
    }
}
