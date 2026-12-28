//! Rabbits: the course of a hop, coats, fear and carrots.
//!
//! Sources: docs/provenance/rabbits.md.

use super::*;
use crate::server::game::animals::cats::tests::{FEET, end, person, with_one};
use crate::server::game::harm::Striker;
use crate::server::game::monsters::MonsterKind;

/// How far and how high a rabbit is in each tick after it sets off at that pace.
fn course(does: Doing, ticks: usize) -> Vec<[f64; 2]> {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    (animal.position, animal.on_ground) = ([10.5, FEET, 24.5], true);
    animal.rabbit.as_mut().expect("a rabbit").rests = Some(0);
    let way = [animal.kind.pace(does), 0.0];
    let course = (0..ticks).map(|_| {
        game.hop_along(&mut animal, way);
        [animal.position[0] - 10.5, animal.position[1] - FEET]
    });
    let course = course.collect();
    end(game, dir);
    course
}

fn assert_near(is: [f64; 2], should: [f64; 2]) {
    let off = [0, 1].map(|axis| (is[axis] - should[axis]).abs());
    assert!(
        off[0] < 0.001 && off[1] < 0.001,
        "{is:?} instead of {should:?}"
    );
}

#[test]
fn it_flees_in_hops_of_fourteen_ticks() {
    let course = course(Doing::Flees, 15);
    let official = [
        (0, [0.4911, 0.3832]),
        (1, [0.7724, 0.6803]),
        (4, [1.5480, 1.0724]),
    ];
    for (tick, place) in official {
        assert_near(course[tick], place);
    }
    // The one on the official server ran in a slight curve, so it got less far from
    // where it began: 2.623 and 3.113 blocks.
    for (tick, far) in [(9, 2.623), (13, 3.113)] {
        assert!((0.0..0.11).contains(&(course[tick][0] - far)), "{course:?}");
    }
    assert!(course[9][1] > 0.1 && course[10][1] == 0.0 && course[13][1] == 0.0);
    assert!(course[14][1] > 0.3, "the next hop");
}

#[test]
fn it_comes_for_a_carrot_in_hops_of_21_ticks() {
    let course = course(Doing::Follows, 22);
    for (tick, place) in [
        (0, [0.1455, 0.3832]),
        (2, [0.3147, 0.8930]),
        (5, [0.5571, 1.0421]),
        (8, [0.7893, 0.4909]),
        (11, [1.0074, 0.0]),
        (17, [1.0853, 0.0]),
    ] {
        assert_near(course[tick], place);
    }
    assert!(course[21][1] > 0.3, "the next hop");
}

#[test]
fn a_stroll_is_lower() {
    let highest = course(Doing::Walks, 12)
        .iter()
        .map(|place| place[1])
        .fold(0.0, f64::max);
    assert!((0.55..0.65).contains(&highest), "{highest}");
}

#[test]
fn the_biome_gives_the_coats() {
    let mut random = RandomSource::from_world_seed(7);
    let mut coats = |biome| {
        let mut counts = BTreeMap::new();
        for _ in 0..1_000 {
            *counts.entry(coat_of(biome, &mut random)).or_insert(0) += 1;
        }
        counts
    };
    assert_eq!(coats("minecraft:desert"), BTreeMap::from([(4, 1_000)]));
    let cold = coats("minecraft:snowy_plains");
    assert_eq!(cold.keys().copied().collect::<Vec<_>>(), [1, 3]);
    assert!((750..850).contains(&cold[&1]), "{cold:?}");
    let other = coats("minecraft:meadow");
    assert_eq!(other.keys().copied().collect::<Vec<_>>(), [0, 2, 5]);
    assert!((60..140).contains(&other[&2]), "{other:?}");
}

#[test]
fn it_runs_from_players_without_a_carrot_and_from_monsters() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    let mut runs = |away: f64, has_carrot, dangers: &Dangers| {
        let mut player = person(24.5 + away, false);
        player.has_carrot = has_carrot;
        animal.rabbit = Some(Rabbit::default());
        // It hesitates for some ticks.
        let people = [player];
        (0..100).any(|_| {
            let errand = game.rabbit_errand(&mut animal, &people, dangers);
            errand.is_some()
        })
    };
    let safe = Dangers::default();
    assert!(runs(7.5, false, &safe) && !runs(9.0, false, &safe) && !runs(5.0, true, &safe));
    let mut wolf = Dangers::default();
    wolf.wolves.add([33.5, FEET, 24.5]);
    assert!(runs(20.0, false, &wolf));
    let mut zombie = Dangers::default();
    zombie.monsters.add([33.5, FEET, 24.5]);
    assert!(!runs(20.0, false, &zombie));
    zombie.monsters.add([27.5, FEET, 24.5]);
    assert!(runs(20.0, false, &zombie));
    end(game, dir);
}

