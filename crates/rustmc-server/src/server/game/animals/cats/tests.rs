//! Cats: their coats and files, whom they trust, follow and hunt.
//!
//! Sources: docs/provenance/cats.md.

use super::super::pets::{COLLAR, OWNER as OWNER_NAME, PLAIN_COLLAR, SITTING, uuid_tag};
use super::*;
use crate::server::game::falling::tests::test_game;
use crate::server::game::fluids::tests::fill_floor;
use crate::vanilla::feature::BlockTags;

const GROUND: i32 = 70;
pub(in crate::server::game::animals) const FEET: f64 = GROUND as f64 + 1.0;
pub(in crate::server::game::animals) const OWNER: [u8; 16] = [9; 16];

/// A stone floor of three by three chunks with an animal in its middle.
pub(in crate::server::game::animals) fn with_one(
    kind: AnimalKind,
) -> (Game, std::path::PathBuf, Animal) {
    let chunks: Vec<_> = (0..3).flat_map(|x| (0..3).map(move |z| (x, z))).collect();
    let (mut game, dir) = test_game(&chunks);
    fill_floor(&mut game, GROUND, 0..48, 0..48);
    for kind in AnimalKind::ALL {
        game.animal_types.set(kind, kind as u32);
    }
    let id = game.spawn_animal(kind, [24.5, FEET, 24.5], false, None);
    let animal = game.animals.remove(&id.expect("one")).expect("one");
    (game, dir, animal)
}

pub(in crate::server::game::animals) fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
}

pub(in crate::server::game::animals) fn person(x: f64, has_fish: bool) -> Person {
    Person {
        id: 1,
        entity_id: 9_999,
        uuid: OWNER,
        feet: [x, FEET, 24.5],
        is_feared: true,
        has_fish,
        has_treat: false,
        has_carrot: false,
        sneaks: false,
        sprints: false,
        look: [0.0; 2],
        bed: None,
    }
}

fn does(errand: Option<Errand>) -> Option<Doing> {
    errand?.parts().0.map(|(_, does)| does)
}

fn cat(animal: &mut Animal) -> &mut Cat {
    animal.cat.as_mut().expect("a cat")
}

#[test]
fn a_black_cat_needs_a_full_moon() {
    let mut random = RandomSource::from_world_seed(5);
    let mut coats = |moon| {
        let mut counts = [0; COATS.len()];
        for _ in 0..2_200 {
            counts[usize::from(Cat::any_coat(moon, &mut random))] += 1;
        }
        counts
    };
    assert!(coats(1.0).iter().all(|count| (140..260).contains(count)));
    let half = coats(0.5);
    assert_eq!(half[0], 0);
    assert!(half[1..].iter().all(|count| (160..280).contains(count)));
}

#[test]
fn a_file_keeps_coat_collar_owner_and_trust() {
    let tags = BTreeMap::from([
        (COAT.to_owned(), Tag::String("minecraft:tabby".to_owned())),
        (COLLAR.to_owned(), Tag::Byte(11)),
        (OWNER_NAME.to_owned(), uuid_tag(OWNER)),
        (SITTING.to_owned(), Tag::Byte(1)),
    ]);
    let read = Cat::read(AnimalKind::Cat, &tags).expect("a cat");
    assert_eq!((read.coat, read.pet.collar, read.pet.sits), (9, 11, true));
    assert_eq!(read.pet.owner, Some(OWNER));
    let mut written = BTreeMap::new();
    read.write(AnimalKind::Cat, &mut written);
    assert_eq!(written.remove(STAYS_FOREVER), Some(Tag::Byte(1)));
    assert_eq!(written, tags);

    let trusts = BTreeMap::from([(TRUSTING.to_owned(), Tag::Byte(1))]);
    let ocelot = Cat::read(AnimalKind::Ocelot, &trusts).expect("an ocelot");
    assert!(ocelot.trusts && !ocelot.is_shy());
    let mut written = BTreeMap::new();
    ocelot.write(AnimalKind::Ocelot, &mut written);
    assert_eq!(written, trusts);
    assert_eq!(Cat::read(AnimalKind::Cow, &tags), None);

    // Nonsense in a file does no harm.
    let odd = BTreeMap::from([
        (COLLAR.to_owned(), Tag::Byte(-3)),
        (OWNER_NAME.to_owned(), Tag::IntArray(vec![1, 2])),
        (COAT.to_owned(), Tag::String("minecraft:plaid".to_owned())),
    ]);
    let read = Cat::read(AnimalKind::Cat, &odd).expect("a cat");
    assert_eq!((read.coat, read.pet.collar), (PLAIN_COAT, PLAIN_COLLAR));
    assert_eq!(read.pet.owner, None);
}

