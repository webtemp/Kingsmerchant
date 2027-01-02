//! The trade client: search + fetch + price-check operations.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parser::Item;

use crate::definitions::{ItemDefinitions, StatDefinitions};
use crate::error::Error;
use crate::exchange::{CurrencyDefinitions, ExchangeCheck};
use crate::http::{HttpRequest, HttpResponse, HttpTransport, Method};
use crate::market::{self, Market, MarketPrice, Names};
use crate::model::{FetchResponse, Price, ResultEntry, SearchRequest, SearchResponse};
use crate::price::{self, Pricing};
use crate::query::{
    build_detailed_query, build_search_query, build_simple_query, DetailedFilters, QueryOptions,
};
use crate::rate_limit::{Busy, RateLimiter};
use crate::scout::{self, Rates, ScoutPrice};

pub const FETCH_BATCH: usize = 10;

const SCOUT_TTL: Duration = Duration::from_mins(10);
// poe2scout's origin can stall for 20s+ on cache misses; fall back to the exchange fast.
const SCOUT_TIMEOUT: Duration = Duration::from_secs(5);
const DIVINE_TIMEOUT: Duration = Duration::from_secs(2);
const SCOUT_RETRY: Duration = Duration::from_secs(30);
const NAMES_TTL: Duration = Duration::from_hours(24);
const MARKET_HOURS: u64 = 4;
const MAX_ATTEMPTS: u32 = 3;
const MIN_BACKOFF: Duration = Duration::from_secs(2);
const MAX_SLEEP: Duration = Duration::from_mins(1);
// Short on purpose: transient challenges clear quickly; persistent ones want the impersonation toggle.
const CLOUDFLARE_COOLDOWN: Duration = Duration::from_secs(30);
const SPARE_RECHECK: Duration = Duration::from_secs(1);
const SEARCH: &str = "trade2/search";
const FETCH: &str = "trade2/fetch";

#[derive(Clone, Copy)]
enum Pace {
    Normal,
    // Leaves half of every limit to the user and never retries a 429.
    Background,
}

#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub base_url: String,
    pub league: String,
    pub realm: Option<String>,
    pub scout_base_url: String,
    pub estimate_base_url: String,
    pub market_base_url: String,
    pub names_base_url: String,
    pub cache_dir: Option<PathBuf>,
}

