//! Persistent settings at `$XDG_CONFIG_HOME/kingsmerchant/config.json`.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::Context as _;

use platform::KeySource;
use serde::{Deserialize, Deserializer, Serialize};
use trade_api::{DamageMode, ResistanceMode};

use crate::asking::{DEFAULT_MEDIAN_SIZE, PRICINGS};
use crate::Look;

pub(crate) const DEFAULT_CACHE_TTL_SECS: u32 = 30;
pub(crate) const MAX_CACHE_TTL_SECS: u32 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Trade league id; empty = auto-resolve current non-HC league at startup.
    pub league: String,
    /// True once the user picks a league; while false it's re-derived each startup.
    pub league_pinned: bool,
    /// Realm (`pc` / `sony` / `xbox`); `None` = pc.
    pub realm: Option<String>,
    pub implicits_off_by_default: bool,
    /// Stat filters whose label contains any of these substrings start unticked.
    pub filters_off_by_default: Vec<String>,
    /// Filter mins seeded at this percentage of the rolled value. 1..=100.
    pub filter_min_percent: u32,
    /// Cache lifetime in seconds; `0` disables, capped at 120s.
    pub cache_ttl_secs: u32,
    /// How the big price is worked out: `p25` (default) / `median` / `trimmed`.
    pub pricing: String,
    /// How many of the cheapest listings `median` looks at: 3, 5 or 10.
    pub median_size: u32,
    /// The last picked ways to match rolls: `fungible` / `specific` / `total`.
    #[serde(deserialize_with = "or_default")]
    pub resistance_mode: ResistanceMode,
    /// `any-element` / `with-physical` (default) / `exact`.
    #[serde(deserialize_with = "or_default")]
    pub damage_mode: DamageMode,
    /// Chat command for the macro hotkey; `null` disables it.
    pub f5_command: Option<String>,
    /// Second chat macro (default `/exit`, on F2); `null` disables it.
    pub macro2_command: Option<String>,
    /// Rebindable hotkeys, e.g. `"Ctrl+C"`, `"F5"`, `"Escape"`.
    pub hotkey_quick: String,
    pub hotkey_macro: String,
    pub hotkey_macro2: String,
    pub hotkey_close: String,
    /// Opens settings; fires regardless of focused window.
    pub hotkey_settings: String,
    /// How the hotkeys are noticed: `x11` (default) / `evdev`, which needs the `input` group.
    #[serde(deserialize_with = "or_default")]
    pub key_source: KeySource,
    /// `tracing` level: `auto`/`off`/`error`/`warn`/`info`/`debug`/`trace`. `RUST_LOG` overrides.
    pub log_level: String,
    /// Only fire price-check / macro hotkeys while POE2 is focused.
    pub require_poe2_focus: bool,
    /// `securable` (default) / `online` / `available` / `any`.
    pub trade_status: String,
    /// `center` (default) / `fixed` / `at-cursor` (unimplemented, falls back to center).
    pub position_mode: String,
    /// Fixed-mode top-left position, in output-logical pixels from the top-left.
    pub fixed_x: i32,
    pub fixed_y: i32,
    // What the Strip look opens with: `listings`, `filters`, `item` or `price`.
    pub unfold: String,
    /// Ask GitHub once a day whether there is a newer version.
    pub update_check: bool,
    /// Read a reward row off the screen when Ctrl+C copies nothing. Needs `tesseract`.
    pub read_rewards_on_screen: bool,
    /// Emit the per-second overlay performance log.
    pub perf_metrics: bool,
    /// `POESESSID` cookie (32-hex); sent only to pathofexile.com. Treat like a password.
    pub poesessid: Option<String>,
    /// Route requests through a Chrome-emulating client to get past Cloudflare's
    /// bot-check. Off by default; needs [`cf_clearance`](Self::cf_clearance).
    #[serde(default)]
    pub impersonate: bool,
    /// `cf_clearance` cookie from the browser, used only when `impersonate` is on.
    #[serde(default)]
    pub cf_clearance: Option<String>,
    pub look: Look,
    pub theme: ThemeConfig,
    // Whose colours `theme` holds; differs from `look` only after a hand edit.
    #[serde(default)]
    pub theme_look: String,
    // The colours of the looks not in use, by look id.
    pub look_themes: BTreeMap<String, ThemeConfig>,
}

/// Hex `#rrggbb` colours (malformed → default); rarity/frame colours stay in-game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub accent_gold: String,
    pub affix_blue: String,
    pub online_dot: String,
    pub header_bg: String,
    pub overlay_fill: String,
    pub overlay_stroke: String,
    /// Popup background opacity, `0.0`..=`1.0`.
    pub opacity: f32,
}

fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl Default for ThemeConfig {
    fn default() -> Self {
        ThemeConfig {
            accent_gold: "#e6c25a".to_string(),
            affix_blue: "#8a8af0".to_string(),
            online_dot: "#4cd137".to_string(),
            header_bg: "#17171c".to_string(),
            overlay_fill: "#2c2e36".to_string(),
            overlay_stroke: "#50525e".to_string(),
            opacity: 1.0,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            league: String::new(),
            league_pinned: false,
            realm: None,
            implicits_off_by_default: true,
            filters_off_by_default: vec![
                "Life Regeneration per second".to_string(),
                "Light Radius".to_string(),
            ],
            filter_min_percent: 100,
            cache_ttl_secs: DEFAULT_CACHE_TTL_SECS,
            pricing: "p25".to_string(),
            median_size: DEFAULT_MEDIAN_SIZE,
            resistance_mode: ResistanceMode::default(),
            damage_mode: DamageMode::default(),
            f5_command: Some("/hideout".to_string()),
            macro2_command: Some("/exit".to_string()),
            hotkey_quick: "Ctrl+C".to_string(),
            hotkey_macro: "F5".to_string(),
            hotkey_macro2: "F2".to_string(),
            hotkey_close: "Escape".to_string(),
            hotkey_settings: "Ctrl+Alt+S".to_string(),
            key_source: KeySource::default(),
            log_level: "auto".to_string(),
            require_poe2_focus: true,
            trade_status: "securable".to_string(),
            position_mode: "center".to_string(),
            fixed_x: 100,
            fixed_y: 100,
            unfold: "listings".to_string(),
            update_check: true,
            read_rewards_on_screen: false,
            perf_metrics: false,
            poesessid: None,
            impersonate: false,
            cf_clearance: None,
            look: Look::default(),
            theme: ThemeConfig::default(),
            theme_look: Look::default().id().to_string(),
            look_themes: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Whether a stat filter with this `label` should start unticked.
    pub fn filter_off_by_default(&self, label: &str, is_implicit: bool) -> bool {
        if is_implicit && self.implicits_off_by_default {
            return true;
        }
        let lower = label.to_lowercase();
        self.filters_off_by_default
            .iter()
            .any(|p| lower.contains(&p.to_lowercase()))
    }

    /// `~/.config/kingsmerchant/config.json` (honouring `XDG_CONFIG_HOME`; `%APPDATA%` on Windows).
    pub fn path() -> PathBuf {
        base_dir("XDG_CONFIG_HOME", "APPDATA", ".config")
            .join("kingsmerchant")
            .join("config.json")
    }

    /// `~/.cache/kingsmerchant/definitions` (honouring `XDG_CACHE_HOME`; `%LOCALAPPDATA%` on Windows).
    pub fn definitions_cache_dir() -> PathBuf {
        base_dir("XDG_CACHE_HOME", "LOCALAPPDATA", ".cache")
            .join("kingsmerchant")
            .join("definitions")
    }

    /// Load from disk (defaults when missing), written back to seed/backfill the file.
    /// `Err` on an invalid file, which is backed up (never clobbering an older backup) and left untouched.
    pub fn load() -> anyhow::Result<Self> {
        Self::load_from(&Self::path())
    }

    fn load_from(path: &Path) -> anyhow::Result<Self> {
        let config = match Self::read_from(path) {
            Ok(found) => found.unwrap_or_default(),
            Err(e) => {
                match backup_file(path) {
                    Ok(bak) => tracing::error!(
                        path = %path.display(),
                        backup = %bak.display(),
                        error = %format!("{e:#}"),
                        "config.json is invalid; using defaults in memory and not overwriting it"
                    ),
                    Err(be) => tracing::error!(
                        path = %path.display(),
                        error = %format!("{e:#}"),
                        backup_error = %format!("{be:#}"),
                        "config.json is invalid and could not be backed up; using defaults in memory"
                    ),
                }
                return Err(e);
            }
        };
        if let Err(e) = config.save_to(path) {
            tracing::warn!(path = %path.display(), error = %e, "could not write config");
        }
        Ok(config)
    }

    /// Clamp hand-edited values into their valid ranges.
    fn normalize(&mut self) {
        self.filter_min_percent = self.filter_min_percent.clamp(1, 100);
        // Out-of-range TTL falls back to the default rather than clamping to the cap.
        if !(0..=MAX_CACHE_TTL_SECS).contains(&self.cache_ttl_secs) {
            self.cache_ttl_secs = DEFAULT_CACHE_TTL_SECS;
        }
        if !PRICINGS.iter().any(|(id, _)| *id == self.pricing) {
            self.pricing = "p25".to_string();
        }
        if ![3, 5, 10].contains(&self.median_size) {
            self.median_size = DEFAULT_MEDIAN_SIZE;
        }
        self.look_themes.retain(|id, _| !Look::is_retired(id));
        self.settle_theme();
    }

    pub fn set_look(&mut self, look: Look) {
        self.settle_theme();
        self.look = look;
        self.settle_theme();
    }

    // Each look keeps its own colours: `theme` is the current look's, the rest wait in `look_themes`.
    fn settle_theme(&mut self) {
        let look = self.look.id();
        let owner = std::mem::replace(&mut self.theme_look, look.to_string());
        if owner.is_empty() || owner == look {
            return;
        }
        let ours = self.look_themes.remove(look).unwrap_or_default();
        let theirs = std::mem::replace(&mut self.theme, ours);
        if theirs != ThemeConfig::default() && !Look::is_retired(&owner) {
            self.look_themes.insert(owner, theirs);
        }
    }

    fn colours(&self, look: Look) -> ThemeConfig {
        if look == self.look {
            return self.theme.clone();
        }
        self.look_themes.get(look.id()).cloned().unwrap_or_default()
    }

    fn set_colours(&mut self, look: Look, colours: ThemeConfig) {
        if look == self.look {
            self.theme = colours;
        } else {
            self.look_themes.insert(look.id().to_string(), colours);
        }
    }

    // Three-way: takes what changed from `base` to `ours`, except where this file changed it too.
    fn carry_changes(&mut self, base: &Synced, ours: &Config) -> anyhow::Result<bool> {
        let fields = |c: &Config| -> anyhow::Result<serde_json::Map<_, _>> {
            Ok(serde_json::from_value(serde_json::to_value(c)?)?)
        };
        let (was, now, mut file) = (fields(&base.config)?, fields(ours)?, fields(self)?);
        let mut carried = false;
        for (key, value) in now {
            let themed = ["look", "theme", "theme_look", "look_themes"].contains(&key.as_str());
            let edited = base.on_disk && file.get(&key) != was.get(&key);
            if !themed && !edited && was.get(&key) != Some(&value) {
                carried |= file.insert(key, value.clone()).as_ref() != Some(&value);
            }
        }
        let mut merged: Config = serde_json::from_value(file.into())?;
        for look in Look::ALL {
            let (was, now, file) = (
                base.config.colours(look),
                ours.colours(look),
                merged.colours(look),
            );
            if now != was && now != file && !(base.on_disk && file != was) {
                merged.set_colours(look, now);
                carried = true;
            }
        }
        let (was, file) = (base.config.look, merged.look);
        if ours.look != was && ours.look != file && !(base.on_disk && file != was) {
            merged.set_look(ours.look);
            carried = true;
        }
        *self = merged;
        Ok(carried)
    }

    pub fn load_no_write() -> Self {
        let path = Self::path();
        Self::read_from(&path)
            .unwrap_or_else(|e| {
                tracing::error!(path = %path.display(), error = %format!("{e:#}"), "invalid config; using defaults");
                None
            })
            .unwrap_or_default()
    }

    pub fn read_from(path: &Path) -> anyhow::Result<Option<Self>> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        Self::parse(path, &bytes).map(Some)
    }

    pub(crate) fn parse(path: &Path, bytes: &[u8]) -> anyhow::Result<Self> {
        let mut config: Config =
            serde_json::from_slice(bytes).with_context(|| format!("parsing {}", path.display()))?;
        if config.theme_look.is_empty() {
            let raw: serde_json::Value = serde_json::from_slice(bytes)?;
            let retired = raw["look"].as_str().filter(|id| Look::is_retired(id));
            config.theme_look = retired.unwrap_or_default().to_string();
        }
        config.normalize();
        Ok(config)
    }

    /// Write back to disk via a temp file + atomic rename (so readers never see a truncated file).
    pub fn save(&self) -> anyhow::Result<Option<PathBuf>> {
        self.save_to(&Self::path())
    }

    fn save_to(&self, path: &Path) -> anyhow::Result<Option<PathBuf>> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let backup = match Self::read_from(path) {
            Ok(_) => None,
            Err(_) => Some(backup_file(path).context("backing up the invalid config.json")?),
        };
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        let written =
            write_private(&tmp, json.as_bytes(), false).and_then(|()| std::fs::rename(&tmp, path));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        record_own_write(path, json.as_bytes());
        Ok(backup)
    }
}

