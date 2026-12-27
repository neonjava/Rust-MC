//! Armadillos: when they roll up and for how long, scutes, blows, and who fears them.
//!
//! Sources: docs/provenance/armadillos.md.

use super::*;
use crate::server::game::animals::cats::tests::{FEET, end, person, with_one};
use crate::server::game::animals::packets::animal_metadata_packet;
use crate::server::game::harm::{Hazard, Source, Striker};
use crate::server::game::monsters::{MonsterKind, MonsterTypeIds};

fn with_armadillo() -> (Game, std::path::PathBuf, i32) {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Armadillo);
    animal.on_ground = true;
    let id = animal.entity_id;
    game.animals.insert(id, animal);
    game.monster_types = MonsterTypeIds::all_for_test();
    (game, dir, id)
}

/// Lets it go on as the game would. Returns each tick in which its state changed, and
/// what that is then.
fn watch(game: &mut Game, id: i32, people: &[Person], ticks: u32) -> Vec<(u32, State)> {
    let mut seen = Vec::new();
    for tick in 1..=ticks {
        game.tick += 1;
        let threats = game.threats();
        let mut animal = game.animals.remove(&id).expect("it");
        let before = state(&animal);
        game.armadillo_errand(&mut animal, people, &threats);
        if state(&animal) != before {
            seen.push((tick, state(&animal)));
        }
        game.animals.insert(id, animal);
    }
    seen
}

fn state(animal: &Animal) -> State {
    animal.armadillo.as_ref().expect("an armadillo").state
}

fn hit(game: &mut Game, id: i32, by: i32) {
    let from = [23.5, FEET, 24.5];
    game.hurt_animal(id, 1.0, Source::Creature(Striker::mob(by, from)));
}

fn sprinter(x: f64) -> Person {
    Person {
        sprints: true,
        ..person(x, false)
    }
}

#[test]
fn it_rolls_up_before_who_sprints_and_unrolls_when_they_are_gone() {
    let (mut game, dir, id) = with_armadillo();
    assert_eq!(watch(&mut game, id, &[person(27.5, false)], 60), []);
    // Its half width, theirs and seven blocks.
    assert_eq!(watch(&mut game, id, &[sprinter(24.5 + 7.7)], 60), []);
    let seen = watch(&mut game, id, &[sprinter(24.5 + 7.6)], 60);
    let [(rolls, State::Rolls), (rolled, State::Scared)] = seen[..] else {
        panic!("{seen:?}");
    };
    assert!(rolls <= 5 && rolled == rolls + 11, "{seen:?}");
    let seen = watch(&mut game, id, &[], 100);
    let [(turns, State::Unrolls), (stands, State::Idle)] = seen[..] else {
        panic!("{seen:?}");
    };
    assert!(
        (45..=50).contains(&turns) && stands == turns + 30,
        "{seen:?}"
    );
    end(game, dir);
}

#[test]
fn danger_while_it_unrolls_keeps_it_rolled_up() {
    let (mut game, dir, id) = with_armadillo();
    watch(&mut game, id, &[sprinter(26.5)], 20);
    let seen = watch(&mut game, id, &[], 60);
    assert_eq!(seen.last().map(|seen| seen.1), Some(State::Unrolls));
    let seen = watch(&mut game, id, &[sprinter(26.5)], 10);
    assert_eq!(seen.last().map(|seen| seen.1), Some(State::Scared));
    end(game, dir);
}

#[test]
fn it_fears_the_undead_only() {
    for (kind, by, fears) in [
        (MonsterKind::Zombie, [7.6, 0.0], true),
        (MonsterKind::Zombie, [7.9, 0.0], false),
        (MonsterKind::Zombie, [2.0, 2.5], true),
        (MonsterKind::Zombie, [2.0, 3.1], false),
        (MonsterKind::Zombie, [2.0, -3.3], true),
        (MonsterKind::Skeleton, [-5.0, 0.0], true),
        (MonsterKind::Creeper, [2.0, 0.0], false),
        (MonsterKind::Spider, [2.0, 0.0], false),
    ] {
        let (mut game, dir, id) = with_armadillo();
        let at = [24.5 + by[0], FEET + by[1], 24.5];
        game.spawn_monster(kind, at).expect("a monster");
        let seen = watch(&mut game, id, &[], 40);
        assert_eq!(!seen.is_empty(), fears, "{kind:?} {by:?}");
        end(game, dir);
    }
}

#[test]
fn it_does_not_roll_up_in_the_air() {
    let (mut game, dir, id) = with_armadillo();
    game.animals.get_mut(&id).expect("it").on_ground = false;
    assert_eq!(watch(&mut game, id, &[sprinter(26.5)], 40), []);
    end(game, dir);
}

#[test]
fn a_blow_rolls_it_up_at_once_and_later_ones_hurt_less() {
    let (mut game, dir, id) = with_armadillo();
    let cow = game.spawn_animal(AnimalKind::Cow, [26.5, FEET, 24.5], false, None);
    let cow = cow.expect("a cow");
    hit(&mut game, id, cow);
    let animal = &game.animals[&id];
    // The first counts in full, and it does not run.
    assert_eq!(
        (state(animal), animal.health, animal.panic_ticks),
        (State::Rolls, 11.0, 0)
    );
    assert_eq!(animal.softened(5.0), 2.0);
    assert_eq!(animal.softened(0.5), 0.0);
    // A mob that stays near is feared for a while longer.
    let seen = watch(&mut game, id, &[], 200);
    assert!(
        seen.len() == 3 && (135..=155).contains(&seen[1].0),
        "{seen:?}"
    );
    end(game, dir);
}

