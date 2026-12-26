use crate::model::{Item, Rarity};

const NORMAL_MAX_QUALITY: i32 = 20;

/// What a weapon or armour piece reaches once its quality is raised to the maximum.
#[derive(Debug, Clone, PartialEq)]
pub struct Potential {
    /// The quality the values assume, or `None` when they are what the item already has.
    pub at_quality: Option<i32>,
    pub values: Vec<(&'static str, f64)>,
}

impl Item {
    pub fn potential(&self) -> Option<Potential> {
        if !matches!(
            self.rarity,
            Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique
        ) {
            return None;
        }
        let quality = self.quality.unwrap_or(0).max(0);
        let locked = self.corrupted || self.mirrored;
        let reach = if locked {
            quality
        } else {
            quality.max(self.max_quality())
        };
        let raised = |v: f64| {
            if reach == quality {
                v
            } else {
                (v * f64::from(100 + reach) / f64::from(100 + quality)).round()
            }
        };

        let mut scales = false;
        let mut values = Vec::new();
        if let Some(speed) = self.property("Attacks per Second").and_then(number) {
            let per_second = |hits: &[(f64, f64)]| {
                hits.iter().fold(0.0, |sum, (low, high)| sum + low + high) / 2.0 * speed
            };
            let of = |names: &[&str]| -> Vec<(f64, f64)> {
                let found = names.iter().filter_map(|n| self.property(n));
                found.flat_map(ranges).collect()
            };
            let physical: Vec<_> = of(&["Physical Damage"])
                .into_iter()
                .map(|(low, high)| (raised(low), raised(high)))
                .collect();
            scales = !physical.is_empty();
            let physical = per_second(&physical);
            let elemental = per_second(&of(&[
                "Elemental Damage",
                "Fire Damage",
                "Cold Damage",
                "Lightning Damage",
            ]));
            let chaos = per_second(&of(&["Chaos Damage"]));
            values.push(("DPS", physical + elemental + chaos));
            values.push(("Physical DPS", physical));
            values.push(("Elemental DPS", elemental));
            if chaos > 0.0 {
                values.push(("Chaos DPS", chaos));
            }
        }
        for (property, label) in [
            ("Armour", "Armour"),
            ("Evasion Rating", "Evasion"),
            ("Energy Shield", "Energy Shield"),
        ] {
            if let Some(value) = self.property(property).and_then(number) {
                scales = true;
                values.push((label, raised(value)));
            }
        }
        (!values.is_empty()).then_some(Potential {
            at_quality: (scales && reach > quality).then_some(reach),
            values,
        })
    }

    fn property(&self, name: &str) -> Option<&str> {
        let found = self.properties.iter().find(|p| p.name == name)?;
        Some(&found.value)
    }

    fn max_quality(&self) -> i32 {
        let bonus = self
            .modifiers
            .iter()
            .flat_map(|m| &m.stats)
            .filter_map(|s| {
                let bonus = s.strip_suffix("% to Maximum Quality")?;
                bonus
                    .split('(')
                    .next()?
                    .trim_start_matches('+')
                    .parse::<i32>()
                    .ok()
            });
        NORMAL_MAX_QUALITY + bonus.sum::<i32>()
    }
}

fn number(value: &str) -> Option<f64> {
    value
        .split_whitespace()
        .next()?
        .replace(',', "")
        .parse()
        .ok()
}

// `53-82 (fire), 2-74 (lightning)`
fn ranges(value: &str) -> impl Iterator<Item = (f64, f64)> + '_ {
    value.split(", ").filter_map(|part| {
        let (low, high) = part.split_whitespace().next()?.split_once('-')?;
        Some((number(low)?, number(high)?))
    })
}

#[cfg(test)]
mod tests {
    use crate::parse_item;

