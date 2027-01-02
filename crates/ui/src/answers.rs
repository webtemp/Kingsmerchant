use std::collections::HashMap;
use std::time::{Duration, Instant};

use trade_api::{build_detailed_query, PriceCheck, ResultEntry, SearchRequest};

use crate::model::{EquipmentRow, SessionCheck, StatFilterRow};
use crate::QuickModeApp;

const REUSED_FOR: Duration = Duration::from_mins(10);
const MOST_KEPT: usize = 16;
const KEPT_BESIDE_A_SCAN: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Search {
    league: String,
    request: SearchRequest,
}

#[derive(Clone)]
pub(crate) struct Answer {
    pub(crate) search: Search,
    pub(crate) found: PriceCheck,
    pages: HashMap<usize, Vec<ResultEntry>>,
    anonymous: Option<&'static str>,
    awaits_verdict: bool,
    at: Instant,
}

impl Answer {
    pub(crate) fn age(&self) -> Duration {
        self.at.elapsed()
    }

    pub(crate) fn outdated(&self) -> bool {
        self.age() > REUSED_FOR
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Asked {
    pub(crate) anonymous: Option<&'static str>,
    pub(crate) check_covers: bool,
    pub(crate) at: Instant,
}

#[derive(Default)]
pub(crate) struct Answers {
    asked: Option<Search>,
    known: Vec<Answer>,
}

impl Answers {
    pub(crate) fn find(&self, search: &Search) -> Option<&Answer> {
        self.known.iter().find(|a| a.search == *search)
    }

    pub(crate) fn asking(&mut self, search: Option<Search>) {
        self.asked = search;
    }

    pub(crate) fn keep_page(&mut self, page: usize, listings: &[ResultEntry]) {
        let shown = |a: &&mut Answer| Some(&a.search) == self.asked.as_ref();
        if let Some(answer) = self.known.iter_mut().find(shown) {
            answer.pages.insert(page, listings.to_vec());
        }
    }

    pub(crate) fn session_judged(&mut self, anonymous: Option<&'static str>) {
        for answer in self.known.iter_mut().filter(|a| a.awaits_verdict) {
            answer.anonymous = anonymous;
            answer.awaits_verdict = false;
        }
    }

    pub(crate) fn expect_no_verdict(&mut self) {
        for answer in &mut self.known {
            answer.awaits_verdict = false;
        }
    }

    pub(crate) fn forget(&mut self, search: &Search) {
        self.known.retain(|a| a.search != *search);
    }

    fn keep(&mut self, answer: Answer, spared: &[&Search]) {
        self.forget(&answer.search);
        let most = MOST_KEPT.max(spared.len() + KEPT_BESIDE_A_SCAN);
        while self.known.len() >= most {
            let spare = |a: &Answer| !spared.contains(&&a.search);
            let oldest = self.known.iter().position(spare);
            self.known.remove(oldest.unwrap_or_default());
        }
        self.known.push(answer);
    }
}

impl QuickModeApp {
    pub(crate) fn search_for(
        &self,
        rows: &[StatFilterRow],
        equipment: &[EquipmentRow],
    ) -> Option<Search> {
        let filters = self.applied_with(rows, equipment);
        let items = self.client.items();
        let mut request = build_detailed_query(self.item.as_ref()?, items, &filters);
        for group in &mut request.query.stats {
            group.filters.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Some(Search {
            league: self.config.league.clone(),
            request,
        })
    }

    pub(crate) fn current_search(&self) -> Option<Search> {
        self.search_for(&self.filters, &self.equipment)
    }

    pub(crate) fn remember_answer(&mut self, found: &PriceCheck) {
        let (Some(search), Some(at)) = (self.answers.asked.clone(), self.last_query_at) else {
            return;
        };
        let asked = Asked {
            anonymous: self.results_anonymous,
            check_covers: self.check_covers_results,
            at,
        };
        self.keep_answer(search, found.clone(), asked);
    }

    pub(crate) fn keep_answer(&mut self, search: Search, found: PriceCheck, asked: Asked) {
        let checking = matches!(self.session_status, SessionCheck::Checking);
        let answer = Answer {
            search,
            found,
            pages: HashMap::new(),
            anonymous: asked.anonymous,
            awaits_verdict: checking && asked.check_covers,
            at: asked.at,
        };
        let real = self.real_search();
        let spared: Vec<&Search> = real.iter().chain(self.advisor.searches()).collect();
        self.answers.keep(answer, &spared);
    }

    pub(crate) fn recall_answer(&mut self, at_any_age: bool, ctx: &egui::Context) -> bool {
        if !self.filter_dirty {
            return false;
        }
        let search = self.current_search();
        let known = search.as_ref().and_then(|s| self.answers.find(s));
        let Some(answer) = known.filter(|a| at_any_age || !a.outdated()).cloned() else {
            return false;
        };
        self.drop_running_search();
        self.answers.asking(search);
        self.searched = self.applied_filters();
        self.filter_dirty = false;
        self.results_anonymous = answer.anonymous;
        self.check_covers_results = answer.awaits_verdict;
        self.last_query_at = Some(answer.at);
        self.search_took = None;
        self.pages.bring_back(answer.pages);
        self.show_found(answer.found, ctx);
        self.refresh_rates(ctx);
        true
    }

    pub(crate) fn search_after_delay(&mut self, ctx: &egui::Context) {
        if !self.recall_answer(false, ctx) {
            self.rerun_query(ctx);
        }
    }
}

#[cfg(test)]
impl Answers {
    pub(crate) fn age_by(&mut self, age: Duration) {
        for answer in &mut self.known {
            answer.at = answer.at.checked_sub(age).unwrap();
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.known.len()
    }
}