#[test]
fn a_player_who_hit_it_is_feared_even_if_nothing_hurts_them() {
    let (mut game, dir, id) = with_armadillo();
    let player = Person {
        is_feared: false,
        ..person(27.5, false)
    };
    let mut animal = game.animals.remove(&id).expect("it");
    let armadillo = animal.armadillo.as_mut().expect("an armadillo");
    armadillo.grudge = Some((player.entity_id, GRUDGE_TICKS));
    armadillo.turn(State::Rolls);
    game.animals.insert(id, animal);
    let seen = watch(&mut game, id, &[player], 200);
    let unrolls = seen.iter().find(|seen| seen.1 == State::Unrolls);
    assert!(
        unrolls.is_some_and(|seen| (140..=150).contains(&seen.0)),
        "{seen:?}"
    );
    end(game, dir);
}

#[test]
fn it_unrolls_soon_if_who_hit_it_is_gone() {
    let (mut game, dir, id) = with_armadillo();
    let cow = game.spawn_animal(AnimalKind::Cow, [26.5, FEET, 24.5], false, None);
    let cow = cow.expect("a cow");
    hit(&mut game, id, cow);
    game.animals.remove(&cow);
    let seen = watch(&mut game, id, &[], 100);
    assert_eq!(
        seen,
        [(13, State::Scared), (52, State::Unrolls), (82, State::Idle)]
    );
    // Nobody there to be afraid of.
    hit(&mut game, id, 12_345);
    assert_eq!(state(&game.animals[&id]), State::Idle);
    end(game, dir);
}

#[test]
fn fire_makes_it_run_and_a_fall_does_not() {
    let (mut game, dir, id) = with_armadillo();
    watch(&mut game, id, &[sprinter(26.5)], 20);
    game.hurt_animal(id, 5.0, Source::World(Hazard::Fall));
    let animal = &game.animals[&id];
    assert_eq!((state(animal), animal.health), (State::Scared, 10.0));
    game.animals.get_mut(&id).expect("it").protection = Default::default();
    game.hurt_animal(id, 1.0, Source::World(Hazard::Burning));
    let animal = &game.animals[&id];
    assert_eq!(state(animal), State::Idle);
    assert!(animal.panic_ticks > 0);
    end(game, dir);
}

#[test]
fn only_grown_ones_shed_and_the_young_catch_up() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Armadillo);
    let left = |animal: &Animal| animal.armadillo.as_ref().expect("it").sheds_in;
    assert!((6_000..=12_000).contains(&left(&animal)));
    animal.armadillo.as_mut().expect("it").sheds_in = 1;
    animal.age = -100;
    let drops = game.drops.len();
    for _ in 0..3 {
        game.shed(&mut animal);
    }
    assert_eq!((left(&animal), game.drops.len()), (-2, drops));
    animal.age = 0;
    game.shed(&mut animal);
    assert_eq!(game.drops.len(), drops + 1);
    assert!((6_000..=12_000).contains(&left(&animal)));
    end(game, dir);
}

#[test]
fn it_looks_and_is_saved_as_on_the_official_server() {
    let mut animal = Animal::new_for_test(AnimalKind::Armadillo, 1, [0.0; 3], 0, 0, false);
    let shown = |animal: &Animal| animal_metadata_packet(animal).body[1..].to_vec();
    let mut bytes = vec![0x09, 0x03, 0x41, 0x40, 0x00, 0x00];
    let with = |more: &[u8]| [&bytes[..], more].concat();
    let (rolled, stands, new) = (
        with(&[0x12, 0x24, 0x02, 0xff]),
        with(&[0x12, 0x24, 0x00, 0xff]),
        with(&[0xff]),
    );
    bytes.clear();
    assert_eq!(shown(&animal), new);
    let armadillo = animal.armadillo.as_mut().expect("it");
    armadillo.turn(State::Scared);
    armadillo.sheds_in = 77;
    let mut tags = BTreeMap::new();
    armadillo.write(&mut tags);
    assert_eq!(tags[STATE], Tag::String("scared".to_owned()));
    assert_eq!(shown(&animal), rolled);
    animal.armadillo.as_mut().expect("it").startle();
    assert_eq!(shown(&animal), stands);
    // Saved while it was rolled up, it stands.
    let read = Armadillo::read(AnimalKind::Armadillo, &tags).expect("an armadillo");
    assert_eq!((read.state, read.sheds_in), (State::Idle, 77));
    assert_eq!(Armadillo::read(AnimalKind::Cow, &tags), None);
}

#[test]
fn spiders_fear_those_that_are_not_rolled_up() {
    let (mut game, dir, id) = with_armadillo();
    let near = |game: &Game| {
        let feared = game.feared_armadillos();
        feared.nearest([26.5, FEET, 24.5], [6.0, 3.0]).is_some()
    };
    assert!(near(&game));
    watch(&mut game, id, &[sprinter(26.5)], 20);
    assert!(!near(&game));
    end(game, dir);
}