impl ClientConfig {
    pub fn new(league: impl Into<String>) -> Self {
        ClientConfig {
            base_url: "https://www.pathofexile.com".to_string(),
            league: league.into(),
            realm: None,
            scout_base_url: crate::scout::DEFAULT_BASE_URL.to_string(),
            estimate_base_url: crate::poeprices::DEFAULT_BASE_URL.to_string(),
            market_base_url: market::DEFAULT_BASE_URL.to_string(),
            names_base_url: crate::icons::DEFAULT_BASE_URL.to_string(),
            cache_dir: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PriceCheck {
    pub query_id: String,
    pub ids: Vec<String>,
    pub total: u64,
    pub listings: Vec<ResultEntry>,
    /// The site found the full search too complex.
    pub simplified: bool,
}

impl PriceCheck {
    pub fn asking_price(
        &self,
        pricing: Pricing,
        worth: impl Fn(&str) -> Option<f64>,
    ) -> Option<Price> {
        let cheapest = self.cheapest(pricing.sample()).into_iter();
        let prices: Vec<Price> = cheapest.filter_map(|e| e.listing.price.clone()).collect();
        pricing.of(&prices, worth)
    }

    pub fn cheapest(&self, n: usize) -> Vec<&ResultEntry> {
        price::cheapest(&self.listings, n)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionIdFormat {
    Empty,
    WellFormed,
    Malformed,
}

/// Classify a raw `POESESSID`. The 32-hex shape doubles as a header-safety guard.
#[must_use]
pub fn poesessid_format(raw: &str) -> SessionIdFormat {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        SessionIdFormat::Empty
    } else if trimmed.len() == 32 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        SessionIdFormat::WellFormed
    } else {
        SessionIdFormat::Malformed
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStatus {
    Valid { account: Option<String> },
    Invalid,
    Unknown(String),
}

#[derive(Default)]
struct ScoutCache {
    divine: HashMap<String, (f64, Instant)>,
    divine_failed_at: Option<Instant>,
    currencies: HashMap<(String, String), (ScoutPrice, Instant)>,
    unpriced: HashMap<(String, String), (Instant, Duration)>,
    markets: HashMap<(String, u64), Result<Arc<Market>, Instant>>,
    names: Option<(Arc<Names>, Instant)>,
}

pub struct TradeClient<T: HttpTransport> {
    transport: T,
    config: ClientConfig,
    league: RwLock<String>,
    poesessid: RwLock<Option<String>>,
    stats: StatDefinitions,
    items: ItemDefinitions,
    currencies: CurrencyDefinitions,
    scout_cache: StdMutex<ScoutCache>,
    limiter: StdMutex<RateLimiter>,
    waits: StdMutex<Vec<Instant>>,
    background_waits: StdMutex<Vec<Instant>>,
}

impl<T: HttpTransport> TradeClient<T> {
    pub fn new(
        transport: T,
        config: ClientConfig,
        stats: StatDefinitions,
        items: ItemDefinitions,
        currencies: CurrencyDefinitions,
    ) -> Self {
        TradeClient {
            league: RwLock::new(config.league.clone()),
            poesessid: RwLock::new(None),
            transport,
            config,
            stats,
            items,
            currencies,
            scout_cache: StdMutex::new(ScoutCache::default()),
            limiter: StdMutex::new(RateLimiter::new()),
            waits: StdMutex::new(Vec::new()),
            background_waits: StdMutex::new(Vec::new()),
        }
    }

    pub fn retry_in(&self) -> Option<Duration> {
        let penalty = self.limited(|rl, now| rl.penalty_until(now));
        left(penalty.max(latest(&self.waits))?)
    }

    pub fn background_wait(&self) -> Option<Duration> {
        left(latest(&self.background_waits)?)
    }

    pub fn league(&self) -> String {
        self.league.read().expect("league lock").clone()
    }

    pub fn set_league(&self, league: impl Into<String>) {
        *self.league.write().expect("league lock") = league.into();
    }

    /// Only a well-formed value is stored; anything else clears it (keeps a bad value out of the Cookie header).
    pub fn set_poesessid(&self, sessid: Option<String>) {
        let normalized = sessid
            .filter(|s| poesessid_format(s) == SessionIdFormat::WellFormed)
            .map(|s| s.trim().to_string());
        *self.poesessid.write().expect("poesessid lock") = normalized;
    }

    pub fn has_poesessid(&self) -> bool {
        self.poesessid.read().expect("poesessid lock").is_some()
    }

    fn cookie_header(&self) -> Option<String> {
        self.poesessid
            .read()
            .expect("poesessid lock")
            .as_ref()
            .map(|s| format!("POESESSID={s}"))
    }

    /// Validate the configured `POESESSID` against the account-profile endpoint.
    pub async fn validate_session(&self) -> SessionStatus {
        let Some(cookie) = self.cookie_header() else {
            return SessionStatus::Invalid;
        };
        let request = HttpRequest {
            method: Method::Get,
            url: format!("{}/api/profile", self.config.base_url),
            headers: vec![("Cookie".to_string(), cookie)],
            body: None,
        };
        match self.send_now(request).await {
            Err(Error::RateLimited { wait }) => SessionStatus::Unknown(format!(
                "rate limited for another {}s",
                wait.as_secs().max(1)
            )),
            Err(Error::Cloudflare { status }) => {
                SessionStatus::Unknown(format!("Cloudflare bot-check (HTTP {status})"))
            }
            Ok(resp) if resp.status == 429 => {
                SessionStatus::Unknown("rate limited (HTTP 429)".to_string())
            }
            Ok(resp) if resp.is_success() => {
                let account = serde_json::from_str::<serde_json::Value>(&resp.body)
                    .ok()
                    .and_then(|v| {
                        v.get("name")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string)
                    });
                SessionStatus::Valid { account }
            }
            Ok(resp) if resp.status == 401 || resp.status == 403 => SessionStatus::Invalid,
            Ok(resp) => SessionStatus::Unknown(format!("unexpected HTTP {}", resp.status)),
            Err(e) => SessionStatus::Unknown(e.to_string()),
        }
    }

    pub fn stats(&self) -> &StatDefinitions {
        &self.stats
    }

    pub fn items(&self) -> &ItemDefinitions {
        &self.items
    }

    pub fn currencies(&self) -> &CurrencyDefinitions {
        &self.currencies
    }

    pub fn config(&self) -> &ClientConfig {
        &self.config
    }

    /// Submit a search query, returning the query id + result hashes.
    pub async fn search(&self, request: &SearchRequest) -> Result<SearchResponse, Error> {
        self.search_at(request, Pace::Normal).await
    }

    async fn search_at(
        &self,
        request: &SearchRequest,
        pace: Pace,
    ) -> Result<SearchResponse, Error> {
        let body =
            serde_json::to_string(request).map_err(|e| Error::decode("search request", e))?;
        let url = self.with_realm(format!(
            "{}/api/trade2/search/{}",
            self.config.base_url,
            crate::http::percent_encode(&self.league())
        ));
        let resp = self
            .send_at(
                HttpRequest {
                    method: Method::Post,
                    url,
                    headers: Vec::new(),
                    body: Some(body),
                },
                pace,
            )
            .await?;
        let resp = ok_or_api_error(resp)?;
        serde_json::from_str(&resp.body).map_err(|e| Error::decode("search response", e))
    }

    /// Fetch listing details for `ids`, batching at [`FETCH_BATCH`]; null entries dropped, order preserved.
    pub async fn fetch(&self, ids: &[String], query_id: &str) -> Result<Vec<ResultEntry>, Error> {
        self.fetch_at(ids, query_id, Pace::Normal).await
    }

    async fn fetch_at(
        &self,
        ids: &[String],
        query_id: &str,
        pace: Pace,
    ) -> Result<Vec<ResultEntry>, Error> {
        let mut out = Vec::new();
        for chunk in ids.chunks(FETCH_BATCH) {
            let csv = chunk.join(",");
            let mut url = format!(
                "{}/api/trade2/fetch/{}?query={}",
                self.config.base_url, csv, query_id
            );
            if let Some(realm) = &self.config.realm {
                url.push_str("&realm=");
                url.push_str(realm);
            }
            let resp = self
                .send_at(
                    HttpRequest {
                        method: Method::Get,
                        url,
                        headers: Vec::new(),
                        body: None,
                    },
                    pace,
                )
                .await?;
            let resp = ok_or_api_error(resp)?;
            let parsed: FetchResponse =
                serde_json::from_str(&resp.body).map_err(|e| Error::decode("fetch response", e))?;
            out.extend(parsed.result.into_iter().flatten());
        }
        Ok(out)
    }

    /// Quick-mode price check: build query from the item, search, then fetch up to `max_listings`.
    pub async fn price_check(
        &self,
        item: &Item,
        opts: QueryOptions,
        max_listings: usize,
    ) -> Result<PriceCheck, Error> {
        let request = build_search_query(item, &self.stats, &self.items, opts);
        self.run_query(&request, max_listings, Pace::Normal).await
    }

    /// Detailed-mode price check: filters come from the UI instead of base-type defaults.
    pub async fn price_check_detailed(
        &self,
        item: &Item,
        filters: &DetailedFilters,
        max_listings: usize,
    ) -> Result<PriceCheck, Error> {
        let simplify = AtomicBool::new(false);
        self.detailed_at(item, filters, max_listings, Pace::Normal, &simplify)
            .await
    }

    /// `simplify` is set once the site finds a search too complex, and spares the next ones that try.
    pub async fn price_check_in_background(
        &self,
        item: &Item,
        filters: &DetailedFilters,
        max_listings: usize,
        simplify: &AtomicBool,
    ) -> Result<PriceCheck, Error> {
        self.detailed_at(item, filters, max_listings, Pace::Background, simplify)
            .await
    }

    async fn detailed_at(
        &self,
        item: &Item,
        filters: &DetailedFilters,
        max_listings: usize,
        pace: Pace,
        simplify: &AtomicBool,
    ) -> Result<PriceCheck, Error> {
        let simple = build_simple_query(item, &self.items, filters);
        if !simplify.load(Ordering::Relaxed) {
            let request = self.detailed_request(item, filters);
            let answer = self.run_query(&request, max_listings, pace).await;
            let refused = answer.as_ref().is_err_and(Error::is_too_complex);
            if !refused || simple == request {
                return answer;
            }
            simplify.store(true, Ordering::Relaxed);
        }
        let found = self.run_query(&simple, max_listings, pace).await?;
        Ok(PriceCheck {
            simplified: true,
            ..found
        })
    }

    /// The site takes more complex searches from those who are logged in.
    pub fn detailed_request(&self, item: &Item, filters: &DetailedFilters) -> SearchRequest {
        if self.has_poesessid() {
            build_detailed_query(item, &self.items, filters)
        } else {
            build_simple_query(item, &self.items, filters)
        }
    }

    /// Price a stackable item via the bulk exchange: one POST, no fetch round, cheapest-first.
    pub async fn price_check_exchange(
        &self,
        want_id: &str,
        pay: &str,
    ) -> Result<ExchangeCheck, Error> {
        let body = crate::exchange::exchange_body(want_id, pay, "online")?;
        let url = self.with_realm(format!(
            "{}/api/trade2/exchange/{}",
            self.config.base_url,
            crate::http::percent_encode(&self.league())
        ));
        let resp = self
            .send(HttpRequest {
                method: Method::Post,
                url,
                headers: Vec::new(),
                body: Some(body),
            })
            .await?;
        let resp = ok_or_api_error(resp)?;
        crate::exchange::parse_exchange(&resp.body, want_id, pay)
    }

    /// Price a stackable from the in-game exchange's trades, else from poe2scout.
    /// `Ok(None)` when neither knows it.
    pub async fn scout_price(
        &self,
        exchange_id: &str,
        name: &str,
    ) -> Result<Option<ScoutPrice>, Error> {
        let name = self.currencies.name_of(exchange_id).unwrap_or(name);
        let (known, traded) = tokio::join!(
            self.scout_value(exchange_id, name),
            tokio::time::timeout(SCOUT_TIMEOUT, self.market_price(name))
        );
        match traded.ok().flatten() {
            Some(traded) => {
                let known = known.ok().flatten();
                Ok(Some(ScoutPrice::from_market(known, name, traded)))
            }
            None => known,
        }
    }

    /// Looks further back only for an item nobody traded in the last hour.
    async fn market_price(&self, name: &str) -> Option<MarketPrice> {
        let league = self.league();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let this_hour = now - now % market::HOUR;
        for back in 1..=MARKET_HOURS {
            let hour = this_hour - back * market::HOUR;
            let Some(market) = self.market(&league, hour).await else {
                continue;
            };
            let divine = if market.knows_divine() {
                None
            } else {
                self.scout_divine_price(&league).await
            };
            if let Some(price) = market.price(name, divine) {
                return Some(price);
            }
        }
        None
    }

    async fn market(&self, league: &str, hour: u64) -> Option<Arc<Market>> {
        let key = (league.to_string(), hour);
        {
            let mut cache = self.scout_cache.lock().expect("scout cache lock");
            let oldest = hour.saturating_sub(MARKET_HOURS * market::HOUR);
            cache.markets.retain(|(_, at), _| *at >= oldest);
            match cache.markets.get(&key) {
                Some(Ok(market)) => return Some(Arc::clone(market)),
                Some(Err(at)) if at.elapsed() < SCOUT_RETRY => return None,
                _ => {}
            }
        }
        let found = match self.item_names().await {
            Ok(names) => {
                let base = &self.config.market_base_url;
                market::fetch_market(&self.transport, base, league, &names, hour).await
            }
            Err(e) => Err(e),
        };
        let found = found.map(Arc::new).map_err(|e| {
            tracing::debug!(error = %e, hour, "currency exchange trades failed");
            Instant::now()
        });
        let market = found.as_ref().ok().cloned();
        let mut cache = self.scout_cache.lock().expect("scout cache lock");
        cache.markets.insert(key, found);
        market
    }

    async fn item_names(&self) -> Result<Arc<Names>, Error> {
        let known = lock(&self.scout_cache).names.clone();
        if let Some((names, _)) = known.filter(|(_, at)| at.elapsed() < NAMES_TTL) {
            return Ok(names);
        }
        let (base, dir) = (&self.config.names_base_url, &self.config.cache_dir);
        let names = market::fetch_names(&self.transport, base, dir.as_deref()).await?;
        let names = Arc::new(names);
        lock(&self.scout_cache).names = Some((Arc::clone(&names), Instant::now()));
        Ok(names)
    }

    async fn scout_value(
        &self,
        exchange_id: &str,
        name: &str,
    ) -> Result<Option<ScoutPrice>, Error> {
        let league = self.league();
        if let Some(price) = self.cached_scout(&league, exchange_id) {
            return Ok(Some(price));
        }

        let divine = async { Ok::<_, Error>(self.scout_divine_price(&league).await) };
        let currency = async {
            tokio::time::timeout(
                SCOUT_TIMEOUT,
                self.scout_currency(&league, exchange_id, name),
            )
            .await
            .map_err(|_| Error::Transport("poe2scout did not respond in time".to_string()))?
        };
        let (divine_price, raw) = tokio::try_join!(divine, currency)?;
        let Some(raw) = raw else {
            return Ok(None);
        };

        let price = scout::price_from_currency(&raw, divine_price);
        self.scout_cache
            .lock()
            .expect("scout cache lock")
            .currencies
            .insert(
                (league, exchange_id.to_string()),
                (price.clone(), Instant::now()),
            );
        Ok(Some(price))
    }

    /// Exchange rates for turning a price in `currency` into Exalted, Chaos and Divine.
    pub async fn rates(&self, currency: &str) -> Option<Rates> {
        let divine = self
            .scout_divine_price(&self.league())
            .await
            .filter(|r| *r > 0.0);
        let (chaos, other) = tokio::join!(self.in_exalted("chaos"), async {
            match currency {
                "exalted" | "chaos" | "divine" => None,
                id => self.in_exalted(id).await,
            }
        });
        let unit = match currency {
            "exalted" => Some(1.0),
            "chaos" => chaos,
            "divine" => divine,
            _ => other,
        };
        Some(Rates {
            unit: unit?,
            chaos,
            divine,
        })
    }

    async fn in_exalted(&self, id: &str) -> Option<f64> {
        let key = (self.league(), id.to_string());
        {
            let cache = self.scout_cache.lock().expect("scout cache lock");
            let known = cache.currencies.get(&key);
            if let Some((price, _)) = known.filter(|(_, at)| at.elapsed() < SCOUT_TTL) {
                return Some(price.exalted).filter(|e| *e > 0.0);
            }
            let missed = cache.unpriced.get(&key);
            if missed.is_some_and(|(at, wait)| at.elapsed() < *wait) {
                return None;
            }
        }
        let name = self.currencies.name_of(id).unwrap_or_default();
        let wait = match self.scout_value(id, name).await {
            Ok(Some(price)) => return Some(price.exalted).filter(|e| *e > 0.0),
            Ok(None) => SCOUT_TTL,
            Err(e) => {
                tracing::debug!(error = %e, id, "poe2scout rate failed");
                SCOUT_RETRY
            }
        };
        let mut cache = self.scout_cache.lock().expect("scout cache lock");
        cache.unpriced.insert(key, (Instant::now(), wait));
        None
    }

    async fn scout_currency(
        &self,
        league: &str,
        exchange_id: &str,
        name: &str,
    ) -> Result<Option<scout::ScoutCurrency>, Error> {
        let slug = scout::slugify(name);
        let mut candidates = vec![exchange_id];
        if !slug.is_empty() && slug != exchange_id {
            candidates.push(&slug);
        }
        for api_id in candidates {
            let base = &self.config.scout_base_url;
            if let Some(c) =
                scout::fetch_currency(&self.transport, base, league, api_id, "exalted").await?
            {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    fn cached_scout(&self, league: &str, exchange_id: &str) -> Option<ScoutPrice> {
        let cache = self.scout_cache.lock().expect("scout cache lock");
        cache
            .currencies
            .get(&(league.to_string(), exchange_id.to_string()))
            .filter(|(price, at)| {
                let ttl = if price.divine_price.is_some() {
                    SCOUT_TTL
                } else {
                    SCOUT_RETRY
                };
                at.elapsed() < ttl
            })
            .map(|(price, _)| price.clone())
    }

    /// The cached Divine rate (Exalted per Divine) for `league`, refreshed from poe2scout.
    async fn scout_divine_price(&self, league: &str) -> Option<f64> {
        let stale = {
            let cache = self.scout_cache.lock().expect("scout cache lock");
            let known = cache.divine.get(league).copied();
            if let Some((rate, at)) = known {
                if at.elapsed() < SCOUT_TTL {
                    return Some(rate);
                }
            }
            let stale = known.map(|(rate, _)| rate);
            if cache
                .divine_failed_at
                .is_some_and(|t| t.elapsed() < SCOUT_RETRY)
            {
                return stale;
            }
            stale
        };
        let fetch = scout::fetch_leagues(&self.transport, &self.config.scout_base_url);
        let rate = match tokio::time::timeout(DIVINE_TIMEOUT, fetch).await {
            Ok(Ok(leagues)) => scout::resolve_divine_price(&leagues, league),
            Ok(Err(e)) => {
                tracing::debug!(error = %e, "poe2scout leagues fetch failed");
                None
            }
            Err(_) => {
                tracing::debug!("poe2scout leagues fetch timed out");
                None
            }
        };
        let mut cache = self.scout_cache.lock().expect("scout cache lock");
        if let Some(rate) = rate {
            cache
                .divine
                .insert(league.to_string(), (rate, Instant::now()));
            cache.divine_failed_at = None;
            Some(rate)
        } else {
            cache.divine_failed_at = Some(Instant::now());
            stale
        }
    }

    /// Teleport into a seller's hideout. Has an in-game effect; fire only on explicit user action.
    pub async fn teleport_to_hideout(&self, token: &str) -> Result<(), Error> {
        let url = format!("{}/api/trade2/whisper", self.config.base_url);
        let body = serde_json::json!({ "token": token }).to_string();
        let resp = self
            .send_now(HttpRequest {
                method: Method::Post,
                url,
                headers: vec![
                    ("X-Requested-With".to_string(), "XMLHttpRequest".to_string()),
                    ("Origin".to_string(), self.config.base_url.clone()),
                    (
                        "Referer".to_string(),
                        format!("{}/trade2", self.config.base_url),
                    ),
                ],
                body: Some(body),
            })
            .await?;
        ok_or_api_error(resp)?;
        Ok(())
    }

    async fn run_query(
        &self,
        request: &SearchRequest,
        max_listings: usize,
        pace: Pace,
    ) -> Result<PriceCheck, Error> {
        let search = self.search_at(request, pace).await?;
        let first = &search.result[..max_listings.min(search.result.len())];
        let listings = self.fetch_at(first, &search.id, pace).await?;
        Ok(PriceCheck {
            query_id: search.id,
            ids: search.result,
            total: search.total,
            listings,
            simplified: false,
        })
    }

    /// Secondary ML price estimate from poeprices.info (detailed mode only).
    pub async fn price_estimate(
        &self,
        item_text: &str,
    ) -> Result<Option<crate::poeprices::PriceEstimate>, Error> {
        crate::poeprices::price_estimate(
            &self.transport,
            &self.config.estimate_base_url,
            &self.league(),
            item_text,
        )
        .await
    }

    fn with_realm(&self, mut url: String) -> String {
        if let Some(realm) = &self.config.realm {
            url.push_str("?realm=");
            url.push_str(realm);
        }
        url
    }

    fn limited<R>(&self, f: impl FnOnce(&mut RateLimiter, Instant) -> R) -> R {
        f(&mut lock(&self.limiter), clock())
    }

    fn cloudflare_cooldown(&self, status: u16) {
        self.limited(|rl, now| rl.penalize(now, CLOUDFLARE_COOLDOWN));
        tracing::warn!(
            status,
            "Cloudflare bot-check; backing off {}s",
            CLOUDFLARE_COOLDOWN.as_secs()
        );
    }

    fn try_acquire(&self, key: &str) -> Result<Instant, Duration> {
        self.limited(|rl, now| rl.try_acquire(key, now).map(|()| now))
    }

    async fn acquire(&self, key: &str) -> Result<Instant, Error> {
        loop {
            let delay = match self.try_acquire(key) {
                Ok(at) => return Ok(at),
                Err(delay) => delay,
            };
            if delay > MAX_SLEEP {
                tracing::warn!(seconds = delay.as_secs(), "rate limited, not waiting");
                return Err(Error::RateLimited { wait: delay });
            }
            tracing::warn!(
                seconds = delay.as_secs(),
                "rate limited, retrying in {}s",
                delay.as_secs()
            );
            let _waiting = Waiting::new(&self.waits, clock() + delay);
            tokio::time::sleep(delay).await;
        }
    }

    async fn acquire_spare(&self, key: &str) -> Result<Instant, Error> {
        let others: &[&str] = if key == SEARCH { &[FETCH] } else { &[] };
        let mut _waiting = None;
        loop {
            let spare =
                |rl: &mut RateLimiter, now| rl.try_acquire_spare(key, others, now).map(|()| now);
            let delay = match self.limited(spare) {
                Ok(at) => return Ok(at),
                Err(Busy::Lockout(wait)) => return Err(Error::RateLimited { wait }),
                Err(Busy::Full(delay)) => delay,
            };
            _waiting = Some(Waiting::new(&self.background_waits, clock() + delay));
            tokio::time::sleep(delay.min(SPARE_RECHECK)).await;
        }
    }

    async fn send_at(&self, request: HttpRequest, pace: Pace) -> Result<HttpResponse, Error> {
        match pace {
            Pace::Normal => self.send(request).await,
            Pace::Background => self.send_spare(request).await,
        }
    }

    async fn send_spare(&self, mut request: HttpRequest) -> Result<HttpResponse, Error> {
        let key = limit_key(&request.url);
        let at = self.acquire_spare(&key).await?;
        self.add_cookie(&mut request);
        self.send_once(&key, at, request).await
    }

    /// Send one request through the rate-limit gate, retrying through a 429.
    async fn send(&self, mut request: HttpRequest) -> Result<HttpResponse, Error> {
        self.add_cookie(&mut request);
        let key = limit_key(&request.url);
        for attempt in 0..MAX_ATTEMPTS {
            let at = self.acquire(&key).await?;
            let response = self.dispatch(&key, at, request.clone()).await?;
            if response.status == 429 {
                let backoff = MIN_BACKOFF * 2u32.pow(attempt);
                self.limited(|rl, now| rl.back_off(&key, now, backoff));
                if attempt + 1 < MAX_ATTEMPTS {
                    tracing::warn!("got 429, honouring rate-limit headers and retrying");
                    continue;
                }
            }
            return Ok(response);
        }
        unreachable!("loop returns on the final attempt")
    }

    async fn send_now(&self, mut request: HttpRequest) -> Result<HttpResponse, Error> {
        self.add_cookie(&mut request);
        let key = limit_key(&request.url);
        let at = self
            .try_acquire(&key)
            .map_err(|wait| Error::RateLimited { wait })?;
        self.send_once(&key, at, request).await
    }

    async fn send_once(
        &self,
        key: &str,
        at: Instant,
        request: HttpRequest,
    ) -> Result<HttpResponse, Error> {
        let response = self.dispatch(key, at, request).await?;
        if response.status == 429 {
            self.limited(|rl, now| rl.back_off(key, now, MIN_BACKOFF));
        }
        Ok(response)
    }

    async fn dispatch(
        &self,
        key: &str,
        at: Instant,
        request: HttpRequest,
    ) -> Result<HttpResponse, Error> {
        // Only a failed connect frees the slot; anything later, or a mid-flight drop, may have reached the server.
        let response = match self.transport.execute(request).await {
            Ok(response) => response,
            Err(e) => {
                if matches!(e, Error::Connect(_)) {
                    self.limited(|rl, _| rl.release(key, at));
                }
                return Err(e);
            }
        };
        self.limited(|rl, now| rl.observe(key, &response.headers, now));

        // A Cloudflare bot-check carries no useful headers and retrying it only deepens the flag.
        if is_cloudflare_challenge(&response) {
            self.cloudflare_cooldown(response.status);
            return Err(Error::Cloudflare {
                status: response.status,
            });
        }
        Ok(response)
    }

    fn add_cookie(&self, request: &mut HttpRequest) {
        if request
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("cookie"))
        {
            return;
        }
        if let Some(cookie) = self.cookie_header() {
            request.headers.push(("Cookie".to_string(), cookie));
        }
    }
}

fn clock() -> Instant {
    tokio::time::Instant::now().into_std()
}

fn lock<T>(m: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn latest(waits: &StdMutex<Vec<Instant>>) -> Option<Instant> {
    lock(waits).iter().max().copied()
}

fn left(until: Instant) -> Option<Duration> {
    let left = until.checked_duration_since(clock());
    left.filter(|d| !d.is_zero())
}

struct Waiting<'a> {
    waits: &'a StdMutex<Vec<Instant>>,
    until: Instant,
}

impl<'a> Waiting<'a> {
    fn new(waits: &'a StdMutex<Vec<Instant>>, until: Instant) -> Self {
        lock(waits).push(until);
        Waiting { waits, until }
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut waits = lock(self.waits);
        if let Some(i) = waits.iter().position(|&t| t == self.until) {
            waits.swap_remove(i);
        }
    }
}

fn limit_key(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let api = path.split_once("/api/").map_or(path, |(_, rest)| rest);
    api.split('/').take(2).collect::<Vec<_>>().join("/")
}

/// Fetch the live `trade2/data/stats` + `data/items` + `data/static` snapshots.
pub async fn fetch_definitions<T: HttpTransport>(
    transport: &T,
    base_url: &str,
) -> Result<(StatDefinitions, ItemDefinitions, CurrencyDefinitions), Error> {
    let stats_json = get_body(transport, &format!("{base_url}/api/trade2/data/stats")).await?;
    let items_json = get_body(transport, &format!("{base_url}/api/trade2/data/items")).await?;
    let static_json = get_body(transport, &format!("{base_url}/api/trade2/data/static")).await?;
    Ok((
        StatDefinitions::from_json(&stats_json)?,
        ItemDefinitions::from_json(&items_json)?,
        CurrencyDefinitions::from_json(&static_json)?,
    ))
}

/// [`fetch_definitions`], falling back per file to the last good copy in `cache_dir`.
///
/// Each successful fetch refreshes the cache; an error only surfaces when there is no usable copy.
pub async fn fetch_definitions_cached<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    cache_dir: &std::path::Path,
) -> Result<(StatDefinitions, ItemDefinitions, CurrencyDefinitions), Error> {
    let mut source = DefsSource {
        transport,
        base_url,
        cache_dir,
        offline: false,
    };
    Ok((
        source
            .load(
                "stats",
                StatDefinitions::from_json,
                StatDefinitions::is_empty,
            )
            .await?,
        source
            .load("items", ItemDefinitions::from_json, |d| d.base_count() == 0)
            .await?,
        source
            .load(
                "static",
                CurrencyDefinitions::from_json,
                CurrencyDefinitions::is_empty,
            )
            .await?,
    ))
}

struct DefsSource<'a, T> {
    transport: &'a T,
    base_url: &'a str,
    cache_dir: &'a std::path::Path,
    offline: bool,
}

impl<T: HttpTransport> DefsSource<'_, T> {
    async fn load<D>(
        &mut self,
        name: &str,
        parse: fn(&str) -> Result<D, Error>,
        is_empty: fn(&D) -> bool,
    ) -> Result<D, Error> {
        let path = self.cache_dir.join(format!("{name}.json"));
        let from_disk = || {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|b| parse(&b).ok())
                .filter(|d| !is_empty(d))
        };
        if self.offline {
            if let Some(defs) = from_disk() {
                return Ok(defs);
            }
        }
        let url = format!("{}/api/trade2/data/{name}", self.base_url);
        let fresh = match get_body(self.transport, &url).await {
            Ok(body) => parse(&body).map(|d| (d, body)),
            Err(e) => {
                self.offline = true;
                Err(e)
            }
        };
        match fresh {
            Ok((defs, body)) if !is_empty(&defs) => {
                if let Err(e) = write_atomic(&path, &body) {
                    tracing::warn!(error = %e, path = %path.display(), "could not cache definitions");
                }
                Ok(defs)
            }
            Ok((defs, _)) => {
                tracing::warn!(file = name, "definitions came back empty");
                Ok(from_disk().unwrap_or(defs))
            }
            Err(e) => match from_disk() {
                Some(defs) => {
                    tracing::warn!(error = %e, file = name, "definitions fetch failed; using cached copy");
                    Ok(defs)
                }
                None => Err(e),
            },
        }
    }
}

pub(crate) fn write_atomic(path: &std::path::Path, body: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, path)
}

/// A trade league as offered by `trade2/data/leagues`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct League {
    pub id: String,
    pub text: String,
}

