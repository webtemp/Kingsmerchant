use std::time::Instant;

use super::Screens;
use crate::model::{ExchangePhase, Phase, PriceMode, ScoutPhase, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub(super) enum SettingsPage {
    #[default]
    Trade,
    Search,
    Keys,
    Look,
    System,
    Experimental,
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
}
