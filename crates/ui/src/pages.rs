use std::collections::HashMap;
use std::sync::Arc;

use trade_api::ResultEntry;

use crate::model::{Msg, Phase};
use crate::query::TaskSlot;
use crate::{QuickModeApp, SAMPLE, SHOWN};

#[derive(Default)]
pub(crate) struct Pages {
    shown: usize,
    further: HashMap<usize, Result<Vec<ResultEntry>, String>>,
    loading: bool,
    task: TaskSlot,
}

pub(crate) const UNPRICED_PAGE: &str = "None of the listings on this page has a price.";

pub(crate) enum Page<'a> {
    Listings(Vec<&'a ResultEntry>),
    Loading(String),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pager {
    pub(crate) page: usize,
    pub(crate) pages: usize,
    listed: usize,
    total: u64,
}

impl Pager {
    fn new(page: usize, listed: usize, total: u64) -> Option<Self> {
        let pages = listed.div_ceil(SAMPLE);
        (pages > 1).then_some(Pager {
            page,
            pages,
            listed,
            total: total.max(listed as u64),
        })
    }

    // As wide as `range` gets, so the arrows can stay put.
    pub(crate) fn widest(&self) -> String {
        format!("{0}–{0} of {1}", self.listed, self.total)
    }

    pub(crate) fn range(&self) -> String {
        let from = self.page * SAMPLE + 1;
        let to = (from + SAMPLE - 1).min(self.listed);
        if from == to {
            format!("{to} of {}", self.total)
        } else {
            format!("{from}–{to} of {}", self.total)
        }
    }

    pub(crate) fn back(&self) -> Option<usize> {
        self.page.checked_sub(1)
    }

    pub(crate) fn next(&self) -> Option<usize> {
        Some(self.page + 1).filter(|page| *page < self.pages)
    }

    pub(crate) fn next_help(&self) -> String {
        if self.next().is_none() && self.total > self.listed as u64 {
            format!("The trade site only gives out the first {}", self.listed)
        } else {
            "Next page".to_string()
        }
    }
}

impl Pages {
    pub(crate) fn reset(&mut self) {
        self.task.abort();
        *self = Pages::default();
    }

    pub(crate) fn bring_back(&mut self, pages: HashMap<usize, Vec<ResultEntry>>) {
        let pages = pages.into_iter();
        self.further = pages.map(|(page, found)| (page, Ok(found))).collect();
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading
    }
}

impl QuickModeApp {
    pub(crate) fn pager(&self) -> Option<Pager> {
        let Phase::Done(pc) = &self.phase else {
            return None;
        };
        Pager::new(self.pages.shown, pc.ids.len(), pc.total)
    }

    pub(crate) fn shown_page(&self) -> Page<'_> {
        match self.pages.further.get(&self.pages.shown) {
            _ if self.pages.shown == 0 => Page::Listings(match &self.phase {
                Phase::Done(pc) => pc.cheapest(SHOWN),
                _ => Vec::new(),
            }),
            Some(Ok(listings)) => Page::Listings(trade_api::price::cheapest(listings, SHOWN)),
            Some(Err(e)) => Page::Failed(format!("These listings did not load: {e}")),
            None => Page::Loading(self.client.retry_in().map_or_else(
                || "Loading more listings".to_string(),
                |wait| {
                    let secs = (wait.as_millis() as u64).div_ceil(1000);
                    format!("Rate limited, retrying in {secs}s")
                },
            )),
        }
    }

    pub(crate) fn shown_listings(&self) -> Vec<&ResultEntry> {
        match self.shown_page() {
            Page::Listings(listings) => listings,
            Page::Loading(_) | Page::Failed(_) => Vec::new(),
        }
    }

    pub(crate) fn turn_to(&mut self, page: usize, ctx: &egui::Context) {
        if self.pager().is_none_or(|p| page >= p.pages) {
            return;
        }
        self.pages.shown = page;
        if matches!(self.pages.further.get(&page), Some(Err(_))) {
            self.pages.further.remove(&page);
        }
        self.fetch_shown_page(ctx);
    }

    // One at a time, so leafing through quickly does not fetch every page passed.
    fn fetch_shown_page(&mut self, ctx: &egui::Context) {
        let page = self.pages.shown;
        let known = page == 0 || self.pages.further.contains_key(&page);
        let Phase::Done(pc) = &self.phase else {
            return;
        };
        if known || self.pages.loading {
            return;
        }
        let Some(ids) = pc.ids.chunks(SAMPLE).nth(page).map(<[String]>::to_vec) else {
            return;
        };
        tracing::info!(page = page + 1, "fetch page");
        self.pages.loading = true;
        let query_id = pc.query_id.clone();
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let gen = self.query_gen;
        let task = self.rt.spawn(async move {
            let result = client
                .fetch(&ids, &query_id)
                .await
                .map_err(|e| e.to_string());
            if let Err(ref e) = result {
                tracing::error!(error = %e, "fetching a page failed");
            }
            let _ = tx.send((gen, Msg::Page(page, result)));
            ctx.request_repaint();
        });
        self.pages.task.set(task.abort_handle());
    }

    pub(crate) fn page_arrived(
        &mut self,
        page: usize,
        result: Result<Vec<ResultEntry>, String>,
        ctx: &egui::Context,
    ) {
        self.pages.loading = false;
        if let Ok(listings) = &result {
            self.answers.keep_page(page, listings);
        }
        self.pages.further.insert(page, result);
        self.fetch_shown_page(ctx);
    }
}