#[test]
fn only_with_rabbits_there_are_dangers() {
    let (mut game, dir, rabbit) = with_one(AnimalKind::Rabbit);
    game.monster_types = crate::server::game::monsters::MonsterTypeIds::all_for_test();
    let zombie = game.spawn_monster(MonsterKind::Zombie, [26.5, FEET, 24.5]);
    assert!(zombie.is_some());
    let feared = |game: &Game| {
        game.dangers()
            .monsters
            .nearest([24.5, FEET, 24.5], [4.0; 2])
    };
    assert_eq!(feared(&game), None);
    game.animals.insert(rabbit.entity_id, rabbit);
    assert!(feared(&game).is_some());
    end(game, dir);
}

#[test]
fn files_keep_the_coat() {
    for coat in [0, 5, KILLER] {
        let rabbit = Rabbit {
            coat,
            sated: 12,
            rests: Some(FIRST_REST),
            is_new: true,
            ..Rabbit::default()
        };
        let mut tags = BTreeMap::new();
        rabbit.write(&mut tags);
        assert_eq!(Rabbit::read(AnimalKind::Rabbit, &tags), Some(rabbit));
    }
    let odd = BTreeMap::from([(COAT.to_owned(), Tag::Int(6))]);
    assert_eq!(Rabbit::read(AnimalKind::Rabbit, &odd).expect("one").coat, 0);
}

#[test]
fn it_steals_from_ripe_carrots_but_not_while_somebody_offers_one() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    let place = (26, FEET as i32, 24);
    let ripe = game
        .source
        .tables
        .state("minecraft:carrots[age=7]")
        .expect("a state")
        .id;
    assert!(game.set_block(place, ripe));
    let mut giver = person(28.5, false);
    giver.has_carrot = true;
    animal.position = [24.5, FEET, 24.5];
    animal.rabbit.as_mut().expect("a rabbit").looks_in = Some(0);
    let safe = Dangers::default();
    let errand = |game: &mut Game, animal: &mut Animal, people: &[Person]| {
        game.rabbit_errand(animal, people, &safe).is_some()
    };
    assert!(!errand(&mut game, &mut animal, &[giver]));
    assert!(errand(&mut game, &mut animal, &[]), "it goes there");
    assert_eq!(beside(place, animal.position), Some([25.5, FEET, 24.5]));
    // Beside it, it waits in vain.
    animal.position[0] = 25.5;
    assert!(errand(&mut game, &mut animal, &[]));
    assert_eq!(beside(place, animal.position), None);
    animal.position[0] = 25.8;
    assert!(!errand(&mut game, &mut animal, &[]), "it eats");
    let left = game
        .store
        .block(place.0, place.1, place.2)
        .expect("a block");
    assert_eq!(
        game.source.tables.state_name(left),
        Some("minecraft:carrots[age=6]")
    );
    assert_eq!(animal.rabbit.expect("a rabbit").sated, FULL);
    end(game, dir);
}

#[test]
fn only_stray_cats_hunt_rabbits() {
    let (mut game, dir, rabbit) = with_one(AnimalKind::Rabbit);
    let id = game.spawn_animal(AnimalKind::Cat, [26.5, FEET, 24.5], false, None);
    let mut animal = game.animals.remove(&id.expect("one")).expect("a cat");
    game.animals.insert(rabbit.entity_id, rabbit);
    let mut cat = animal.cat.take().expect("a cat");
    let mut hunts = |cat: &mut _| (0..500).any(|_| game.hunt_of(cat, &mut animal).is_some());
    assert!(hunts(&mut cat));
    cat.pet.owner = Some([7; 16]);
    assert!(!hunts(&mut cat));
    end(game, dir);
}