/// Within so many ticks everybody who is afraid has set off.
const HESITATES: u32 = 100;

#[test]
fn a_stray_comes_for_fish_until_somebody_moves() {
    let (mut game, dir, mut stray) = with_one(AnimalKind::Cat);
    let far = [person(31.5, true)];
    assert_eq!(does(game.cat_errand(&mut stray, &far)), Some(Doing::Creeps));
    assert!(cat(&mut stray).creeps);
    stray.position[0] += 2.0;
    assert_eq!(does(game.cat_errand(&mut stray, &far)), Some(Doing::Creeps));
    let mut moved = far.clone();
    moved[0].feet[0] += 0.09;
    moved[0].look[0] = 359.0;
    assert_eq!(
        does(game.cat_errand(&mut stray, &moved)),
        Some(Doing::Creeps)
    );
    moved[0].look[0] = 6.0;
    let flight = (0..HESITATES).find_map(|_| does(game.cat_errand(&mut stray, &moved)));
    assert_eq!(flight, Some(Doing::Bolts));
    assert!(!cat(&mut stray).creeps);
    end(game, dir);
}

#[test]
fn a_stray_runs_from_whom_it_fears() {
    let (mut game, dir, mut stray) = with_one(AnimalKind::Ocelot);
    let run = |game: &mut Game, stray: &mut Animal, person: Person| {
        cat(stray).flees_to = None;
        let people = [person];
        (0..HESITATES).find_map(|_| does(game.cat_errand(stray, &people)))
    };
    assert_eq!(
        run(&mut game, &mut stray, person(37.5, false)),
        Some(Doing::Shies)
    );
    assert_eq!(
        run(&mut game, &mut stray, person(27.5, false)),
        Some(Doing::Bolts)
    );
    assert_eq!(run(&mut game, &mut stray, person(41.5, false)), None);
    let builder = Person {
        is_feared: false,
        ..person(27.5, false)
    };
    assert_eq!(run(&mut game, &mut stray, builder), None);
    cat(&mut stray).trusts = true;
    assert_eq!(run(&mut game, &mut stray, person(27.5, false)), None);
    end(game, dir);
}

#[test]
fn a_tame_cat_follows_and_lands_beside_its_owner() {
    let (mut game, dir, mut pet) = with_one(AnimalKind::Cat);
    cat(&mut pet).pet.owner = Some(OWNER);
    let mut at = |pet: &mut Animal, x| does(game.cat_errand(pet, &[person(x, false)]));
    assert_eq!(at(&mut pet, 24.5 + 9.9), None);
    assert_eq!(at(&mut pet, 24.5 + 10.1), Some(Doing::Walks));
    assert_eq!(at(&mut pet, 24.5 + 5.1), Some(Doing::Walks));
    assert_eq!(at(&mut pet, 24.5 + 4.9), None);
    cat(&mut pet).pet.sits = true;
    assert_eq!(at(&mut pet, 44.5), None);
    assert_eq!(pet.position[0], 24.5);
    cat(&mut pet).pet.sits = false;
    for _ in 0..50 {
        pet.position = [24.5, FEET, 24.5];
        // Not every tick finds a free place.
        for _ in 0..20 {
            at(&mut pet, 40.5);
        }
        let by = [pet.position[0] - 40.5, pet.position[2] - 24.5].map(f64::abs);
        assert!((2.0..=3.0).contains(&by[0].max(by[1])), "{by:?}");
        assert_eq!(pet.position[1], FEET);
    }
    end(game, dir);
}