fn base_dir(xdg_var: &str, windows_var: &str, home_subdir: &str) -> PathBuf {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    };
    let home = || {
        var("HOME")
            .or_else(|| var("USERPROFILE"))
            .map(|h| h.join(home_subdir))
    };
    var(xdg_var)
        .or_else(|| cfg!(windows).then(|| var(windows_var)).flatten())
        .or_else(home)
        .unwrap_or_else(|| PathBuf::from(home_subdir))
}

#[derive(Debug, Clone, Copy, Default)]
struct OwnWrite {
    seq: u64,
    hash: Option<u64>,
}

static OWN_WRITES: Mutex<BTreeMap<PathBuf, OwnWrite>> = Mutex::new(BTreeMap::new());

fn own_writes() -> MutexGuard<'static, BTreeMap<PathBuf, OwnWrite>> {
    OWN_WRITES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn content_hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn record_own_write(path: &Path, bytes: &[u8]) {
    let mut writes = own_writes();
    let entry = writes.entry(path.to_path_buf()).or_default();
    entry.seq += 1;
    entry.hash = Some(content_hash(bytes));
}

pub(crate) fn own_write_seq(path: &Path) -> u64 {
    own_writes().get(path).map_or(0, |w| w.seq)
}

pub(crate) fn is_own_write(path: &Path, bytes: &[u8]) -> bool {
    own_writes()
        .get(path)
        .is_some_and(|w| w.hash == Some(content_hash(bytes)))
}

// A newer save than `seq` keeps its hash.
pub(crate) fn forget_own_write(path: &Path, seq: u64) {
    if let Some(write) = own_writes().get_mut(path).filter(|w| w.seq == seq) {
        write.hash = None;
    }
}

// `POE_LEAGUE` / `POE_REALM`: applied in memory for this run, never written to disk.
#[derive(Debug, Default)]
pub(crate) struct EnvOverrides {
    league: Option<String>,
    realm: Option<String>,
}

