//! Goats: new ones, the young, horns, voices and world files.
//!
//! Sources: docs/provenance/goats.md.

use super::*;
use crate::server::game::animals::cats::tests::{FEET, end, with_one};

fn goat(animal: &mut Animal) -> &mut Goat {
    animal.goat.as_mut().expect("a goat")
}

#[test]
fn some_new_goats_scream_and_some_lack_a_horn() {
    let (mut game, dir, _) = with_one(AnimalKind::Goat);
    let (mut screams, mut lacks) = (0, 0);
    for _ in 0..2_000 {
        let id = game.spawn_animal(AnimalKind::Goat, [24.5, FEET, 24.5], false, None);
        let animal = game.animals.remove(&id.expect("a goat")).expect("it");
        screams += u32::from(animal.voice_type == VoiceType::Screaming);
        let horns = animal.goat.expect("a goat").horns;
        assert_ne!(horns, [false; 2]);
        lacks += u32::from(horns != [true; 2]);
    }
    assert!((15..75).contains(&screams), "{screams}");
    assert!((140..260).contains(&lacks), "{lacks}");
    end(game, dir);
}

#[test]
fn a_young_one_has_the_voice_of_a_parent_and_both_horns() {
    let (mut game, dir, mut loud) = with_one(AnimalKind::Goat);
    loud.voice_type = VoiceType::Screaming;
    goat(&mut loud).horns = [false; 2];
    let loud_id = loud.entity_id;
    game.animals.insert(loud_id, loud);
    let mut new = |young| {
        let id = game.spawn_animal(AnimalKind::Goat, [24.5, FEET, 24.5], young, None);
        id.expect("a goat")
    };
    let [calm, young] = [new(false), new(true)];
    game.animals.get_mut(&calm).expect("it").voice_type = VoiceType::Classic;
    let mut screams = 0;
    for _ in 0..200 {
        game.inherit_from_goats(young, [loud_id, calm]);
        screams += u32::from(game.animals[&young].voice_type == VoiceType::Screaming);
    }
    assert!((70..130).contains(&screams), "{screams}");
    assert_eq!(
        game.animals[&young].goat.as_ref().expect("it").horns,
        [true; 2]
    );
    end(game, dir);
}

#[test]
fn horns_break_off_one_by_one_and_are_instruments() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Goat);
    let mut one = animal.goat.take().expect("a goat");
    one.horns = [true; 2];
    for left in [1, 0, 0] {
        game.break_a_horn(&mut one, &mut animal);
        assert_eq!(one.horns.iter().filter(|has| **has).count(), left);
    }
    animal.voice_type = VoiceType::Screaming;
    one.horns = [false, true];
    game.break_a_horn(&mut one, &mut animal);
    let horns: Vec<_> = game.drops.values().map(|drop| &drop.item.stack).collect();
    assert_eq!(horns.len(), 3);
    assert!(horns.iter().all(|horn| horn.item() == HORN));
    let named = horns
        .iter()
        .filter_map(|horn| horn.components().instrument());
    let loud = named.filter(|name| SCREAMING_HORNS.contains(name)).count();
    assert_eq!(loud, 1);
    end(game, dir);
}

#[test]
fn files_keep_horns_voice_and_breaks_and_other_memories() {
    let of = |pairs: Vec<(&str, Tag)>| {
        let pairs = pairs.into_iter();
        Tag::Compound(pairs.map(|(name, tag)| (name.to_owned(), tag)).collect())
    };
    let other = of(vec![(VALUE, Tag::Int(7))]);
    let memories = of(vec![("minecraft:other", other.clone())]);
    let mut tags = BTreeMap::from([(BRAIN.to_owned(), of(vec![(MEMORIES, memories)]))]);
    let goat = Goat {
        horns: [false, true],
        act: Act::Nothing,
        rams_in: 1_234,
        jumps_in: 567,
        was_in_the_air: false,
    };
    goat.write(true, &mut tags);
    assert_eq!(Goat::read(AnimalKind::Goat, &tags), Some(goat));
    assert_eq!(voice_of(&tags), VoiceType::Screaming);
    assert_eq!(
        tags[BRAIN]
            .get(MEMORIES)
            .and_then(|all| all.get("minecraft:other")),
        Some(&other)
    );
    // One without a word about its horns has both.
    let plain = Goat::read(AnimalKind::Goat, &BTreeMap::new()).expect("a goat");
    assert_eq!(
        (plain.horns, voice_of(&BTreeMap::new())),
        ([true; 2], VoiceType::Classic)
    );
}