#[test]
fn a_cat_naps_on_a_chest_until_its_owner_leaves() {
    let (mut game, dir, mut pet) = with_one(AnimalKind::Cat);
    // The blocks of the tests have no chest; the tag decides.
    let members: &[&str] = &["minecraft:gravel"];
    game.block_tags = BlockTags::from_pairs(&[("minecraft:cats_can_sit_on", members)]);
    let seat = game
        .source
        .tables
        .state("minecraft:gravel")
        .expect("a seat");
    game.store.set_block(27, GROUND + 1, 24, seat.id);
    cat(&mut pet).pet.owner = Some(OWNER);
    pet.on_ground = true;
    let mut at = |pet: &mut Animal, x| does(game.cat_errand(pet, &[person(x, false)]));
    let first = (0..100).position(|_| at(&mut pet, 25.5).is_some());
    assert_eq!(first, Some(40));
    pet.position = [27.5, FEET + 0.875, 24.5];
    assert_eq!(at(&mut pet, 25.5), None);
    assert!(cat(&mut pet).rest.is_there);
    assert_eq!(at(&mut pet, 38.5), Some(Doing::Walks));
    assert!(!cat(&mut pet).rest.is_there);
    // One in love has other things to do.
    pet.in_love_ticks = 600;
    assert!((0..1_000).all(|_| at(&mut pet, 25.5).is_none()));
    end(game, dir);
}

#[test]
fn an_ocelot_creeps_up_to_a_chicken_and_bites() {
    let (mut game, dir, mut ocelot) = with_one(AnimalKind::Ocelot);
    let hen = game.spawn_animal(AnimalKind::Chicken, [33.5, FEET, 24.5], false, None);
    let hen = hen.expect("one");
    let mut hunt = |ocelot: &mut Animal, x| {
        ocelot.position[0] = x;
        let errand = (0..200).find_map(|_| game.cat_errand(ocelot, &[]));
        (does(errand), game.animals.get(&hen).map(|hen| hen.health))
    };
    assert_eq!(hunt(&mut ocelot, 24.5), (Some(Doing::Creeps), Some(4.0)));
    assert_eq!(hunt(&mut ocelot, 30.5), (Some(Doing::Bolts), Some(4.0)));
    assert_eq!(hunt(&mut ocelot, 32.6), (None, Some(1.0)));
    // It bites once a second.
    assert_eq!(hunt(&mut ocelot, 32.6), (None, Some(1.0)));
    end(game, dir);
}

#[test]
fn cats_and_ocelots_leap_at_prey_and_bite_when_they_are_down() {
    for (kind, prey) in [
        (AnimalKind::Ocelot, AnimalKind::Chicken),
        (AnimalKind::Cat, AnimalKind::Rabbit),
    ] {
        let (mut game, dir, mut cat) = with_one(kind);
        let prey = game.spawn_animal(prey, [33.5, FEET, 24.5], false, None);
        let prey = prey.expect("one");
        let mut hunts = |cat: &mut Animal, away: f64| {
            cat.position[0] = 33.5 - away;
            cat.velocity = [0.0; 3];
            cat.mind.leaps = false;
            (0..300).any(|_| {
                game.cat_errand(cat, &[]);
                cat.mind.leaps
            })
        };
        cat.on_ground = true;
        assert!(!hunts(&mut cat, 5.0) && !hunts(&mut cat, 1.5));
        assert!(hunts(&mut cat, 3.0));
        assert_eq!(cat.velocity[1], 0.3);
        cat.on_ground = false;
        assert!(!hunts(&mut cat, 3.0), "it is in the air");
        // Above its prey it does not bite before it is down.
        cat.position[0] = 33.5;
        cat.mind.leaps = true;
        let health = game.animals[&prey].health;
        for leaps in [true, false] {
            cat.mind.leaps = leaps;
            for _ in 0..30 {
                game.cat_errand(&mut cat, &[]);
            }
            let is_bitten = game
                .animals
                .get(&prey)
                .is_none_or(|prey| prey.health < health);
            assert_eq!(is_bitten, !leaps);
        }
        end(game, dir);
    }
}
