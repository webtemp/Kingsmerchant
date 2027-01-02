//! POE2 trade API client: prices a parsed [`parser::Item`] against the official trade API.

pub mod added_damage;
pub mod client;
mod combined_resistance;
pub mod definitions;
pub mod error;
pub mod exchange;
pub mod http;
pub mod icons;
pub mod impersonate;
pub mod market;
pub mod model;
pub mod mods;
pub mod poeprices;
pub mod price;
pub mod query;
pub mod rate_limit;
pub mod scout;
pub mod stat_text;
pub mod updates;
mod wording;

pub use added_damage::{equal_damage, is_added_damage, DamageMode, StatRange};
pub use client::{
    fetch_definitions, fetch_definitions_cached, fetch_leagues, poesessid_format, ClientConfig,
    League, PriceCheck, SessionIdFormat, SessionStatus, TradeClient, FETCH_BATCH,
};
pub use combined_resistance::equal_resistances;
pub use definitions::{
    source_only_id, unrevealed_affix_counts, ItemDefinitions, LocalContext, MappedLine, MappedStat,
    StatDefinitions,
};
pub use error::Error;
pub use exchange::{CurrencyDefinitions, CurrencyEntry, ExchangeCheck, ExchangeOffer};
pub use http::{HttpRequest, HttpResponse, HttpTransport, Method, ReqwestTransport};
pub use impersonate::{ImpersonateSettings, ImpersonateTransport};
pub use model::{
    Presence, Price, ResultEntry, SearchRequest, SearchResponse, StatGroup, StatValue,
};
pub use mods::{Affix, ModDefinitions, ModFamily, ModTier, Origin};
pub use poeprices::PriceEstimate;
pub use query::{
    build_detailed_query, build_search_query, build_simple_query, category_for,
    is_elemental_resistance, name_and_type, optional_base, DetailedFilters, EquipmentSelection,
    ListingStatus, MiscSelection, MiscState, PriceFilter, QueryOptions, ResistanceMode,
    StatSelection,
};
pub use rate_limit::{Bucket, Busy, RateLimiter};
pub use scout::{Rates, ScoutLeague, ScoutPrice};
