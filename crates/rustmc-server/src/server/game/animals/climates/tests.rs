//! The looks of cows, pigs and chickens.
//!
//! Sources: entity data of summoned and of born ones on the official Java 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::*;
use crate::server::game::animals::Animal;
use crate::server::game::animals::cats::tests::{end, with_one};
use crate::server::game::entity_files::Kept;

fn told(kind: AnimalKind, climate: Climate) -> Vec<u8> {
    let mut body = Vec::new();
    climate.put_entry(kind, &mut body);
    body
}

#[test]
fn the_biome_gives_the_look() {
    for (biome, climate) in [
        ("minecraft:plains", Climate::Temperate),
        ("minecraft:snowy_plains", Climate::Cold),
        ("minecraft:taiga", Climate::Cold),
        ("minecraft:desert", Climate::Warm),
        ("minecraft:savanna", Climate::Warm),
        ("pack:swamp", Climate::Temperate),
        ("", Climate::Temperate),
    ] {
        assert_eq!(Climate::of_biome(biome), climate, "{biome}");
    }
}

#[test]
fn clients_are_told_as_on_the_official_server() {
    assert_eq!(told(AnimalKind::Cow, Climate::Cold), [0x12, 0x17, 0]);
    assert_eq!(told(AnimalKind::Pig, Climate::Warm), [0x13, 0x1c, 2]);
    assert_eq!(told(AnimalKind::Chicken, Climate::Cold), [0x12, 0x1e, 0]);
    assert!(told(AnimalKind::Cow, Climate::Temperate).is_empty());
    assert!(told(AnimalKind::Sheep, Climate::Warm).is_empty());
}

#[test]
fn files_keep_the_look() {
    let new = || Animal::new_for_test(AnimalKind::Chicken, 5, [0.5, 64.0, 0.5], 0, 0, false);
    for climate in Climate::ALL {
        let mut hen = new();
        hen.climate = climate;
        let Some(Tag::Compound(tags)) = hen.tag() else {
            panic!("alive");
        };
        let mut read = new();
        read.read_tags(tags, |_| Some(1));
        assert_eq!(read.climate, climate);
    }
    let odd = BTreeMap::from([(VARIANT.to_owned(), Tag::String("pack:blue".to_owned()))]);
    assert_eq!(Climate::read(&odd), Climate::Temperate);
}

#[test]
fn a_calf_looks_like_one_of_its_parents() {
    let (mut game, dir, _) = with_one(AnimalKind::Cow);
    let mut add = |id: i32, climate| {
        let mut cow = Animal::new_for_test(AnimalKind::Cow, id, [0.5, 64.0, 0.5], 0, 0, false);
        cow.climate = climate;
        game.animals.insert(id, cow);
        id
    };
    let parents = [add(901, Climate::Cold), add(902, Climate::Warm)];
    let calf = add(903, Climate::Temperate);
    let mut seen = [0; 3];
    for _ in 0..40 {
        game.inherit_climate(calf, parents);
        seen[game.animals[&calf].climate as usize] += 1;
    }
    assert!(seen[0] > 0 && seen[1] == 0 && seen[2] > 0, "{seen:?}");
    end(game, dir);
}
