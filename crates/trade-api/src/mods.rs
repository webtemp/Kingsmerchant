use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use parser::{ModKind, ModSource, Modifier};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::client::{get_body, write_atomic};
use crate::error::Error;
use crate::http::HttpTransport;
use crate::stat_text::strip_value_annotation;

const MAX_AGE: Duration = Duration::from_hours(7 * 24);
// Leaves one day until the next try.
const AGE_ONCE_ASKED: Duration = Duration::from_hours(6 * 24);
const FILE: &str = "mods.json";
// The item classes of each essence mod, from the game's tables as Path of Building exports them.
const ESSENCES: &str = include_str!("essences.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Affix {
    Prefix,
    Suffix,
}

impl Affix {
    pub fn of(kind: &ModKind) -> Option<Self> {
        match kind {
            ModKind::Prefix => Some(Affix::Prefix),
            ModKind::Suffix => Some(Affix::Suffix),
            _ => None,
        }
    }

    pub fn kind(self) -> ModKind {
        match self {
            Affix::Prefix => ModKind::Prefix,
            Affix::Suffix => ModKind::Suffix,
        }
    }
}

// Required in the saved file, so one from before it was kept is asked for again.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    #[default]
    Normal,
    League,
    Desecrated,
    Essence,
}

impl Origin {
    // The game calls essence mods crafted.
    pub fn source(self) -> Option<ModSource> {
        match self {
            Origin::Normal | Origin::League => None,
            Origin::Desecrated => Some(ModSource::Desecrated),
            Origin::Essence => Some(ModSource::Crafted),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Domain {
    Gear,
    Jewel,
    Flask,
}

#[derive(Debug, Serialize, Deserialize)]
struct Base {
    tags: Vec<String>,
    domain: Domain,
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    name: String,
    text: String,
    affix: Affix,
    level: u32,
    groups: Vec<String>,
    // The first tag the base has decides; empty means it never rolls.
    #[serde(default)]
    rolls: Vec<(String, bool)>,
    domain: Domain,
    origin: Origin,
    #[serde(skip)]
    shape: String,
}

impl Entry {
    fn rolls_on(&self, base: &Base) -> bool {
        let decides = self.rolls.iter().find(|(tag, _)| base.tags.contains(tag));
        self.domain == base.domain && decides.is_some_and(|(_, rolls)| *rolls)
    }

    fn normal_on(&self, base: &Base) -> bool {
        self.origin == Origin::Normal && self.rolls_on(base)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModTier {
    pub tier: u32,
    pub name: String,
    pub level: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModFamily {
    pub affix: Affix,
    pub origin: Origin,
    pub groups: Vec<String>,
    pub tiers: Vec<ModTier>,
}

impl ModFamily {
    pub fn lowest(&self, at: usize) -> Option<Modifier> {
        let tier = self.tiers.get(at)?;
        Some(Modifier {
            kind: self.affix.kind(),
            source: self.origin.source(),
            name: Some(tier.name.clone()),
            tier: Some(tier.tier),
            tags: Vec::new(),
            stats: tier.text.lines().map(low_roll).collect(),
        })
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ModDefinitions {
    bases: BTreeMap<String, Base>,
    mods: Vec<Entry>,
}

type Key<'a> = (Affix, &'a String, &'a Vec<String>, Origin);

impl ModDefinitions {
    pub fn from_json(json: &str) -> Option<Self> {
        let saved: Self = serde_json::from_str(json).ok()?;
        (!saved.is_empty()).then(|| saved.shaped())
    }

    fn shaped(mut self) -> Self {
        for entry in &mut self.mods {
            entry.shape = shape(entry.text.lines());
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.bases.is_empty() || self.mods.is_empty()
    }

    pub fn knows(&self, base: &str) -> bool {
        self.bases.contains_key(base)
    }

    pub fn rollable(&self, base: &str) -> Vec<ModFamily> {
        let Some(base) = self.bases.get(base) else {
            return Vec::new();
        };
        let mut families: BTreeMap<_, Vec<&Entry>> = BTreeMap::new();
        for entry in self.mods.iter().filter(|m| m.rolls_on(base)) {
            let key = (entry.affix, &entry.shape, &entry.groups, entry.origin);
            families.entry(key).or_default().push(entry);
        }
        let family = |((affix, _, groups, origin), mut entries): (Key, Vec<&Entry>)| {
            entries.sort_by_key(|m| Reverse(m.level));
            let tiers = (1..).zip(entries).map(|(tier, m)| ModTier {
                tier,
                name: m.name.clone(),
                level: m.level,
                text: m.text.clone(),
            });
            ModFamily {
                affix,
                origin,
                groups: groups.clone(),
                tiers: tiers.collect(),
            }
        };
        families.into_iter().map(family).collect()
    }

    pub(crate) fn rolling_on(&self, base: &str) -> impl Iterator<Item = (u32, &str)> {
        let base = self.bases.get(base);
        let here = move |m: &&Entry| base.is_some_and(|b| m.normal_on(b));
        let rolls = self.mods.iter().filter(here);
        rolls.map(|m| (m.level, m.text.as_str()))
    }

    pub fn groups_of(&self, base: &str, modifier: &Modifier) -> Vec<String> {
        let Some(affix) = Affix::of(&modifier.kind) else {
            return Vec::new();
        };
        let base = self.bases.get(base);
        let worded = shape(modifier.stats.iter().map(String::as_str));
        let named = |m: &Entry| modifier.name.as_deref() == Some(&m.name);
        let shaped = |m: &Entry| m.shape == worded;
        let here = |m: &Entry| base.is_some_and(|b| m.normal_on(b));
        let known: Vec<&Entry> = self.mods.iter().filter(|m| m.affix == affix).collect();
        let pick = |fits: &dyn Fn(&Entry) -> bool| {
            let mut groups: Vec<String> = Vec::new();
            for group in known.iter().filter(|m| fits(m)).flat_map(|m| &m.groups) {
                if !groups.contains(group) {
                    groups.push(group.clone());
                }
            }
            (!groups.is_empty()).then_some(groups)
        };
        pick(&|m| named(m) && here(m) && shaped(m))
            .or_else(|| pick(&|m| named(m) && shaped(m)))
            .or_else(|| pick(&|m| here(m) && shaped(m)))
            .or_else(|| pick(&|m| named(m) && here(m)))
            .unwrap_or_default()
    }
}

fn range_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\((\d+(?:\.\d+)?)-(\d+(?:\.\d+)?)\)").expect("range regex"))
}

fn amount_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[+-]?(?:\d+(?:\.\d+)?(?:\([^)]*\))?|\(\d[\d.]*-[\d.]+\))")
            .expect("amount regex")
    })
}

fn markup_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[(?:[^\]|]*\|)?([^\]]*)\]").expect("markup regex"))
}

// `(10-8)% reduced` is written from its worst roll in the game's data.
fn low_roll(line: &str) -> String {
    let number = |s: &str| s.parse::<f64>().unwrap_or_default();
    let rolled = range_re().replace_all(line, |c: &regex::Captures| {
        let (a, b) = (&c[1], &c[2]);
        let (low, high) = if number(b) < number(a) {
            (b, a)
        } else {
            (a, b)
        };
        format!("{low}({low}-{high})")
    });
    rolled.into_owned()
}

fn shape<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut lines: Vec<String> = lines
        .map(|line| {
            let line = strip_value_annotation(line).to_lowercase();
            let line = line.replace(" an additional ", " 1 additional ");
            let line = amount_re().replace_all(&line, "#");
            let words = line.split_whitespace().map(|w| w.trim_end_matches('s'));
            words.collect::<Vec<_>>().join(" ")
        })
        .collect();
    lines.sort();
    lines.join("\n")
}

