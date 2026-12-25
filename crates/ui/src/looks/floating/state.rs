use std::collections::HashMap;
use std::time::Instant;

use parser::ModSource;
use trade_api::{LocalContext, MappedStat};

use super::Screens;
use crate::model::{ExchangePhase, Phase, PriceMode, ScoutPhase, View};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Page {
    Filters,
    More,
    Item,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum FilterTab {
    #[default]
    General,
    Misc,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Hash)]
pub(super) enum SettingsPage {
    #[default]
    Trade,
    Search,
    Keys,
    Look,
    System,
}

pub(super) struct Roll {
    pub(super) values: Vec<f64>,
    pub(super) source: Option<ModSource>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(super) filter_tab: FilterTab,
    pub(super) reading_item: bool,
    pub(super) picking_league: bool,
    pub(super) settings_page: SettingsPage,
    pub(super) item_at: Option<Instant>,
    pub(super) result_at: Option<Instant>,
    pub(super) last_price: Option<(String, String)>,
    pub(super) rolls: HashMap<String, Roll>,
    seen_item: Option<u64>,
    answered: bool,
}

impl State {
    pub(crate) fn shown(&mut self) {
        self.picking_league = false;
        self.item_at = Some(Instant::now());
        self.result_at = self.item_at;
    }
}

impl Screens<'_> {
    pub(super) fn follow(&mut self) {
        if self.app.looks.floating.seen_item != self.app.last_query_hash {
            self.app.looks.floating.seen_item = self.app.last_query_hash;
            self.app.looks.floating.shown();
            self.app.looks.floating.reading_item = false;
            self.app.looks.floating.last_price = None;
            self.app.looks.floating.answered = false;
            self.app.looks.floating.rolls = self.rolls();
            self.app.looks.floating.filter_tab = FilterTab::default();
        }
        let answered = match self.app.mode {
            PriceMode::Item => !matches!(self.app.phase, Phase::Idle | Phase::Loading),
            PriceMode::Exchange => {
                matches!(self.app.scout_phase, ScoutPhase::Done(_))
                    || !matches!(
                        self.app.exchange_phase,
                        ExchangePhase::Idle | ExchangePhase::Loading
                    )
            }
        };
        if answered && !self.app.looks.floating.answered {
            self.app.looks.floating.result_at = Some(Instant::now());
        }
        self.app.looks.floating.answered = answered;
    }

    pub(super) fn page(&self) -> Page {
        match (
            self.app.view,
            &self.app.item,
            self.app.mode,
            self.app.looks.floating.filter_tab,
        ) {
            (View::Text, ..) => Page::Text,
            (_, None, ..) => Page::Filters,
            (_, _, PriceMode::Exchange, _) => Page::Item,
            _ if self.app.looks.floating.reading_item => Page::Item,
            (.., FilterTab::General) => Page::Filters,
            (.., FilterTab::Misc) => Page::More,
        }
    }

    pub(super) fn open_page(&mut self, page: Page) {
        self.app.view = if page == Page::Text {
            View::Text
        } else {
            View::Item
        };
        self.app.looks.floating.reading_item = page == Page::Item;
        match page {
            Page::Filters => self.app.looks.floating.filter_tab = FilterTab::General,
            Page::More => self.app.looks.floating.filter_tab = FilterTab::Misc,
            Page::Item | Page::Text => {}
        }
    }

    fn rolls(&self) -> HashMap<String, Roll> {
        let mut rolls = HashMap::new();
        let Some(item) = &self.app.item else {
            return rolls;
        };
        let stats = self.app.client.stats();
        let local = LocalContext::for_item(item);
        let sourced: Vec<(ModSource, Vec<MappedStat>)> = item
            .modifiers
            .iter()
            .filter_map(|m| Some((m.source?, stats.map_modifier(m, local))))
            .collect();
        for mapped in stats.map_item(item) {
            let source = sourced
                .iter()
                .find(|(_, stats)| stats.iter().any(|s| same_affix(s, &mapped)))
                .map(|(source, _)| *source);
            let values = mapped.values;
            rolls.entry(mapped.id).or_insert(Roll { values, source });
        }
        let skills = item.properties.iter().filter(|p| p.name == "Grants Skill");
        for mapped in skills.filter_map(|p| stats.map_granted_skill(&p.value)) {
            rolls.entry(mapped.id).or_insert(Roll {
                values: mapped.values,
                source: None,
            });
        }
        rolls
    }
}

fn same_affix(a: &MappedStat, b: &MappedStat) -> bool {
    let affix = |m: &MappedStat| !matches!(m.stat_type.as_str(), "implicit" | "enchant" | "rune");
    affix(a) == affix(b) && a.id.rsplit('.').next() == b.id.rsplit('.').next()
}
