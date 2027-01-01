//! Finds the reward in text read off the screen, such as `1x Masterwork Rune`.

/// Only the first line with words counts: a later one belongs to another row.
pub(crate) fn reward_in<'a>(
    lines: &[String],
    names: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let line = lines.iter().find(|line| has_words(line))?;
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut tails = Vec::new();
    for start in 1..words.len() {
        if !is_quantity(words[start - 1]) {
            continue;
        }
        let mut tail = &words[start..];
        while let Some((last, before)) = tail.split_last() {
            tails.push(letters(&tail.concat()));
            if letters(last).len() > 2 {
                break;
            }
            tail = before;
        }
    }
    tails.retain(|tail| !tail.is_empty());
    let mut best: Option<(usize, &str)> = None;
    let mut tied = false;
    for name in names {
        let known = letters(name);
        let Some(off) = tails.iter().map(|tail| edits(tail, &known)).min() else {
            continue;
        };
        if off > known.len() / 5 {
            continue;
        }
        match best {
            Some((least, _)) if off > least => {}
            Some((least, other)) if off == least => tied |= letters(other) != known,
            _ => {
                best = Some((off, name));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, name)| name)
}

pub(crate) fn as_item_text(name: &str) -> String {
    format!("Rarity: Currency\n{name}")
}

fn has_words(line: &str) -> bool {
    let long = |word: &&str| word.chars().filter(|c| c.is_alphabetic()).count() >= 4;
    line.split_whitespace().any(|word| long(&word))
}

// The x after the number is often misread: `1X`, `1>£`, `1)2`.
fn is_quantity(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit()) && word.chars().count() <= 5
}

fn letters(text: &str) -> Vec<char> {
    let kept = text.chars().filter(|c| c.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}

fn edits(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let swap = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = swap.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 12] = [
        "Masterwork Rune",
        "Orb of Augmentation",
        "Perfect Orb of Augmentation",
        "Perfect Orb of Transmutation",
        "Serle's Triumph",
        "Vaal Orb",
        "Waystone (Tier 11)",
        "Waystone (Tier 12)",
        "???",
        "Simulacrum",
        "Simulacrum Splinter",
        "vaal orb",
    ];

    fn read(lines: &[&str]) -> Option<&'static str> {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        reward_in(&lines, NAMES.into_iter())
    }

    #[test]
    fn finds_the_reward_past_symbols_and_misreadings() {
        for line in [
            "1x Masterwork Rune",
            "'l 1>£ Masterwork Rune",
            "E!' EE 1X Masterwczrk Rune",
            ":[SEH‘ [‘_g] @ 1x Masterwork Rune ‘",
        ] {
            assert_eq!(read(&[line]), Some("Masterwork Rune"), "{line}");
        }
        let book = ["@M@A@%@@L@ AEE -, i", "Vo ¢ Al 1x Serle’s Triumph"];
        assert_eq!(read(&book), Some("Serle's Triumph"));
    }

    #[test]
    fn a_misread_prefix_is_never_the_lesser_orb() {
        let line = "1x Perfect Orb of Augmentation";
        assert_eq!(read(&[line]), Some("Perfect Orb of Augmentation"));
        assert_eq!(read(&["1x Pxxxxxxt Orb of Augmentation"]), None);
    }

    #[test]
    fn an_unreadable_row_does_not_give_the_next_one() {
        assert_eq!(read(&["@ Mk Rurtel", "1x Vaal Orb"]), None);
        assert_eq!(read(&["@ [_] l", "1x Vaal Orb"]), Some("Vaal Orb"));
    }

    #[test]
    fn a_number_in_the_name_is_part_of_it() {
        assert_eq!(read(&["1x Waystone (Tier 11) |"]), Some(NAMES[6]));
        assert_eq!(read(&["1x Waystone (Tier 1?)"]), None);
    }

    #[test]
    fn a_shorter_name_inside_a_longer_one_is_not_it() {
        let splinter = Some("Simulacrum Splinter");
        assert_eq!(read(&["1x Simulacrum Splinter |"]), splinter);
        assert_eq!(read(&["1x Simulacrum Splintcr"]), splinter);
        assert_eq!(read(&["1x Simulacrum l"]), Some("Simulacrum"));
    }

    #[test]
    fn other_text_is_not_a_reward() {
        assert_eq!(read(&["Vaal Orb"]), None);
        assert_eq!(read(&["1x Something Else Entirely"]), None);
        assert_eq!(read(&[]), None);
    }
}