#[derive(Deserialize)]
struct RawBase {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    item_class: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct RawMod {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    generation_type: String,
    #[serde(default)]
    required_level: u32,
    #[serde(default)]
    groups: Vec<String>,
    #[serde(default)]
    spawn_weights: Vec<RawWeight>,
}

#[derive(Deserialize)]
struct RawWeight {
    tag: String,
    weight: u32,
}

fn read<T: for<'a> Deserialize<'a>>(
    what: &'static str,
    json: &str,
) -> Result<Vec<(String, T)>, Error> {
    let entries: HashMap<String, T> =
        serde_json::from_str(json).map_err(|e| Error::decode(what, e))?;
    let mut entries: Vec<_> = entries.into_iter().collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

fn read_bases(json: &str) -> Result<BTreeMap<String, Base>, Error> {
    let mut bases = BTreeMap::new();
    for (_, raw) in read::<RawBase>("base_items", json)? {
        let domain = match (raw.domain.as_str(), raw.item_class.as_str()) {
            ("item", "HiddenItem" | "FishingRod") => continue,
            ("item", _) => Domain::Gear,
            ("misc", "Jewel") => Domain::Jewel,
            ("flask", _) => Domain::Flask,
            _ => continue,
        };
        // Time-Lost jewels word their modifiers differently from this data.
        let radius = raw.tags.iter().any(|t| t == "radius_jewel");
        let Some(name) = raw.name.filter(|n| !n.is_empty()) else {
            continue;
        };
        if !radius {
            let mut tags = raw.tags;
            tags.push(raw.item_class);
            bases.entry(name).or_insert(Base { tags, domain });
        }
    }
    Ok(bases)
}

fn read_mods(json: &str) -> Result<Vec<Entry>, Error> {
    let mut essences: HashMap<String, Vec<String>> =
        serde_json::from_str(ESSENCES).map_err(|e| Error::decode("essences", e))?;
    let mut mods = Vec::new();
    for (id, raw) in read::<RawMod>("mods", json)? {
        let affix = match raw.generation_type.as_str() {
            "prefix" => Affix::Prefix,
            "suffix" => Affix::Suffix,
            _ => continue,
        };
        let (Some(name), Some(text)) = (raw.name, raw.text) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let weights = raw.spawn_weights.into_iter();
        let mut rolls: Vec<(String, bool)> = weights.map(|w| (w.tag, w.weight > 0)).collect();
        let classes = essences.remove(&id);
        let on_jewels = rolls
            .iter()
            .any(|(tag, rolls)| *rolls && tag.ends_with("jewel"));
        let (domain, origin) = match raw.domain.as_str() {
            "item" if classes.is_some() => (Domain::Gear, Origin::Essence),
            "item" => (Domain::Gear, Origin::Normal),
            "misc" => (Domain::Jewel, Origin::Normal),
            "flask" => (Domain::Flask, Origin::Normal),
            "conquerors" => (Domain::Gear, Origin::League),
            "desecrated" if on_jewels => (Domain::Jewel, Origin::Desecrated),
            "desecrated" => (Domain::Gear, Origin::Desecrated),
            _ => continue,
        };
        if let Some(classes) = classes {
            rolls = classes.into_iter().map(|class| (class, true)).collect();
        }
        mods.push(Entry {
            name,
            text: markup_re().replace_all(&text, "$1").into_owned(),
            affix,
            level: raw.required_level,
            groups: raw.groups,
            rolls,
            origin,
            domain,
            shape: String::new(),
        });
    }
    Ok(mods)
}

impl ModDefinitions {
    fn shrunk(mut bases: BTreeMap<String, Base>, mut mods: Vec<Entry>) -> Self {
        let on_bases: HashSet<String> = bases.values().flat_map(|b| b.tags.clone()).collect();
        for entry in &mut mods {
            entry.rolls.retain(|(tag, _)| on_bases.contains(tag));
            if entry.rolls.iter().all(|(_, rolls)| !rolls) {
                entry.rolls.clear();
            }
        }
        let decide: HashSet<&String> = mods
            .iter()
            .flat_map(|m| m.rolls.iter().map(|(tag, _)| tag))
            .collect();
        for base in bases.values_mut() {
            base.tags.retain(|tag| decide.contains(tag));
        }
        ModDefinitions { bases, mods }.shaped()
    }
}

pub async fn load_mods<T: HttpTransport>(
    transport: &T,
    base_url: &str,
    cache_dir: &Path,
    mut offer: impl FnMut(ModDefinitions),
) -> Result<(), Error> {
    let file = cache_dir.join(FILE);
    let saved = std::fs::read_to_string(&file)
        .ok()
        .and_then(|json| ModDefinitions::from_json(&json));
    let age = std::fs::metadata(&file).and_then(|m| m.modified());
    let recent = age.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < MAX_AGE));
    let known = saved.is_some();
    if let Some(mods) = saved {
        offer(mods);
    }
    if known && recent {
        return Ok(());
    }
    // These files are too large to ask for on every start.
    note_asking(&file, known)
        .map_err(|e| Error::Transport(format!("the cache folder is not writable: {e}")))?;
    let mods = download(transport, base_url).await?;
    let json = serde_json::to_string(&mods).unwrap_or_default();
    if let Err(e) = write_atomic(&file, &json) {
        tracing::warn!(error = %e, "could not cache the modifiers");
    }
    offer(mods);
    Ok(())
}