/// Fetch the list of POE2 trade leagues for the league selector.
pub async fn fetch_leagues<T: HttpTransport>(
    transport: &T,
    base_url: &str,
) -> Result<Vec<League>, Error> {
    #[derive(serde::Deserialize)]
    struct Wrapper {
        result: Vec<League>,
    }
    let body = get_body(transport, &format!("{base_url}/api/trade2/data/leagues")).await?;
    let parsed: Wrapper = serde_json::from_str(&body).map_err(|e| Error::decode("leagues", e))?;
    Ok(parsed.result)
}

pub(crate) async fn get_body<T: HttpTransport>(transport: &T, url: &str) -> Result<String, Error> {
    let resp = transport
        .execute(HttpRequest {
            method: Method::Get,
            url: url.to_string(),
            headers: Vec::new(),
            body: None,
        })
        .await?;
    ok_or_api_error(resp).map(|r| r.body)
}

fn ok_or_api_error(resp: HttpResponse) -> Result<HttpResponse, Error> {
    if resp.is_success() {
        Ok(resp)
    } else {
        Err(Error::Api {
            status: resp.status,
            body: resp.body,
        })
    }
}

/// Whether a response is a Cloudflare bot-check interstitial rather than a real
/// API reply: a challenge status plus the tell-tale `cf-mitigated` header or the
/// "Just a moment…" challenge-platform markers in the HTML body.
fn is_cloudflare_challenge(resp: &HttpResponse) -> bool {
    if !matches!(resp.status, 403 | 429 | 503) {
        return false;
    }
    resp.headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("cf-mitigated"))
        || resp.body.contains("Just a moment")
        || resp.body.contains("challenge-platform")
        || resp.body.contains("__cf_chl")
        || resp.body.contains("cf_chl_opt")
}