impl EnvOverrides {
    pub(crate) fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        EnvOverrides {
            league: var("POE_LEAGUE"),
            realm: var("POE_REALM"),
        }
    }
}

// The effective config that `config.json` last agreed with, or the defaults standing in for it.
#[derive(Debug)]
struct Synced {
    config: Config,
    on_disk: bool,
}

#[derive(Debug)]
pub(crate) struct ConfigFile {
    path: PathBuf,
    invalid: Option<String>,
    synced: Option<Synced>,
    overrides: EnvOverrides,
    disk_league: String,
    disk_realm: Option<String>,
}

impl ConfigFile {
    pub(crate) fn new(path: PathBuf) -> Self {
        ConfigFile {
            path,
            invalid: None,
            synced: None,
            overrides: EnvOverrides::default(),
            disk_league: String::new(),
            disk_realm: None,
        }
    }

    pub(crate) fn with_overrides(mut self, overrides: EnvOverrides) -> Self {
        self.overrides = overrides;
        self
    }

    pub(crate) fn league_overridden(&self) -> bool {
        self.overrides.league.is_some()
    }

    // Turns a config read from disk into the effective one, remembering the shadowed values.
    pub(crate) fn apply_overrides(&mut self, config: &mut Config) {
        if let Some(league) = &self.overrides.league {
            self.disk_league = std::mem::replace(&mut config.league, league.clone());
        }
        if let Some(realm) = &self.overrides.realm {
            self.disk_realm = config.realm.replace(realm.clone());
        }
    }

    pub(crate) fn wrote_since(&self, seq: u64) -> bool {
        own_write_seq(&self.path) != seq
    }

    // An override the user has since changed in-app is dropped, so their pick persists.
    fn on_disk(&mut self, config: &Config) -> Config {
        let mut disk = config.clone();
        match &self.overrides.league {
            Some(league) if *league == config.league => disk.league.clone_from(&self.disk_league),
            Some(_) => self.overrides.league = None,
            None => {}
        }
        match &self.overrides.realm {
            Some(realm) if config.realm.as_ref() == Some(realm) => {
                disk.realm.clone_from(&self.disk_realm);
            }
            Some(_) => self.overrides.realm = None,
            None => {}
        }
        disk
    }

    pub(crate) fn matching_changed(&self, now: &Config) -> bool {
        let modes = |c: &Config| (c.resistance_mode, c.damage_mode);
        let synced = self.synced.as_ref();
        synced.is_some_and(|s| modes(&s.config) != modes(now))
    }

    pub(crate) fn invalid(&self) -> Option<&str> {
        self.invalid.as_deref()
    }

    pub(crate) fn set_invalid(&mut self, error: Option<String>) {
        self.invalid = error;
    }

    pub(crate) fn mark_synced(&mut self, config: &Config) {
        let config = self.on_disk(config);
        self.synced = Some(Synced {
            config,
            on_disk: self.invalid.is_none(),
        });
    }

    // Returns whether `new` took over in-app changes that the broken file kept from being saved.
    pub(crate) fn reloaded(&mut self, ours: &Config, new: &mut Config) -> bool {
        let blocked = self.invalid.take().is_some();
        self.apply_overrides(new);
        let base = self.synced.take().filter(|_| blocked);
        self.mark_synced(new);
        base.is_some_and(|base| {
            new.carry_changes(&base, ours).unwrap_or_else(|e| {
                tracing::error!(error = %e, "could not carry unsaved settings over");
                false
            })
        })
    }

    pub(crate) fn save_implicit(&mut self, config: &Config) -> anyhow::Result<bool> {
        let disk = self.on_disk(config);
        if self.invalid.is_some() {
            return Ok(false);
        }
        if let Err(e) = Config::read_from(&self.path) {
            let error = format!("{e:#}");
            tracing::warn!(%error, "config.json is invalid; keeping the change in memory only");
            self.invalid = Some(error);
            forget_own_write(&self.path, own_write_seq(&self.path));
            return Ok(false);
        }
        disk.save_to(&self.path)?;
        self.mark_synced(config);
        Ok(true)
    }

    pub(crate) fn save_explicit(&mut self, config: &Config) -> anyhow::Result<Option<PathBuf>> {
        let backup = self.on_disk(config).save_to(&self.path)?;
        self.invalid = None;
        self.mark_synced(config);
        Ok(backup)
    }
}

fn backup_file(path: &Path) -> anyhow::Result<PathBuf> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let prefix = format!(
        "{}.bak",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix)
                && std::fs::read(entry.path()).is_ok_and(|b| b == bytes)
            {
                return Ok(entry.path());
            }
        }
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    for n in 0..1000 {
        let name = if n == 0 {
            format!("{prefix}-{secs}")
        } else {
            format!("{prefix}-{secs}-{n}")
        };
        let candidate = path.with_file_name(name);
        match write_private(&candidate, &bytes, true) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                let _ = std::fs::remove_file(&candidate);
                return Err(e).with_context(|| format!("writing {}", candidate.display()));
            }
        }
    }
    anyhow::bail!("no free backup name next to {}", path.display())
}

