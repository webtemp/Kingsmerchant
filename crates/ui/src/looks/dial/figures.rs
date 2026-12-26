use crate::model::fmt_amount;

pub(super) fn bound_of(text: &str) -> Option<f64> {
    text.trim().parse().ok()
}

pub(super) fn fmt_count(amount: f64) -> String {
    let plain = fmt_amount(amount);
    let digits = plain.split('.').next().unwrap_or_default().len();
    if digits < 5 || amount < 0.0 {
        return plain;
    }
    let mut out = String::with_capacity(plain.len() + 3);
    for (i, c) in plain.chars().enumerate() {
        if i > 0 && i < digits && (digits - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn round_to(v: f64, places: i32) -> f64 {
    let unit = 10_f64.powi(places);
    (v * unit).round() / unit
}

pub(super) fn figure(v: f64) -> String {
    let places = if v <= 0.0 || v >= 100.0 {
        1
    } else {
        2 - (v.log10().floor() as i32).min(1)
    };
    fmt_long(v, places)
}

fn fmt_long(v: f64, places: i32) -> String {
    if places <= 3 {
        return fmt_count(round_to(v, places));
    }
    format!("{v:.*}", places as usize)
        .trim_end_matches('0')
        .to_string()
}

pub(super) fn brief(v: f64) -> String {
    match v {
        999_950.0.. => format!("{}m", fmt_amount(round_to(v / 1e6, 1))),
        1e4.. => format!("{}k", fmt_amount(round_to(v / 1e3, 1))),
        _ => figure(v),
    }
}

pub(super) fn short_age(stamp: &str) -> Option<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    Some(age_label((now - unix_seconds(stamp)?).max(0)))
}

fn age_label(secs: i64) -> String {
    match secs {
        ..60 => "now".to_string(),
        60..3600 => format!("{}m", secs / 60),
        3600..86_400 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

fn unix_seconds(stamp: &str) -> Option<i64> {
    let num = |from: usize, to: usize| stamp.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 719_469;
    let time = num(11, 13)
        .zip(num(14, 16))
        .zip(num(17, 19))
        .map_or(0, |((h, m), s)| h * 3600 + m * 60 + s);
    Some(days * 86_400 + time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_become_seconds_and_short_ages() {
        assert_eq!(unix_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_seconds("2026-12-25T10:58:00Z"), Some(1_798_196_280));
        assert_eq!(unix_seconds("2024-02-29"), Some(1_709_164_800));
        assert_eq!(unix_seconds("yesterday"), None);
        assert_eq!(unix_seconds("2026-13-01"), None);
        let ages = [5, 90, 7200, 200_000].map(age_label);
        assert_eq!(ages, ["now", "1m", "2h", "2d"]);
    }

    #[test]
    fn figures_keep_enough_digits_to_mean_something() {
        for (v, want) in [
            (2.4, "2.4"),
            (0.007_339, "0.00734"),
            (0.254_1, "0.254"),
            (136.25, "136.3"),
            (12.345, "12.3"),
        ] {
            assert_eq!(figure(v), want);
        }
    }

    #[test]
    fn brief_figures_fit_a_column() {
        for (v, want) in [
            (20.0, "20"),
            (9999.0, "9999"),
            (13_250.55, "13.3k"),
            (12_500.0, "12.5k"),
            (999_999.0, "1m"),
            (2_000_000.0, "2m"),
        ] {
            assert_eq!(brief(v), want);
        }
    }

    #[test]
    fn long_figures_get_thousands_separators() {
        for (n, want) in [
            (1250.0, "1250"),
            (12_500.0, "12,500"),
            (1_234_567.5, "1,234,567.5"),
        ] {
            assert_eq!(fmt_count(n), want);
        }
    }
}