fn note_asking(file: &Path, known: bool) -> std::io::Result<()> {
    if known {
        let at = SystemTime::now() - AGE_ONCE_ASKED;
        let file = std::fs::File::options().write(true).open(file)?;
        return file.set_modified(at);
    }
    let probe = file.with_extension("probe");
    write_atomic(&probe, "")?;
    std::fs::remove_file(probe)
}

async fn download<T: HttpTransport>(
    transport: &T,
    base_url: &str,
) -> Result<ModDefinitions, Error> {
    let url = |what: &str| format!("{base_url}/{what}.min.json");
    let mods = read_mods(&get_body(transport, &url("mods")).await?)?;
    let bases = read_bases(&get_body(transport, &url("base_items")).await?)?;
    let mods = ModDefinitions::shrunk(bases, mods);
    if mods.is_empty() {
        return Err(Error::Transport("the modifier data is empty".to_string()));
    }
    Ok(mods)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;
    use crate::http::{HttpRequest, HttpResponse};

    const BASES: &str = r#"{
        "a":{"name":"Iron Hat","domain":"item","item_class":"Helmet","tags":["helmet","default"]},
        "b":{"name":"Ruby","domain":"misc","item_class":"Jewel","tags":["strjewel","default"]},
        "c":{"name":"Time-Lost Ruby","domain":"misc","item_class":"Jewel",
             "tags":["radius_jewel","default"]},
        "d":{"name":"Rod","domain":"item","item_class":"FishingRod","tags":["default"]},
        "f":{"name":"Life Flask","domain":"flask","item_class":"LifeFlask",
             "tags":["life_flask","flask","default"]},
        "e":{"name":"Vaal Orb","domain":"undefined","item_class":"Currency","tags":["default"]}}"#;

    const MODS: &str = r#"{
        "Life1":{"name":"Hale","domain":"item","generation_type":"prefix","required_level":1,
            "groups":["Life"],"text":"+(10-19) to maximum [Life|Life]",
            "spawn_weights":[{"tag":"helmet","weight":1},{"tag":"default","weight":0}]},
        "Life2":{"name":"Healthy","domain":"item","generation_type":"prefix","required_level":9,
            "groups":["Life"],"text":"+(20-29) to maximum [Life|Life]",
            "spawn_weights":[{"tag":"helmet","weight":1},{"tag":"default","weight":0}]},
        "Ring":{"name":"of Rings","domain":"item","generation_type":"suffix","required_level":1,
            "groups":["Ring"],"text":"+5 to [Strength]",
            "spawn_weights":[{"tag":"helmet","weight":0},{"tag":"default","weight":1}]},
        "EssenceColdRecoupLife1":{"name":"of the Essence","domain":"item",
            "generation_type":"suffix","groups":["Essence"],"text":"+(40-50) to maximum [Life|Life]",
            "required_level":72,"spawn_weights":[{"tag":"default","weight":0}]},
        "OldEssence":{"name":"Essences","domain":"item","generation_type":"prefix",
            "groups":["OldEssence"],"text":"Odd","spawn_weights":[{"tag":"default","weight":0}]},
        "Desecrated":{"name":"Kurgal's","domain":"desecrated","generation_type":"prefix",
            "groups":["Bone"],"text":"+(30-40) to maximum [Life|Life]",
            "spawn_weights":[{"tag":"kurgal_mod","weight":1},{"tag":"helmet","weight":1},
                {"tag":"default","weight":0}]},
        "DesecratedJewel":{"name":"of Bones","domain":"desecrated","generation_type":"suffix",
            "groups":["JewelBone"],"text":"(1-2)% increased Haste",
            "spawn_weights":[{"tag":"strjewel","weight":1},{"tag":"default","weight":0}]},
        "Blood":{"name":"of Blood","domain":"conquerors","generation_type":"suffix",
            "groups":["Blood"],"text":"[Strike|Strikes] deal Splash Damage",
            "spawn_weights":[{"tag":"helmet","weight":1},{"tag":"default","weight":0}]},
        "Wordless":{"name":"of Blood","domain":"conquerors","generation_type":"suffix",
            "groups":["Blood"],"text":"","spawn_weights":[{"tag":"helmet","weight":1}]},
        "Jewel":{"name":"of Haste","domain":"misc","generation_type":"suffix","required_level":1,
            "groups":["Haste"],"text":"(10-8)% reduced Delay",
            "spawn_weights":[{"tag":"strjewel","weight":1},{"tag":"default","weight":0}]},
        "Flask":{"name":"of the Brewer","domain":"flask","generation_type":"suffix",
            "groups":["FlaskChargesUsed"],"text":"(29-27)% reduced Charges per use",
            "spawn_weights":[{"tag":"default","weight":1}]},
        "Unique":{"name":"","domain":"item","generation_type":"unique","text":"Magic"},
        "Silent":{"name":"Mute","domain":"item","generation_type":"prefix","text":null}}"#;

    struct Site {
        mods: bool,
        bases: bool,
        asked: Mutex<Vec<&'static str>>,
    }

    impl Site {
        fn new(mods: bool, bases: bool) -> Self {
            Site {
                mods,
                bases,
                asked: Mutex::default(),
            }
        }

        fn asked(&self) -> Vec<&'static str> {
            std::mem::take(&mut self.asked.lock().unwrap())
        }
    }

    #[async_trait]
    impl HttpTransport for Site {
        async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, Error> {
            let (what, up, body) = if request.url.ends_with("/mods.min.json") {
                ("mods", self.mods, MODS)
            } else {
                ("bases", self.bases, BASES)
            };
            self.asked.lock().unwrap().push(what);
            Ok(HttpResponse {
                status: if up { 200 } else { 500 },
                headers: Vec::new(),
                body: body.to_string(),
            })
        }
    }

    fn known() -> ModDefinitions {
        ModDefinitions::shrunk(read_bases(BASES).unwrap(), read_mods(MODS).unwrap())
    }

    fn texts(base: &str) -> Vec<String> {
        let families = known().rollable(base);
        let tiers = families.iter().flat_map(|f| &f.tiers);
        tiers.map(|t| format!("{} {}", t.tier, t.text)).collect()
    }

    #[test]
    fn the_first_tag_a_base_has_decides_what_it_rolls() {
        let hat = [
            "1 +(30-40) to maximum Life",
            "1 +(20-29) to maximum Life",
            "2 +(10-19) to maximum Life",
            "1 +(40-50) to maximum Life",
            "1 Strikes deal Splash Damage",
        ];
        assert_eq!(texts("Iron Hat"), hat);
        let ruby = ["1 (1-2)% increased Haste", "1 (10-8)% reduced Delay"];
        assert_eq!(texts("Ruby"), ruby);
        assert_eq!(texts("Life Flask"), ["1 (29-27)% reduced Charges per use"]);
        for left_out in ["Time-Lost Ruby", "Rod", "Vaal Orb", "Nothing"] {
            assert!(!known().knows(left_out), "{left_out}");
        }
    }

    #[test]
    fn each_mod_says_where_it_comes_from() {
        let hat = known().rollable("Iron Hat");
        let origins: Vec<_> = hat
            .iter()
            .map(|f| (f.origin, f.groups[0].as_str()))
            .collect();
        let wanted = [
            (Origin::Desecrated, "Bone"),
            (Origin::Normal, "Life"),
            (Origin::Essence, "Essence"),
            (Origin::League, "Blood"),
        ];
        assert_eq!(origins, wanted);
        let sources: Vec<_> = hat.iter().map(|f| f.lowest(0).unwrap().source).collect();
        let (desecrated, crafted) = (ModSource::Desecrated, ModSource::Crafted);
        assert_eq!(sources, [Some(desecrated), None, Some(crafted), None]);
        let known = known();
        let normal: Vec<&str> = known.rolling_on("Iron Hat").map(|(_, text)| text).collect();
        assert_eq!(
            normal,
            ["+(10-19) to maximum Life", "+(20-29) to maximum Life"]
        );
    }

    #[test]
    fn groups_are_known_for_mods_that_cannot_roll() {
        let known = known();
        let groups = |kind, name: Option<&str>, line: &str| {
            let modifier = Modifier {
                kind,
                source: None,
                name: name.map(str::to_string),
                tier: None,
                tags: Vec::new(),
                stats: vec![line.to_string()],
            };
            known.groups_of("Iron Hat", &modifier)
        };
        let prefix = || ModKind::Prefix;
        assert_eq!(
            groups(prefix(), Some("Kurgal's"), "+34(30-40) to maximum Life"),
            ["Bone"]
        );
        assert_eq!(groups(prefix(), None, "+25 to maximum Life"), ["Life"]);
        assert_eq!(groups(prefix(), Some("Hale"), "Reworded"), ["Life"]);
        let unknown = groups(prefix(), Some("New"), "Unheard of");
        let implicit = groups(ModKind::Implicit, None, "+25 to maximum Life");
        assert_eq!((unknown.len(), implicit.len()), (0, 0));
    }

    #[test]
    fn tiers_of_one_mod_have_the_same_shape() {
        let same = |a: &str, b: &str| shape(a.lines()) == shape(b.lines());
        assert!(same("Loads an additional bolt", "Loads 2 additional bolts"));
        assert!(same(
            "+12(10-19) to Mana\n(1-2)% Speed",
            "3% Speed\n+(5-9) to mana"
        ));
        assert!(same(
            "60% Effect \u{2014} Unscalable Value",
            "(10-20)% Effect"
        ));
        assert!(!same("+(5-9) to Mana", "(5-9)% increased Mana"));
    }

    #[test]
    fn the_lowest_roll_is_the_smaller_number() {
        assert_eq!(
            low_roll("Adds (1-4) to (60-71) Damage"),
            "Adds 1(1-4) to 60(60-71) Damage"
        );
        assert_eq!(low_roll("(10-8)% reduced Delay"), "8(8-10)% reduced Delay");
        assert_eq!(
            low_roll("+(0.5-1.5)% to Chance"),
            "+0.5(0.5-1.5)% to Chance"
        );
        assert_eq!(low_roll("+2 to Level"), "+2 to Level");
    }

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("kingsmerchant-{name}-{}", std::process::id());
            let folder = Folder(std::env::temp_dir().join(name));
            let _ = std::fs::remove_dir_all(&folder.0);
            folder
        }

        fn wait(&self, time: Duration) {
            let file = std::fs::File::options().write(true).open(self.0.join(FILE));
            let file = file.unwrap();
            let saved = file.metadata().unwrap().modified().unwrap();
            file.set_modified(saved - time).unwrap();
        }

        async fn start(&self, site: &Site) -> (usize, bool) {
            let mut offered = 0;
            let loaded = load_mods(site, "http://x", &self.0, |mods| {
                assert_eq!(mods.rollable("Iron Hat"), known().rollable("Iron Hat"));
                offered += 1;
            });
            let loaded = loaded.await.is_ok();
            (offered, loaded)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const OVER_A_WEEK: Duration = Duration::from_hours(7 * 24 + 1);

    #[tokio::test]
    async fn mods_are_kept_for_a_week() {
        let (folder, up) = (Folder::new("mods-week"), Site::new(true, true));
        assert_eq!(folder.start(&up).await, (1, true));
        assert_eq!(up.asked(), ["mods", "bases"]);
        assert_eq!(folder.start(&up).await, (1, true));
        assert_eq!(up.asked().len(), 0);
        folder.wait(OVER_A_WEEK);
        assert_eq!(
            folder.start(&up).await,
            (2, true),
            "the old one, then the new"
        );
        assert_eq!(up.asked(), ["mods", "bases"]);
        assert_eq!(folder.start(&up).await, (1, true));
        assert_eq!(up.asked().len(), 0);
    }

    #[tokio::test]
    async fn a_copy_saved_before_origins_were_kept_is_replaced() {
        let (folder, up) = (Folder::new("mods-old"), Site::new(true, true));
        std::fs::create_dir_all(&folder.0).unwrap();
        let old = r#"{"bases":{"Iron Hat":{"tags":["helmet"],"domain":"gear"}},
            "mods":[{"name":"Hale","text":"+5 to maximum Life","affix":"prefix","level":1,
                "groups":["Life"],"rolls":[["helmet",true]],"domain":"gear"}]}"#;
        std::fs::write(folder.0.join(FILE), old).unwrap();
        assert_eq!(folder.start(&up).await, (1, true));
        assert_eq!(up.asked(), ["mods", "bases"]);
    }

    #[tokio::test]
    async fn a_failed_refresh_waits_a_day_and_keeps_the_old_copy() {
        let folder = Folder::new("mods-day");
        folder.start(&Site::new(true, true)).await;
        folder.wait(OVER_A_WEEK);
        let (no_mods, no_bases) = (Site::new(false, true), Site::new(true, false));
        assert_eq!(folder.start(&no_mods).await, (1, false));
        assert_eq!(no_mods.asked(), ["mods"], "not the bases as well");
        for site in [&no_mods, &no_bases] {
            assert_eq!(folder.start(site).await, (1, true));
            assert_eq!(site.asked().len(), 0, "not again today");
        }
        folder.wait(Duration::from_hours(25));
        assert_eq!(folder.start(&no_bases).await, (1, false));
        assert_eq!(no_bases.asked(), ["mods", "bases"], "but tomorrow");
    }

    #[tokio::test]
    async fn nothing_is_asked_for_that_cannot_be_kept() {
        let folder = Folder::new("mods-file");
        std::fs::write(&folder.0, "in the way").unwrap();
        let up = Site::new(true, true);
        assert_eq!(folder.start(&up).await, (0, false));
        assert_eq!(up.asked().len(), 0);
        std::fs::remove_file(&folder.0).unwrap();
    }

    #[tokio::test]
    async fn a_silent_site_does_not_hold_the_saved_copy_back() {
        struct Silent;

        #[async_trait]
        impl HttpTransport for Silent {
            async fn execute(&self, _: HttpRequest) -> Result<HttpResponse, Error> {
                std::future::pending().await
            }
        }

        let folder = Folder::new("mods-silent");
        folder.start(&Site::new(true, true)).await;
        folder.wait(OVER_A_WEEK);
        let mut offered = 0;
        let loading = load_mods(&Silent, "http://x", &folder.0, |_| offered += 1);
        let waited = tokio::time::timeout(Duration::from_millis(50), loading).await;
        assert!(waited.is_err(), "still waiting for the site");
        assert_eq!(offered, 1);
    }
}
