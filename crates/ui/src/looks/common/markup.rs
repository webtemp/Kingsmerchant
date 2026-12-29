use parser::{ModKind, Modifier};

/// Where a previewed mod line came from — drives its pill and text colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ModCat {
    Implicit,
    Enchant,
    Rune,
    Fractured,
    Explicit,
    Crafted,
    Desecrated,
}

/// Strip POE2 fetch-text markup: `[link|display]` → `display`, `[text]` → `text`.
pub(crate) fn clean_mod_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find(']') {
            let inner = &after[..close];
            out.push_str(inner.rsplit('|').next().unwrap_or(inner));
            rest = &after[close + 1..];
        } else {
            out.push_str(&rest[open..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

// trade2 keeps fractured/crafted/desecrated mods in `explicitMods`, marked only by `flags`.
pub(crate) fn flagged_cat(entry: &serde_json::Value) -> Option<ModCat> {
    let flags = entry.get("flags")?;
    [
        ("fractured", ModCat::Fractured),
        ("desecrated", ModCat::Desecrated),
        ("crafted", ModCat::Crafted),
    ]
    .into_iter()
    .find(|(key, _)| flags.get(key).and_then(serde_json::Value::as_bool) == Some(true))
    .map(|(_, cat)| cat)
}

/// Flatten a trade `properties`/`requirements` array into cleaned `(name, value)`
/// pairs, dropping entries with no value.
pub(crate) fn json_pairs(item: &serde_json::Value, key: &str) -> Vec<(String, String)> {
    let Some(arr) = item.get(key).and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|p| {
            let name = clean_mod_markup(p.get("name")?.as_str()?);
            let value = p
                .get("values")?
                .as_array()?
                .first()?
                .as_array()?
                .first()?
                .as_str()?;
            (!value.is_empty()).then(|| (name, clean_mod_markup(value)))
        })
        .collect()
}

/// Extract one mod line from a `*Mods` entry, accepting both object and string forms.
pub(crate) fn mod_line_text(v: &serde_json::Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    v.get("description")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

pub(crate) fn mod_tier(entry: &serde_json::Value) -> Option<String> {
    let mods = entry.get("mods")?.as_array()?;
    let [only] = &mods[..] else {
        return None;
    };
    let tier = only.get("tier")?.as_str()?;
    tier.starts_with(['P', 'S']).then(|| tier.to_string())
}

pub(crate) fn mod_rank(m: &Modifier) -> Option<String> {
    let slot = match m.kind {
        ModKind::Prefix => 'P',
        ModKind::Suffix => 'S',
        _ => return None,
    };
    Some(
        m.tier
            .map_or_else(|| slot.to_string(), |t| format!("{slot}{t}")),
    )
}

#[cfg(test)]
mod tests {
    use super::clean_mod_markup;

    #[test]
    fn strips_fetch_text_markup() {
        assert_eq!(
            clean_mod_markup("+162 to [Evasion] Rating"),
            "+162 to Evasion Rating"
        );
        assert_eq!(
            clean_mod_markup("36% increased [Evasion|Evasion] Rating"),
            "36% increased Evasion Rating"
        );
        assert_eq!(
            clean_mod_markup("+33% to [Resistances|Fire Resistance]"),
            "+33% to Fire Resistance"
        );
        assert_eq!(clean_mod_markup("no markup here"), "no markup here");
        assert_eq!(clean_mod_markup("oops [unclosed"), "oops [unclosed");
    }
}