fn write_private(path: &Path, bytes: &[u8], new: bool) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true);
    if new {
        opts.create_new(true);
    } else {
        opts.create(true).truncate(true);
    }
    // Owner-only: the file holds the POESESSID.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_off_by_default_matches_implicits_and_noise_substrings() {
        let cfg = Config::default();
        assert!(cfg.filter_off_by_default("anything", true));
        assert!(cfg.filter_off_by_default("increased Light Radius", false));
        assert!(cfg.filter_off_by_default("LIGHT RADIUS bonus", false));
        assert!(!cfg.filter_off_by_default("+50 to maximum Life", false));
    }

    #[test]
    fn config_round_trips_through_json() {
        let json = serde_json::to_string(&Config::default()).expect("serialize");
        let back: Config = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(
            back.filter_min_percent,
            Config::default().filter_min_percent
        );
        assert_eq!(back.cache_ttl_secs, DEFAULT_CACHE_TTL_SECS);
        assert_eq!(back.hotkey_quick, "Ctrl+C");
        assert_eq!(back.trade_status, "securable");
    }

    #[test]
    fn reading_the_screen_is_off_until_asked_for() {
        let read = |json: &str| serde_json::from_str::<Config>(json).expect("valid config");
        assert!(!Config::default().read_rewards_on_screen);
        assert!(!read(r#"{"hotkey_quick":"F9"}"#).read_rewards_on_screen);
        assert!(read(r#"{"read_rewards_on_screen":true}"#).read_rewards_on_screen);
    }

    #[test]
    fn key_source_defaults_to_x11_and_survives_a_bad_value() {
        let read = |json: &str| serde_json::from_str::<Config>(json).expect("valid config");
        assert_eq!(read(r#"{"hotkey_quick":"F9"}"#).key_source, KeySource::X11);
        assert_eq!(
            read(r#"{"key_source":"evdev"}"#).key_source,
            KeySource::Evdev
        );
        for bad in [r#""magic""#, "7", "null", "{}"] {
            let config = read(&format!(r#"{{"hotkey_quick":"F9","key_source":{bad}}}"#));
            assert_eq!(config.key_source, KeySource::X11, "{bad}");
            assert_eq!(config.hotkey_quick, "F9");
        }
        let evdev = Config {
            key_source: KeySource::Evdev,
            ..Config::default()
        };
        let json = serde_json::to_string(&evdev).expect("serialize");
        assert!(json.contains(r#""key_source":"evdev""#), "{json}");
        assert_eq!(read(&json).key_source, KeySource::Evdev);
    }

    #[test]
    fn normalize_keeps_valid_values_and_repairs_bad_ones() {
        let normalized = |ttl, pct| {
            let mut c = Config {
                cache_ttl_secs: ttl,
                filter_min_percent: pct,
                ..Config::default()
            };
            c.normalize();
            c
        };
        assert_eq!(normalized(0, 50).cache_ttl_secs, 0);
        assert_eq!(
            normalized(MAX_CACHE_TTL_SECS, 50).cache_ttl_secs,
            MAX_CACHE_TTL_SECS
        );
        assert_eq!(normalized(999, 50).cache_ttl_secs, DEFAULT_CACHE_TTL_SECS);
        assert_eq!(normalized(30, 0).filter_min_percent, 1);
        assert_eq!(normalized(30, 250).filter_min_percent, 100);
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kingsmerchant-config-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        dir
    }

    #[test]
    fn missing_file_seeds_defaults() {
        let dir = scratch_dir("missing");
        let path = dir.join("config.json");
        assert!(Config::read_from(&path)
            .expect("missing is not an error")
            .is_none());
        let cfg = Config::load_from(&path).expect("missing → defaults");
        assert_eq!(cfg.hotkey_quick, "Ctrl+C");
        assert!(Config::read_from(&path).expect("seeded").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_file_is_loaded_and_backfilled() {
        let dir = scratch_dir("valid");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"poesessid":"abc","hotkey_quick":"F9"}"#).expect("write");
        let cfg = Config::load_from(&path).expect("valid");
        assert_eq!(cfg.poesessid.as_deref(), Some("abc"));
        assert_eq!(cfg.hotkey_quick, "F9");
        let on_disk = std::fs::read_to_string(&path).expect("read back");
        assert!(on_disk.contains("trade_status"), "backfilled: {on_disk}");
        assert_eq!(backups(&dir).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn backups(dir: &Path) -> Vec<(String, String)> {
        let mut found: Vec<_> = std::fs::read_dir(dir)
            .expect("list dir")
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("config.json.bak")
            })
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read_to_string(e.path()).expect("read backup"),
                )
            })
            .collect();
        found.sort();
        found
    }

    const BROKEN: &str = r#"{"poesessid":"0123456789abcdef0123456789abcdef","hotkey_quick":"F9",}"#;

    #[test]
    fn invalid_file_is_backed_up_and_never_overwritten() {
        let dir = scratch_dir("invalid");
        let path = dir.join("config.json");
        std::fs::write(&path, BROKEN).expect("write");

        assert!(Config::read_from(&path).is_err());
        assert!(Config::load_from(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).expect("original"), BROKEN);
        let found = backups(&dir);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].0.starts_with("config.json.bak-"), "{found:?}");
        assert_eq!(found[0].1, BROKEN);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeated_broken_startups_never_clobber_a_backup() {
        let dir = scratch_dir("restarts");
        let path = dir.join("config.json");
        std::fs::write(dir.join("config.json.bak"), "legacy").expect("legacy backup");
        std::fs::write(&path, BROKEN).expect("write");
        assert!(Config::load_from(&path).is_err());
        assert!(Config::load_from(&path).is_err());
        assert_eq!(backups(&dir).len(), 2, "same bytes reuse the backup");

        let second = r#"{"hotkey_quick":"F10""#;
        std::fs::write(&path, second).expect("write");
        assert!(Config::load_from(&path).is_err());
        let found = backups(&dir);
        let contents: Vec<&str> = found.iter().map(|(_, c)| c.as_str()).collect();
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(contents.contains(&"legacy"));
        assert!(contents.contains(&BROKEN));
        assert!(contents.contains(&second));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_over_invalid_file_backs_it_up_first() {
        let dir = scratch_dir("save-invalid");
        let path = dir.join("config.json");
        std::fs::write(&path, BROKEN).expect("write");
        let bak = Config::default()
            .save_to(&path)
            .expect("save")
            .expect("backup made");
        assert_eq!(std::fs::read_to_string(bak).expect("backup"), BROKEN);
        assert!(Config::read_from(&path).expect("now valid").is_some());

        assert!(Config::default().save_to(&path).expect("save").is_none());
        assert_eq!(backups(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn implicit_save_is_blocked_while_invalid() {
        let dir = scratch_dir("implicit");
        let path = dir.join("config.json");
        let moved = Config {
            fixed_x: 777,
            ..Config::default()
        };

        let mut file = ConfigFile::new(path.clone());
        file.set_invalid(Some("startup parse error".to_string()));
        assert!(!file.save_implicit(&moved).expect("skipped"));
        assert!(!path.exists());

        let mut file = ConfigFile::new(path.clone());
        std::fs::write(&path, BROKEN).expect("write");
        assert!(!file.save_implicit(&moved).expect("skipped"));
        assert!(file.invalid().is_some(), "broken file on disk is detected");
        assert_eq!(std::fs::read_to_string(&path).expect("untouched"), BROKEN);
        assert_eq!(backups(&dir).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_save_backs_up_and_clears_invalid() {
        let dir = scratch_dir("explicit");
        let path = dir.join("config.json");
        std::fs::write(&path, BROKEN).expect("write");
        let mut file = ConfigFile::new(path.clone());
        file.set_invalid(Some("parse error".to_string()));

        let bak = file
            .save_explicit(&Config::default())
            .expect("saved")
            .expect("backup made");
        assert_eq!(std::fs::read_to_string(bak).expect("backup"), BROKEN);
        assert!(file.invalid().is_none());

        let moved = Config {
            fixed_x: 777,
            ..Config::default()
        };
        assert!(file.save_implicit(&moved).expect("saved"));
        let on_disk = Config::read_from(&path).expect("valid").expect("exists");
        assert_eq!(on_disk.fixed_x, 777);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn saved_config_and_backup_are_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch_dir("perms");
        let path = dir.join("config.json");
        std::fs::write(&path, BROKEN).expect("write");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("chmod");
        let bak = Config::default()
            .save_to(&path)
            .expect("save")
            .expect("backup made");
        let mode = |p: &Path| std::fs::metadata(p).expect("stat").permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&bak), 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn own_saves_are_recognised_by_content() {
        let dir = scratch_dir("own-write");
        let path = dir.join("config.json");
        let mut file = ConfigFile::new(path.clone());
        let before = own_write_seq(&path);
        assert!(file.save_implicit(&Config::default()).expect("saved"));
        assert!(file.wrote_since(before));
        let seq = own_write_seq(&path);
        assert!(!file.wrote_since(seq));

        let ours = std::fs::read(&path).expect("read");
        assert!(is_own_write(&path, &ours));
        let external = r#"{"hotkey_quick":"F9"}"#;
        std::fs::write(&path, external).expect("external edit");
        assert!(!is_own_write(&path, external.as_bytes()));
        assert!(!is_own_write(&dir.join("other.json"), &ours));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn overridden(dir: &Path) -> (PathBuf, ConfigFile, Config) {
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"league":"Disk League","league_pinned":true}"#).expect("write");
        let mut file = ConfigFile::new(path.clone()).with_overrides(EnvOverrides {
            league: Some("Env League".to_string()),
            realm: Some("sony".to_string()),
        });
        let mut config = Config::read_from(&path).expect("valid").expect("exists");
        file.apply_overrides(&mut config);
        (path, file, config)
    }

    #[test]
    fn env_overrides_are_never_persisted() {
        let dir = scratch_dir("env-overrides");
        let (path, mut file, mut config) = overridden(&dir);
        assert_eq!(config.league, "Env League");
        assert_eq!(config.realm.as_deref(), Some("sony"));

        config.fixed_x = 777;
        assert!(file.save_implicit(&config).expect("saved"));
        file.save_explicit(&config).expect("saved");
        let on_disk = Config::read_from(&path).expect("valid").expect("exists");
        assert_eq!(on_disk.fixed_x, 777);
        assert_eq!(on_disk.league, "Disk League");
        assert_eq!(on_disk.realm, None);
        assert_eq!(config.league, "Env League", "memory keeps the override");

        let mut reloaded = on_disk;
        file.apply_overrides(&mut reloaded);
        assert_eq!(reloaded.league, "Env League");
        assert_eq!(reloaded.realm.as_deref(), Some("sony"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_app_pick_replaces_the_env_override() {
        let dir = scratch_dir("env-pick");
        let (path, mut file, mut config) = overridden(&dir);
        config.league = "Picked".to_string();
        config.realm = None;
        assert!(file.save_implicit(&config).expect("saved"));
        let mut on_disk = Config::read_from(&path).expect("valid").expect("exists");
        assert_eq!(on_disk.league, "Picked");
        assert_eq!(on_disk.realm, None);
        assert!(!file.league_overridden());
        file.apply_overrides(&mut on_disk);
        assert_eq!(on_disk.league, "Picked");
        assert_eq!(on_disk.realm, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_utf8_file_is_an_error_not_defaults() {
        let dir = scratch_dir("binary");
        let path = dir.join("config.json");
        std::fs::write(&path, [0xff, 0xfe, 0x00]).expect("write");
        assert!(Config::read_from(&path).is_err());
        assert!(Config::load_from(&path).is_err());
        assert_eq!(std::fs::read(&path).expect("original"), [0xff, 0xfe, 0x00]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn parsed(json: &str) -> Config {
        Config::parse(Path::new("config.json"), json.as_bytes()).expect("valid config")
    }

    fn round_trip(config: &Config) -> Config {
        parsed(&serde_json::to_string(config).expect("serialize"))
    }

    fn gold(hex: &str) -> ThemeConfig {
        ThemeConfig {
            accent_gold: hex.to_string(),
            ..ThemeConfig::default()
        }
    }

    #[test]
    fn a_config_from_before_looks_opens_in_the_default_with_its_colours() {
        let cfg = parsed(r##"{"hotkey_quick":"F9","theme":{"accent_gold":"#112233"}}"##);
        assert_eq!(cfg.look, Look::Market);
        assert_eq!(cfg.theme_look, "market");
        assert_eq!(cfg.theme, gold("#112233"));
        assert_eq!(cfg.hotkey_quick, "F9");
        assert!(cfg.look_themes.is_empty());
    }

    #[test]
    fn an_unknown_look_falls_back_to_the_default() {
        for json in [
            r#"{"look":"hologram"}"#,
            r#"{"look":7}"#,
            r#"{"look":null}"#,
        ] {
            assert_eq!(parsed(json).look, Look::Market, "{json}");
        }
    }

    #[test]
    fn every_look_survives_saving_and_loading() {
        for look in Look::ALL {
            let mut cfg = Config::default();
            cfg.set_look(look);
            assert_eq!(round_trip(&cfg).look, look);
        }
    }

    #[test]
    fn each_look_keeps_its_own_colours() {
        let mut cfg = parsed(r##"{"theme":{"accent_gold":"#112233"}}"##);
        cfg.set_look(Look::Strip);
        assert_eq!(cfg.theme, ThemeConfig::default());
        cfg.theme = gold("#445566");
        let mut cfg = round_trip(&cfg);
        for look in Look::ALL {
            cfg.set_look(look);
        }
        cfg.set_look(Look::Market);
        assert_eq!(cfg.theme, gold("#112233"));
        cfg.set_look(Look::Strip);
        assert_eq!(cfg.theme, gold("#445566"));
        assert_eq!(cfg.look_themes.len(), 1, "untouched looks store nothing");
    }

    #[test]
    fn a_hand_edited_look_brings_its_own_colours() {
        let cfg = parsed(
            r##"{"look":"dial","theme_look":"market","theme":{"accent_gold":"#112233"},
                "look_themes":{"dial":{"accent_gold":"#445566"}}}"##,
        );
        assert_eq!(cfg.theme, gold("#445566"));
        assert_eq!(cfg.theme_look, "dial");
        assert_eq!(cfg.look_themes.get("market"), Some(&gold("#112233")));
    }

    #[test]
    fn the_retired_tooltip_look_becomes_trade_site_without_its_colours() {
        for json in [
            r##"{"look":"tooltip","theme_look":"tooltip","theme":{"accent_gold":"#112233"}}"##,
            r##"{"look":"tooltip","theme":{"accent_gold":"#112233"}}"##,
            r##"{"look":" Tooltip ","theme_look":"Tooltip","theme":{"accent_gold":"#112233"}}"##,
            r##"{"look":"trade-site","theme_look":"tooltip","theme":{"accent_gold":"#112233"}}"##,
            r##"{"look":"tooltip","look_themes":{"tooltip":{"accent_gold":"#112233"}}}"##,
        ] {
            let cfg = parsed(json);
            assert_eq!(cfg.look, Look::TradeSite, "{json}");
            assert_eq!(cfg.theme_look, "trade-site", "{json}");
            assert_eq!(cfg.theme, ThemeConfig::default(), "{json}");
            assert!(cfg.look_themes.is_empty(), "{json}");
            let saved = serde_json::to_string(&cfg).expect("serialize");
            assert!(!saved.contains("tooltip"), "{saved}");
        }
    }

    #[test]
    fn retired_colours_never_reach_another_look() {
        let mut cfg = parsed(
            r##"{"look":"market","theme_look":"market","theme":{"accent_gold":"#112233"},
                "look_themes":{"tooltip":{"accent_gold":"#445566"},"dial":{"accent_gold":"#778899"}}}"##,
        );
        for (look, colours) in [
            (Look::TradeSite, ThemeConfig::default()),
            (Look::Dial, gold("#778899")),
            (Look::Market, gold("#112233")),
        ] {
            cfg.set_look(look);
            assert_eq!(cfg.theme, colours, "{look:?}");
        }

        let cfg = parsed(
            r##"{"look":"dial","theme_look":"tooltip","theme":{"accent_gold":"#445566"},
                "look_themes":{"dial":{"accent_gold":"#778899"}}}"##,
        );
        assert_eq!(cfg.theme, gold("#778899"));
        assert!(cfg.look_themes.is_empty());
    }

    #[test]
    fn a_look_changed_by_hand_to_the_retired_one_keeps_the_old_looks_colours() {
        let mut cfg = parsed(
            r##"{"look":"tooltip","theme_look":"market","theme":{"accent_gold":"#112233"},
                "look_themes":{"tooltip":{"accent_gold":"#445566"}}}"##,
        );
        assert_eq!(cfg.look, Look::TradeSite);
        assert_eq!(cfg.theme, ThemeConfig::default());
        cfg.set_look(Look::Market);
        assert_eq!(cfg.theme, gold("#112233"));

        let cfg = parsed(
            r##"{"look":"tooltip","theme_look":"trade-site","theme":{"accent_gold":"#112233"}}"##,
        );
        assert_eq!(cfg.theme, gold("#112233"), "these are Trade Site's own");
    }

    fn broken_with(synced: &Config, on_disk: bool) -> ConfigFile {
        let mut file = ConfigFile::new(PathBuf::from("/nonexistent/config.json"));
        if !on_disk {
            file.set_invalid(Some("broken at startup".to_string()));
        }
        file.mark_synced(synced);
        file.set_invalid(Some("broken".to_string()));
        file
    }

    #[test]
    fn a_fixed_file_keeps_its_values_and_takes_the_blocked_changes() {
        let mut ours = Config::default();
        let mut file = broken_with(&ours, false);
        ours.league = "Picked".to_string();
        ours.league_pinned = true;
        let mut new = parsed(
            r#"{"league":"Old","league_pinned":true,"hotkey_quick":"F9","poesessid":"abc"}"#,
        );
        assert!(file.reloaded(&ours, &mut new));
        assert_eq!(new.league, "Picked");
        assert_eq!(new.hotkey_quick, "F9");
        assert_eq!(new.poesessid.as_deref(), Some("abc"));
        assert!(file.invalid().is_none());
    }

    #[test]
    fn a_hand_edit_beats_a_blocked_change_to_the_same_setting() {
        let mut ours = Config::default();
        let mut file = broken_with(&ours, true);
        ours.hotkey_quick = "F8".to_string();
        ours.fixed_x = 777;
        let mut new = parsed(r#"{"hotkey_quick":"F9"}"#);
        assert!(file.reloaded(&ours, &mut new));
        assert_eq!(new.hotkey_quick, "F9");
        assert_eq!(new.fixed_x, 777);
    }

    #[test]
    fn a_blocked_league_pick_beats_the_env_override() {
        let mut file = ConfigFile::new(PathBuf::from("/nonexistent/config.json")).with_overrides(
            EnvOverrides {
                league: Some("Env".to_string()),
                realm: None,
            },
        );
        let mut ours = parsed(r#"{"league":"Old"}"#);
        file.apply_overrides(&mut ours);
        file.mark_synced(&ours);
        file.set_invalid(Some("broken".to_string()));

        let mut untouched = parsed(r#"{"league":"Old"}"#);
        ours.league = "Picked".to_string();
        assert!(!file.save_implicit(&ours).unwrap());
        assert!(file.reloaded(&ours, &mut untouched));
        assert_eq!(untouched.league, "Picked");
    }

    #[test]
    fn a_reload_with_nothing_blocked_is_taken_as_it_is() {
        let mut ours = Config::default();
        let mut file = broken_with(&ours, true);
        let mut new = parsed(r#"{"hotkey_quick":"F9"}"#);
        assert!(!file.reloaded(&ours, &mut new));
        assert_eq!(new.hotkey_quick, "F9");

        ours.fixed_x = 777;
        assert!(!file.reloaded(&ours, &mut new), "the file was not broken");
        assert_eq!(new.fixed_x, Config::default().fixed_x);
    }

    #[test]
    fn a_blocked_look_change_leaves_every_look_its_own_colours() {
        let mut ours = Config::default();
        let mut file = broken_with(&ours, false);
        ours.set_look(Look::Strip);
        ours.theme = gold("#445566");
        let mut new = parsed(
            r##"{"theme":{"accent_gold":"#112233"},
                "look_themes":{"dial":{"accent_gold":"#778899"}}}"##,
        );
        assert!(file.reloaded(&ours, &mut new));
        assert_eq!(new.look, Look::Strip);
        assert_eq!(new.theme, gold("#445566"));
        new.set_look(Look::Market);
        assert_eq!(new.theme, gold("#112233"));
        new.set_look(Look::Dial);
        assert_eq!(new.theme, gold("#778899"));
    }
}