    fn potential(
        class: &str,
        properties: &str,
        rest: &str,
    ) -> (Option<i32>, Vec<(&'static str, f64)>) {
        let text = format!(
            "Item Class: {class}\nRarity: Rare\nGale Bite\nSome Base\n--------\n{properties}\n\
             --------\nItem Level: 80\n--------\n{rest}"
        );
        let p = parse_item(&text).unwrap().potential().unwrap();
        let cents = |v: f64| (v * 100.0).round() / 100.0;
        (
            p.at_quality,
            p.values.into_iter().map(|(n, v)| (n, cents(v))).collect(),
        )
    }

    // The site knows the unrounded numbers, so it can differ by a point.
    fn assert_near(ours: &[(&str, f64)], site: &[(&str, f64)]) {
        assert_eq!(ours.len(), site.len(), "{ours:?}");
        for (a, b) in ours.iter().zip(site) {
            assert!(a.0 == b.0 && (a.1 - b.1).abs() <= 1.0, "{a:?} {b:?}");
        }
    }

    #[test]
    fn weapons_match_the_trade_site() {
        let (at, dps) = potential(
            "Quarterstaves",
            "Physical Damage: 129-214 (augmented)\nLightning Damage: 1-110 (lightning)\n\
             Attacks per Second: 1.30",
            "",
        );
        assert_eq!(at, Some(20));
        let site = [
            ("DPS", 339.3),
            ("Physical DPS", 267.15),
            ("Elemental DPS", 72.15),
        ];
        assert_near(&dps, &site);

        let (_, dps) = potential(
            "One Hand Swords",
            "Physical Damage: 56-118\nElemental Damage: 37-56 (fire), 4-172 (lightning)\n\
             Attacks per Second: 1.50",
            "",
        );
        let site = [
            ("DPS", 357.75),
            ("Physical DPS", 156.0),
            ("Elemental DPS", 201.75),
        ];
        assert_near(&dps, &site);
    }

    #[test]
    fn armour_matches_the_trade_site() {
        let (at, values) = potential("Helmets", "Armour: 297\nEvasion Rating: 271", "");
        assert_eq!(at, Some(20));
        assert_near(&values, &[("Armour", 357.0), ("Evasion", 325.0)]);
        let (_, values) = potential("Body Armours", "Armour: 525\nEnergy Shield: 151", "");
        assert_near(&values, &[("Armour", 630.0), ("Energy Shield", 181.0)]);
    }

    #[test]
    fn quality_only_rises_when_it_can() {
        let armour = |quality: i32, rest| {
            potential(
                "Boots",
                &format!("Quality: +{quality}% (augmented)\nArmour: 1100"),
                rest,
            )
        };
        assert_eq!(armour(10, ""), (Some(20), vec![("Armour", 1200.0)]));
        assert_eq!(armour(20, ""), (None, vec![("Armour", 1100.0)]));
        assert_eq!(armour(30, ""), (None, vec![("Armour", 1100.0)]));
        assert_eq!(armour(10, "Corrupted"), (None, vec![("Armour", 1100.0)]));
        assert_eq!(armour(10, "Mirrored"), (None, vec![("Armour", 1100.0)]));
        let bonus = "{ Implicit Modifier }\n+20% to Maximum Quality";
        assert_eq!(armour(10, bonus), (Some(40), vec![("Armour", 1400.0)]));
    }

    #[test]
    fn no_elemental_damage_is_plain_zero() {
        let (_, dps) = potential(
            "Bows",
            "Physical Damage: 10-20\nAttacks per Second: 1.00",
            "",
        );
        assert_eq!(format!("{:.0}", dps[2].1), "0");
    }

    #[test]
    fn other_items_have_none() {
        for file in [
            "augment_rune",
            "skill_gem_double_requires",
            "rare_ring",
            "magic_wand",
        ] {
            let path = format!("{}/tests/items/{file}.txt", env!("CARGO_MANIFEST_DIR"));
            let item = parse_item(&std::fs::read_to_string(path).unwrap()).unwrap();
            assert_eq!(item.potential(), None, "{file}");
        }
    }
}
