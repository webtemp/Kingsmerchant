use crate::model::fmt_amount;

pub(super) fn epoch_secs(timestamp: &str) -> Option<i64> {
    let (date, time) = timestamp.split_once('T')?;
    let numbers = |s: &str, sep: char| -> Option<[i64; 3]> {
        let parts: Result<Vec<i64>, _> = s.splitn(3, sep).map(str::parse).collect();
        parts.ok()?.try_into().ok()
    };
    let [y, m, d] = numbers(date, '-')?;
    let [hour, minute, second] = numbers(time.get(..8)?, ':')?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let year = y - era * 400;
    let day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

pub(super) fn fmt_age(secs: i64) -> String {
    match secs {
        i64::MIN..60 => "now".to_string(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

pub(super) fn filled_template(template: &str, values: &[f64]) -> String {
    let mut values = values.iter();
    let mut out = String::with_capacity(template.len() + 8);
    for c in template.chars() {
        match c {
            '#' => match values.next() {
                Some(v) => out.push_str(&fmt_amount(*v)),
                None => out.push('#'),
            },
            _ => out.push(c),
        }
    }
    out.trim_end_matches(" (Local)").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_secs_reads_trade_timestamps() {
        assert_eq!(epoch_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch_secs("2000-02-29T12:00:01Z"), Some(951_825_601));
        assert_eq!(epoch_secs("2026-12-25T10:58:00Z"), Some(1_798_196_280));
        assert_eq!(epoch_secs("2026-13-25T10:58:00Z"), None);
        assert_eq!(epoch_secs("yesterday"), None);
        assert_eq!(epoch_secs("2026-12-25Tnow"), None);
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        let ages = [-5, 59, 60, 3599, 3600, 86_399, 200_000].map(fmt_age);
        assert_eq!(ages, ["now", "now", "1m", "59m", "1h", "23h", "2d"]);
    }

    #[test]
    fn templates_take_the_rolled_values() {
        let adds = "Adds # to # Cold damage to Attacks";
        assert_eq!(
            filled_template(adds, &[22.0, 36.0]),
            "Adds 22 to 36 Cold damage to Attacks"
        );
        assert_eq!(
            filled_template("# to Evasion Rating (Local)", &[]),
            "# to Evasion Rating"
        );
    }
}
