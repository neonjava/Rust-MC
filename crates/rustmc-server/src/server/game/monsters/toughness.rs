//! How little a blow moves a monster.
//!
//! Why: on the official server no two zombies fly equally far from the same blow.
//! Done: the resistance that zombies and their relatives get when they are new, in the form
//! the world's files have.
//! TODO: the other random parts of a new monster: how far it sees, and how likely a zombie
//! calls others.
//!
//! Sources: the attributes of monsters on the official Java 26.3 server
//! (docs/provenance/mob-behaviour.md).

use std::collections::BTreeMap;

use super::kinds::{Family, MonsterKind};
use crate::server::game::attributes::{number, text};
use crate::storage::nbt::{Tag, compound};
use crate::vanilla::random::RandomSource;

/// The list of attributes in a file, and the one that counts here.
const ATTRIBUTES: &str = "attributes";
const RESISTANCE: &str = "minecraft:knockback_resistance";
/// What a new one gets at most, and the name of that part.
const MOST: f64 = 0.05;
const BONUS: &str = "minecraft:random_spawn_bonus";
const ADDS: &str = "add_value";

/// The tag a new monster of `kind` gets, if its kind resists.
pub(super) fn new_toughness(kind: MonsterKind, random: &mut RandomSource) -> Option<(String, Tag)> {
    let name = |name: &str| Tag::String(name.to_owned());
    (kind.family() == Family::Zombie).then(|| {
        let bonus = compound(&[
            ("id", name(BONUS)),
            ("amount", Tag::Double(random.next_double() * MOST)),
            ("operation", name(ADDS)),
        ]);
        let resistance = compound(&[
            ("id", name(RESISTANCE)),
            ("base", Tag::Double(0.0)),
            ("modifiers", Tag::List(vec![bonus])),
        ]);
        (ATTRIBUTES.to_owned(), Tag::List(vec![resistance]))
    })
}

/// The share of a push that one with these tags does not feel, from 0 to 1.
pub(super) fn toughness(tags: &BTreeMap<String, Tag>) -> f64 {
    let part = |tag: &Tag, name| number(tag, name).unwrap_or(0.0);
    let is = |tag: &Tag, name, value| text(tag, name) == Some(value);
    let all = tags.get(ATTRIBUTES).and_then(Tag::as_list);
    let one = all.and_then(|all| all.iter().find(|tag| is(tag, "id", RESISTANCE)));
    let share = one.map_or(0.0, |one| {
        let modifiers = one.get("modifiers").and_then(Tag::as_list);
        let added = modifiers.into_iter().flatten();
        let added = added.filter(|tag| is(tag, "operation", ADDS));
        part(one, "base") + added.map(|tag| part(tag, "amount")).sum::<f64>()
    });
    if share.is_finite() {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_zombies_and_their_relatives_resist_a_little() {
        let mut random = RandomSource::from_world_seed(5);
        assert_eq!(new_toughness(MonsterKind::Skeleton, &mut random), None);
        for kind in [MonsterKind::Zombie, MonsterKind::Drowned, MonsterKind::Husk] {
            let mut all: Vec<_> = (0..200)
                .filter_map(|_| new_toughness(kind, &mut random))
                .map(|tag| toughness(&BTreeMap::from([tag])))
                .collect();
            all.sort_unstable_by(f64::total_cmp);
            assert!(all.len() == 200 && all[0] < 0.005 && all[199] > 0.045);
            assert!(all[199] <= MOST && (0.02..0.03).contains(&all[100]));
        }
    }

    #[test]
    fn strange_files_make_nobody_immovable_or_worse() {
        let tagged = |base| {
            let one = compound(&[
                ("id", Tag::String(RESISTANCE.to_owned())),
                ("base", Tag::Double(base)),
            ]);
            toughness(&BTreeMap::from([(
                ATTRIBUTES.to_owned(),
                Tag::List(vec![one]),
            )]))
        };
        assert_eq!(toughness(&BTreeMap::new()), 0.0);
        assert_eq!([0.6, 7.0, -3.0, f64::NAN].map(tagged), [0.6, 1.0, 0.0, 0.0]);
    }
}