#[test]
fn one_that_runs_already_runs_on_after_a_blow() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    let away = Some([44.5, 24.5]);
    animal.on_ground = true;
    animal.rabbit.as_mut().expect("a rabbit").flees_to = away;
    let id = animal.entity_id;
    game.animals.insert(id, animal);
    game.strike_animal(
        id,
        1.0,
        Striker::player(9_999, [23.5, FEET, 24.5]),
        0.4,
        true,
    );
    game.tick_animals();
    let animal = &game.animals[&id];
    assert!(animal.panic_ticks > 0 && animal.wander_target.is_none());
    assert_eq!(animal.rabbit.as_ref().expect("a rabbit").flees_to, away);
    end(game, dir);
}

#[test]
fn it_decides_how_long_it_rests_when_it_lands() {
    let mut rabbit = Rabbit::default();
    let [fast, slow] = [Doing::Flees, Doing::Follows].map(|does| AnimalKind::Rabbit.pace(does));
    // It lands in flight, and wants to go slowly from then on.
    assert!(rabbit.hop(true, [fast, 0.0]).1.is_none());
    let mut ticks = 1..;
    let rested = ticks.find(|_| rabbit.hop(true, [slow, 0.0]).1.is_some());
    assert_eq!(rested, Some(SHORT_REST));
}

/// Even if it is still in the air, or somebody it fears stands beside it.
#[test]
fn a_new_one_rests_before_its_first_hop() {
    let fast = [AnimalKind::Rabbit.pace(Doing::Flees), 0.0];
    for falls in [0, 2] {
        let mut rabbit = Rabbit::read(AnimalKind::Rabbit, &BTreeMap::new()).expect("a rabbit");
        for _ in 0..falls {
            assert!(rabbit.hop(false, fast).1.is_none());
        }
        let mut ticks = 0..;
        let rested = ticks.find(|_| rabbit.hop(true, fast).1.is_some());
        assert_eq!(rested, Some(FIRST_REST), "after {falls} ticks in the air");
    }
}

#[test]
fn a_new_one_points_at_the_middle_of_the_world() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    (animal.position, animal.on_ground, animal.yaw) = ([10.5, FEET, 10.5], true, 0.0);
    game.hop_along(&mut animal, [0.0; 2]);
    assert_eq!(animal.yaw, 135.0);
    // Only once.
    animal.yaw = 20.0;
    game.hop_along(&mut animal, [0.0; 2]);
    assert_eq!(animal.yaw, 20.0);
    end(game, dir);
}

#[test]
fn viewers_are_told_of_a_hop_at_once() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    animal.on_ground = true;
    for _ in 0..40 {
        game.hop_along(&mut animal, [0.0; 2]);
    }
    assert!(!animal.mind.jolted, "it sits");
    let way = [animal.kind.pace(Doing::Flees), 0.0];
    while animal.on_ground {
        assert!(!animal.mind.jolted, "it still sits");
        game.hop_along(&mut animal, way);
    }
    assert!(animal.mind.jolted);
    end(game, dir);
}

#[test]
fn a_wall_ends_the_flight_in_that_direction() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    let stone = game
        .source
        .tables
        .state("minecraft:stone")
        .expect("a state")
        .id;
    for (y, z) in (0..3).flat_map(|y| (20..30).map(move |z| (y, z))) {
        assert!(game.set_block((26, FEET as i32 + y, z), stone));
    }
    (animal.position, animal.on_ground) = ([25.5, FEET, 24.5], true);
    animal.rabbit.as_mut().expect("a rabbit").flees_to = Some([36.5, 24.5]);
    let way = [animal.kind.pace(Doing::Flees), 0.0];
    for _ in 0..40 {
        game.hop_along(&mut animal, way);
    }
    assert!(animal.position[0] < 26.0, "{:?}", animal.position);
    assert_eq!(animal.rabbit.expect("a rabbit").flees_to, None);
    end(game, dir);
}

#[test]
fn one_in_ten_leaves_a_foot_if_a_player_killed_it() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Rabbit);
    let id = animal.entity_id;
    animal.health = 1.0;
    let mut feet = |by_player| {
        let kills = (0..1_000).filter(|_| {
            game.animals.insert(id, animal.clone());
            assert!(game.strike_animal(
                id,
                8.0,
                Striker::player(1, animal.position),
                0.0,
                by_player
            ));
            let is_foot = |drop: &crate::server::game::drops::Dropped| {
                drop.item.stack.item() == "minecraft:rabbit_foot"
            };
            let left = game.drops.values().any(is_foot);
            game.drops.clear();
            left
        });
        kills.count()
    };
    assert!((60..140).contains(&feet(true)));
    assert_eq!(feet(false), 0);
    end(game, dir);
}
