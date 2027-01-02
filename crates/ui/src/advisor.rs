use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use serde_json::Value;
use trade_api::{
    Affix, DetailedFilters, Error, LocalContext, MappedStat, Price, PriceCheck, PriceFilter,
    ResultEntry,
};

use crate::answers::{Answer, Asked, Search};
use crate::craft::{Choice, Imagined, Laid, Outcome, Slot};
use crate::model::{Msg, Phase};
use crate::query::{TaskSlot, EMPTY_PREFIX_STAT, EMPTY_SUFFIX_STAT};
use crate::{QuickModeApp, SAMPLE};

const TRIED_AT_ONCE: usize = 10;
const MOST_FAILURES: usize = 2;
const FEW_LISTINGS: u64 = 3;
// The price of the items to take ideas from, as a multiple of the price now.
const DEARER: [f64; 2] = [1.5, 4.0];
const SCOUTED: usize = 50;
const AFFIX_GROUPS: [&str; 4] = ["explicit", "fractured", "desecrated", "crafted"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unready {
    Corrupted,
    NoRoom,
    NoPrice,
    OldPrice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AdvisorState<'a> {
    LookingForIdeas,
    Trying {
        number: usize,
        of: usize,
    },
    WaitingForLimit {
        seconds: u64,
        next: Option<(usize, usize)>,
    },
    Finished,
    Stopped,
    EndedEarly(&'a str),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Suggestion<'a> {
    pub(crate) id: usize,
    pub(crate) affix: Affix,
    pub(crate) tier: u32,
    pub(crate) text: &'a str,
    pub(crate) tag: Option<&'static str>,
    pub(crate) outcome: Outcome,
    pub(crate) gain: Option<f64>,
    pub(crate) listings: u64,
    pub(crate) few_listings: bool,
    pub(crate) picked: bool,
}

impl Suggestion<'_> {
    fn rank(&self) -> u8 {
        match (&self.outcome, self.gain) {
            (Outcome::Price(_), Some(_)) => 0,
            (Outcome::Price(_), None) => 1,
            (Outcome::Failed, _) => 2,
            _ => 3,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Wanted {
    pub(crate) stats: Vec<String>,
    had: usize,
}

#[derive(Clone)]
pub(crate) struct Idea {
    pub(crate) imagined: Imagined,
    affix: Affix,
    tier: u32,
    pub(crate) text: String,
    pub(crate) tag: Option<&'static str>,
    pub(crate) gives: Vec<Wanted>,
    pub(crate) filters: DetailedFilters,
    pub(crate) search: Search,
}

impl Idea {
    fn is_on(&self, listing: &ResultEntry) -> bool {
        let hashes = &listing.item["extended"]["hashes"];
        let groups = AFFIX_GROUPS.iter().filter_map(|g| hashes[g].as_array());
        let hashes: Vec<&Value> = groups.flatten().collect();
        let more = |wanted: &Wanted| mods_giving(&hashes, &wanted.stats) > wanted.had;
        self.gives.iter().all(more)
    }

    // Of a few listings, one alone must not say much.
    pub(crate) fn share(&self, listings: &[ResultEntry]) -> f64 {
        let with = listings.iter().filter(|l| self.is_on(l)).count();
        with as f64 / listings.len().max(SAMPLE) as f64
    }
}

fn mods_giving(hashes: &[&Value], stats: &[String]) -> usize {
    let named = |h: &&&Value| {
        let stat = h[0].as_str().map(stat_of);
        stat.is_some_and(|stat| stats.iter().any(|s| s == stat))
    };
    let mods = |h: &&Value| h[1].as_array().map_or(1, |mods| mods.len().max(1));
    hashes.iter().filter(named).map(mods).sum()
}

fn stat_of(id: &str) -> &str {
    id.split_once('.').map_or(id, |(_, stat)| stat)
}

enum Stage {
    Scouting,
    Trying,
    Finished,
    Stopped,
    EndedEarly(String),
}

struct Picked {
    id: usize,
    before: Laid,
    without: Search,
}

struct Scan {
    mods: Vec<Imagined>,
    baseline: Search,
    ideas: Vec<Idea>,
    scouts: Vec<DetailedFilters>,
    dearer: Vec<ResultEntry>,
    queue: Vec<usize>,
    tried: usize,
    until: usize,
    failures: usize,
    stage: Stage,
    simplify: Arc<AtomicBool>,
    picked: Option<Picked>,
}

impl Scan {
    fn running(&self) -> bool {
        matches!(self.stage, Stage::Scouting | Stage::Trying)
    }

    // What sells at a higher price, and not at this one, goes first.
    fn queue_up(&mut self, alike: &[ResultEntry]) {
        let score = |idea: &Idea| idea.share(&self.dearer) - idea.share(alike);
        let scores: Vec<f64> = self.ideas.iter().map(score).collect();
        let mut order: Vec<usize> = (0..self.ideas.len()).collect();
        order.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
        let mut searches = vec![&self.baseline];
        order.retain(|id| {
            let search = &self.ideas[*id].search;
            let new = !searches.contains(&search);
            searches.push(search);
            new
        });
        let wanted = order.iter().filter(|id| scores[**id] > 0.0).count();
        let fill = order.split_off(wanted);
        order.extend(self.taking_turns(fill));
        self.queue = order;
        self.try_some();
    }

    fn try_some(&mut self) {
        self.until = self.queue.len().min(self.tried + TRIED_AT_ONCE);
        self.failures = 0;
        self.stage = Stage::Trying;
    }

    // What is left once those being tried are done.
    fn untried(&self) -> usize {
        let done = if self.running() {
            self.until
        } else {
            self.tried
        };
        self.queue.len() - done
    }

    fn taking_turns(&self, ids: Vec<usize>) -> Vec<usize> {
        let mut turns = [0; 2];
        let numbered = ids.into_iter().map(|id| {
            let turn = &mut turns[usize::from(self.ideas[id].affix == Affix::Suffix)];
            *turn += 1;
            (*turn, id)
        });
        let mut numbered: Vec<(usize, usize)> = numbered.collect();
        numbered.sort_by_key(|(turn, _)| *turn);
        numbered.into_iter().map(|(_, id)| id).collect()
    }

    fn shown(&self, mods: &[Imagined]) -> Option<usize> {
        let [top] = mods.strip_prefix(self.mods.as_slice())? else {
            return None;
        };
        let id = self.picked.as_ref()?.id;
        (self.ideas[id].imagined == *top).then_some(id)
    }
}

#[derive(Default)]
pub(crate) struct Advisor {
    scan: Option<Scan>,
    task: TaskSlot,
    gen: u64,
}

impl Advisor {
    pub(crate) fn running(&self) -> bool {
        self.scan.as_ref().is_some_and(Scan::running)
    }

    pub(crate) fn awaits(&self, gen: u64) -> bool {
        gen == self.gen && self.running()
    }

    pub(crate) fn searches(&self) -> impl Iterator<Item = &Search> {
        self.scan.iter().flat_map(|scan| {
            let queued = scan.queue[..scan.until]
                .iter()
                .map(|id| &scan.ideas[*id].search);
            queued.chain([&scan.baseline])
        })
    }

    fn abort(&mut self) {
        self.task.abort();
        self.gen = self.gen.wrapping_add(1);
    }
}

impl QuickModeApp {
    pub(crate) fn can_start_advisor(&self) -> bool {
        self.advisor_unready().is_none()
    }

    pub(crate) fn advisor_unready(&self) -> Option<Unready> {
        self.starting_point().err()
    }

    fn starting_point(&self) -> Result<(&Answer, Price), Unready> {
        let corrupted = self.item.as_ref().is_some_and(|item| item.corrupted);
        if corrupted && self.craft.ready() {
            return Err(Unready::Corrupted);
        }
        if self.fitting_mods().next().is_none() {
            return Err(Unready::NoRoom);
        }
        let searched = matches!(self.phase, Phase::Done(_)) && !self.filter_dirty;
        let search = self.current_search().filter(|_| searched);
        let answer = search.and_then(|s| self.answers.find(&s));
        let answer = answer.ok_or(Unready::NoPrice)?;
        let price = self.asking_price(&answer.found).ok_or(Unready::NoPrice)?;
        if answer.outdated() {
            return Err(Unready::OldPrice);
        }
        Ok((answer, price))
    }

    pub(crate) fn start_advisor(&mut self, ctx: &egui::Context) {
        let Ok((baseline, now)) = self.starting_point() else {
            return;
        };
        let scouts = DEARER.iter().rev();
        let scouts = scouts.filter_map(|times| self.scout_filters(&now, *times));
        let scan = Scan {
            mods: self.craft.mods().to_vec(),
            baseline: baseline.search.clone(),
            ideas: self.ideas(),
            scouts: scouts.collect(),
            dearer: Vec::new(),
            queue: Vec::new(),
            tried: 0,
            until: 0,
            failures: 0,
            stage: Stage::Scouting,
            simplify: Arc::new(AtomicBool::new(baseline.found.simplified)),
            picked: None,
        };
        tracing::info!(ideas = scan.ideas.len(), "looking for mods worth crafting");
        self.drop_advice();
        self.advisor.scan = Some(scan);
        self.scout_next(ctx);
    }

    fn scout_next(&mut self, ctx: &egui::Context) {
        let scan = self.advisor.scan.as_mut();
        match scan.and_then(|scan| scan.scouts.pop()) {
            Some(filters) => self.ask_for_advice(filters, SCOUTED, ctx),
            None => self.try_ideas(ctx),
        }
    }

    pub(crate) fn try_more(&mut self, ctx: &egui::Context) {
        let scan = self.advisor.scan.as_mut();
        if let Some(scan) = scan.filter(|s| !s.running() && s.untried() > 0) {
            scan.try_some();
            self.try_next(ctx);
        }
    }

    pub(crate) fn untried_mods(&self) -> usize {
        self.advisor.scan.as_ref().map_or(0, Scan::untried)
    }

    pub(crate) fn stop_advisor(&mut self) {
        if let Some(scan) = self.advisor.scan.as_mut().filter(|s| s.running()) {
            scan.stage = Stage::Stopped;
            self.advisor.abort();
        }
    }

    pub(crate) fn advisor_state(&self) -> Option<AdvisorState<'_>> {
        let scan = self.advisor.scan.as_ref()?;
        let (number, of) = (scan.tried + 1, scan.until);
        let next = matches!(scan.stage, Stage::Trying).then_some((number, of));
        if let Some(wait) = self.client.background_wait().filter(|_| scan.running()) {
            let seconds = (wait.as_millis() as u64).div_ceil(1000);
            return Some(AdvisorState::WaitingForLimit { seconds, next });
        }
        Some(match &scan.stage {
            Stage::Scouting => AdvisorState::LookingForIdeas,
            Stage::Trying => AdvisorState::Trying { number, of },
            Stage::Finished => AdvisorState::Finished,
            Stage::Stopped => AdvisorState::Stopped,
            Stage::EndedEarly(why) => AdvisorState::EndedEarly(why),
        })
    }

    pub(crate) fn advisor_baseline(&self) -> Option<Price> {
        let scan = self.advisor.scan.as_ref()?;
        self.asking_price(&self.answers.find(&scan.baseline)?.found)
    }

    pub(crate) fn suggestions(&self) -> Vec<Suggestion<'_>> {
        let Some(scan) = &self.advisor.scan else {
            return Vec::new();
        };
        let now = self.advisor_baseline();
        let shown = scan.shown(self.craft.mods());
        let tried = scan.queue[..scan.tried].iter();
        let mut out: Vec<Suggestion> = tried
            .map(|id| {
                let idea = &scan.ideas[*id];
                let found = self.answers.find(&idea.search).map(|a| &a.found);
                let price = found.and_then(|f| self.asking_price(f));
                let gain = price.as_ref().zip(now.as_ref()).and_then(|(then, now)| {
                    Some(self.converted(then.amount, &then.currency, &now.currency)? - now.amount)
                });
                let listings = found.map_or(0, |f| f.total);
                Suggestion {
                    id: *id,
                    affix: idea.affix,
                    tier: idea.tier,
                    text: &idea.text,
                    tag: idea.tag,
                    few_listings: price.is_some() && listings < FEW_LISTINGS,
                    outcome: match (found, price) {
                        (None, _) => Outcome::Failed,
                        (_, None) => Outcome::Unpriced,
                        (_, Some(price)) => Outcome::Price(price),
                    },
                    gain,
                    listings,
                    picked: shown == Some(*id),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            let gain = |s: &Suggestion| s.gain.unwrap_or_default();
            let by_gain = gain(b).total_cmp(&gain(a));
            a.rank().cmp(&b.rank()).then(by_gain)
        });
        out
    }

    pub(crate) fn pick_suggestion(&mut self, id: usize, ctx: &egui::Context) {
        // Out of reach of `drop_stale_advice` until the filters are laid out again.
        let Some(mut scan) = self.advisor.scan.take() else {
            return;
        };
        if scan.queue[..scan.tried].contains(&id) {
            let shown = scan.shown(self.craft.mods());
            if let Some(picked) = scan.picked.take() {
                self.lay_back(picked.before);
            }
            if shown == Some(id) {
                self.mods_imagined(ctx);
            } else {
                let before = self.laid();
                let Imagined { slot, choice, tier } = scan.ideas[id].imagined;
                self.imagine(slot, choice, tier, ctx);
                let without = self.search_with(&scan.mods);
                scan.picked = without.map(|without| Picked {
                    id,
                    before,
                    without,
                });
            }
        }
        self.advisor.scan = Some(scan);
    }
}

impl QuickModeApp {
    pub(crate) fn drop_advice(&mut self) {
        if self.advisor.scan.take().is_some() {
            self.advisor.abort();
        }
    }

    // A pick, its tier and its own filters may change, the item below it may not.
    pub(crate) fn drop_stale_advice(&mut self) {
        let Some(scan) = &self.advisor.scan else {
            return;
        };
        let above = self.craft.mods().strip_prefix(scan.mods.as_slice());
        let same_mod = |picked: &&Picked, top: &Imagined| {
            let imagined = &scan.ideas[picked.id].imagined;
            (imagined.slot, imagined.choice) == (top.slot, top.choice)
        };
        let (picked, below) = match above {
            Some([]) => (false, Some(&scan.baseline)),
            Some([top]) => {
                let picked = scan.picked.as_ref().filter(|p| same_mod(p, top));
                (true, picked.map(|p| &p.without))
            }
            _ => (false, None),
        };
        let holds = below.is_some_and(|b| self.search_with(&scan.mods).as_ref() == Some(b));
        if !holds {
            self.drop_advice();
        } else if let Some(scan) = self.advisor.scan.as_mut().filter(|_| !picked) {
            scan.picked = None;
        }
    }

    pub(crate) fn advised(&mut self, answer: Result<PriceCheck, Error>, ctx: &egui::Context) {
        // The league may have changed without a new search yet.
        self.drop_stale_advice();
        let scouting = |scan: &Scan| matches!(scan.stage, Stage::Scouting);
        if self.advisor.scan.as_ref().is_some_and(scouting) {
            self.scouted(answer, ctx);
            return;
        }
        if let Ok(found) = &answer {
            self.learn_rates(found, ctx);
        }
        let Some(scan) = &mut self.advisor.scan else {
            return;
        };
        if let Err(e) = &answer {
            tracing::warn!(error = %e, "trying a mod failed");
        }
        match answer {
            Err(e) if e.is_lockout() => scan.stage = Stage::EndedEarly(e.to_string()),
            Ok(found) => {
                self.keep_advice(found, ctx);
                self.try_next(ctx);
            }
            Err(e) => {
                scan.failures += 1;
                let search = &scan.ideas[scan.queue[scan.tried]].search;
                self.answers.forget(search);
                scan.tried += 1;
                if scan.failures < MOST_FAILURES {
                    self.try_next(ctx);
                } else {
                    scan.stage = Stage::EndedEarly(e.to_string());
                }
            }
        }
    }

    fn scouted(&mut self, answer: Result<PriceCheck, Error>, ctx: &egui::Context) {
        let Some(scan) = &mut self.advisor.scan else {
            return;
        };
        match answer {
            Err(e) if e.is_lockout() => {
                scan.stage = Stage::EndedEarly(e.to_string());
                return;
            }
            Err(e) => tracing::warn!(error = %e, "looking for dearer items failed"),
            Ok(found) => {
                // The next one could only find the same ones again.
                if found.total <= found.listings.len() as u64 {
                    scan.scouts.clear();
                }
                scan.dearer.extend(found.listings);
            }
        }
        self.scout_next(ctx);
    }

    fn keep_advice(&mut self, found: PriceCheck, ctx: &egui::Context) {
        self.check_session_behind_results(ctx);
        let Some(scan) = &mut self.advisor.scan else {
            return;
        };
        let search = scan.ideas[scan.queue[scan.tried]].search.clone();
        scan.tried += 1;
        scan.failures = 0;
        let asked = Asked {
            anonymous: self.session_anonymity(),
            check_covers: true,
            at: Instant::now(),
        };
        self.keep_answer(search, found, asked);
    }

    fn try_ideas(&mut self, ctx: &egui::Context) {
        if let Some(scan) = &mut self.advisor.scan {
            let alike = self.answers.find(&scan.baseline);
            scan.queue_up(alike.map_or(&[], |a| &a.found.listings));
        }
        let known = self.advisor.searches().filter_map(|s| self.answers.find(s));
        known.for_each(|answer| self.learn_rates(&answer.found, ctx));
        self.try_next(ctx);
    }

    fn learn_rates(&self, found: &PriceCheck, ctx: &egui::Context) {
        let prices = found
            .listings
            .iter()
            .filter_map(|l| l.listing.price.as_ref());
        let currencies: HashSet<&String> = prices.map(|p| &p.currency).collect();
        for currency in currencies {
            self.fetch_rates(currency.clone(), ctx);
        }
    }

    fn try_next(&mut self, ctx: &egui::Context) {
        let Some(scan) = &mut self.advisor.scan else {
            return;
        };
        while let Some(id) = scan.queue[..scan.until].get(scan.tried) {
            let idea = &scan.ideas[*id];
            let known = self.answers.find(&idea.search);
            if known.is_none_or(Answer::outdated) {
                let filters = idea.filters.clone();
                self.ask_for_advice(filters, SAMPLE, ctx);
                return;
            }
            scan.tried += 1;
            scan.failures = 0;
        }
        scan.stage = Stage::Finished;
    }

    fn ask_for_advice(&mut self, filters: DetailedFilters, most: usize, ctx: &egui::Context) {
        let (Some(scan), Some(item)) = (&self.advisor.scan, self.item.clone()) else {
            return;
        };
        let simplify = Arc::clone(&scan.simplify);
        let client = Arc::clone(&self.client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let gen = self.advisor.gen;
        let task = self.rt.spawn(async move {
            let found = client
                .price_check_in_background(&item, &filters, most, &simplify)
                .await;
            let _ = tx.send((gen, Msg::Advised(Box::new(found))));
            ctx.request_repaint();
        });
        self.advisor.task.set(task.abort_handle());
    }

    fn fitting_mods(&self) -> impl Iterator<Item = (Slot, usize, &Choice)> {
        let free = [Affix::Prefix, Affix::Suffix].into_iter();
        let free = free.filter(|affix| self.free_slots(*affix) > 0);
        free.map(Slot::Free).flat_map(|slot| {
            let choices = self.choices(slot, "").into_iter();
            choices.map(move |(at, choice)| (slot, at, choice))
        })
    }

    fn ideas(&self) -> Vec<Idea> {
        let Some(item) = &self.item else {
            return Vec::new();
        };
        let local = LocalContext::for_item(item);
        let stats = self.client.stats();
        let worn = self.imagined_item();
        let affixes = worn.iter().flat_map(|item| &item.modifiers);
        let affixes = affixes.filter(|m| Affix::of(&m.kind).is_some());
        let given = |m| -> Vec<String> {
            let mapped = stats.map_modifier(m, local).into_iter();
            mapped.map(|s| stat_of(&s.id).to_string()).collect()
        };
        let worn: Vec<Vec<String>> = affixes.map(given).collect();
        let wanted = |stat: MappedStat| {
            let ids = [&stat.id].into_iter().chain(stats.twins(&stat.id));
            let stats: Vec<String> = ids.map(|id| stat_of(id).to_string()).collect();
            let gives = |m: &&Vec<String>| m.iter().any(|s| stats.contains(s));
            let had = worn.iter().filter(gives).count();
            Wanted { stats, had }
        };
        let idea = |(slot, at, choice): (Slot, usize, &Choice)| {
            let best = choice.best_tier()?;
            let tier = &choice.tiers[best];
            let imagined = Imagined {
                slot,
                choice: at,
                tier: best,
            };
            let mut mods = self.craft.mods().to_vec();
            mods.push(imagined.clone());
            let (rows, equipment) = self.filters_with(&mods)?;
            let mapped = stats.map_modifier(&tier.modifier, local).into_iter();
            Some(Idea {
                imagined,
                affix: choice.affix,
                tier: tier.number(),
                text: tier.line(),
                tag: choice.tag(),
                gives: mapped.map(wanted).collect(),
                filters: self.detailed_with(&rows, &equipment),
                search: self.search_for(&rows, &equipment)?,
            })
        };
        self.fitting_mods().filter_map(idea).collect()
    }

    fn scout_filters(&self, now: &Price, times: f64) -> Option<DetailedFilters> {
        let mut filters = self.detailed_filters();
        let counts_room = |id: &str| [EMPTY_PREFIX_STAT, EMPTY_SUFFIX_STAT].contains(&id);
        filters.stats.retain(|s| !counts_room(&s.id));
        let own = filters.stats.iter().filter(|s| s.enabled).count();
        filters.at_least = Some(own.div_ceil(2) as u32);
        filters.price = self.dearer(now, times, &filters.price)?;
        Some(filters)
    }

    fn dearer(&self, now: &Price, times: f64, asked: &PriceFilter) -> Option<PriceFilter> {
        let floor = now.amount * times;
        let own = asked.currency.as_deref();
        // The site reads bounds without a currency as Exalted, and with one finds no other.
        let unit = own.unwrap_or("exalted");
        let (floor, currency) = match self.converted(floor, &now.currency, unit) {
            Some(floor) => (floor, own),
            None if asked.is_empty() => (floor, Some(now.currency.as_str())),
            None => return None,
        };
        let min = asked.min.unwrap_or_default().max(floor);
        let dearer = PriceFilter {
            min: Some(min),
            max: asked.max,
            currency: currency.map(str::to_string),
        };
        asked.max.is_none_or(|most| min <= most).then_some(dearer)
    }

    fn converted(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        if from == to {
            return Some(amount);
        }
        let unit = self.in_exalted(to).filter(|unit| *unit > 0.0)?;
        Some(amount * self.in_exalted(from)? / unit)
    }
}

#[cfg(test)]
impl Advisor {
    pub(crate) fn ideas(&self) -> Vec<Idea> {
        let ideas = self.scan.iter().flat_map(|s| &s.ideas);
        ideas.cloned().collect()
    }

    pub(crate) fn queue(&self) -> Vec<usize> {
        self.scan.as_ref().map_or_default(|s| s.queue.clone())
    }

    pub(crate) fn gen(&self) -> u64 {
        self.gen
    }
}

impl QuickModeApp {
    pub(crate) fn advice_taken(&self) -> bool {
        let scan = self.advisor.scan.as_ref();
        scan.is_some_and(|scan| self.craft.mods() != scan.mods)
    }

    // The mods of the item with each idea on it.
    pub(crate) fn mods_with_ideas(&self) -> Vec<Vec<Imagined>> {
        let with = |scan: &Scan, idea: &Idea| {
            let mods = scan.mods.iter().chain([&idea.imagined]);
            mods.cloned().collect()
        };
        let scan = self.advisor.scan.iter();
        scan.flat_map(|scan| scan.ideas.iter().map(move |idea| with(scan, idea)))
            .collect()
    }
}
