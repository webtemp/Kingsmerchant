use parser::{Item, Potential};

pub(crate) fn potential_pairs(item: &Item) -> Vec<(String, String)> {
    let Some(potential) = item.potential() else {
        return Vec::new();
    };
    let at = at_quality(&potential).map_or(String::new(), |at| format!(" {at}"));
    let values = potential.values.iter();
    values
        .map(|(name, value)| ((*name).to_string(), format!("{value:.0}{at}")))
        .collect()
}

pub(crate) fn potential_text(item: &Item) -> Option<String> {
    let potential = item.potential()?;
    let values: Vec<String> = potential
        .values
        .iter()
        .map(|(name, value)| format!("{name} {value:.0}"))
        .collect();
    let at = at_quality(&potential).map_or(String::new(), |at| format!(" {at}"));
    Some(values.join(", ") + &at)
}

pub(crate) fn at_quality(potential: &Potential) -> Option<String> {
    potential.at_quality.map(|q| format!("at {q}% quality"))
}