#[cfg(test)]
mod tests {
    use super::{is_cloudflare_challenge, poesessid_format, HttpResponse, SessionIdFormat};

    fn resp(status: u16, headers: Vec<(&str, &str)>, body: &str) -> HttpResponse {
        HttpResponse {
            status,
            headers: headers
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.to_string(),
        }
    }

    #[test]
    fn detects_cloudflare_challenge_by_body_and_header() {
        assert!(is_cloudflare_challenge(&resp(
            429,
            vec![],
            "<html><title>Just a moment...</title></html>"
        )));
        assert!(is_cloudflare_challenge(&resp(
            403,
            vec![("cf-mitigated", "challenge")],
            "{}"
        )));
    }

    #[test]
    fn real_api_responses_are_not_flagged() {
        // A genuine GGG 429 rate-limit (JSON body, no Cloudflare markers).
        assert!(!is_cloudflare_challenge(&resp(
            429,
            vec![("x-rate-limit-policy", "trade")],
            "{\"error\":{\"code\":3,\"message\":\"rate limit\"}}"
        )));
        // A normal success.
        assert!(!is_cloudflare_challenge(&resp(
            200,
            vec![],
            "{\"result\":[]}"
        )));
    }

    #[test]
    fn well_formed_poesessid_is_32_hex() {
        let sid = "0123456789abcdef0123456789ABCDEF";
        assert_eq!(poesessid_format(sid), SessionIdFormat::WellFormed);
        assert_eq!(
            poesessid_format("  0123456789abcdef0123456789abcdef \n"),
            SessionIdFormat::WellFormed
        );
    }

    #[test]
    fn blank_poesessid_is_empty() {
        assert_eq!(poesessid_format(""), SessionIdFormat::Empty);
        assert_eq!(poesessid_format("   \t\n"), SessionIdFormat::Empty);
    }

    #[test]
    fn bad_paste_is_malformed() {
        assert_eq!(
            poesessid_format("POESESSID=0123456789abcdef0123456789abcdef"),
            SessionIdFormat::Malformed
        );
        assert_eq!(poesessid_format("deadbeef"), SessionIdFormat::Malformed);
        assert_eq!(
            poesessid_format("0123456789abcdef0123456789abcdeg"),
            SessionIdFormat::Malformed
        );
        assert_eq!(
            poesessid_format("0123456789abcdef\n0123456789abcde"),
            SessionIdFormat::Malformed
        );
    }
}
