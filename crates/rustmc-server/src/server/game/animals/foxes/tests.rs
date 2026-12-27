//! Foxes: what they carry, sleep, fear, trust, berries, and the course of a pounce.
//!
//! Sources: docs/provenance/foxes.md.

use super::super::pounce::SEES;
use super::*;
use crate::server::game::animals::cats::tests::{FEET, end, person, with_one};
use crate::server::game::falling::tests::add_player;
use crate::server::game::harm::Striker;
use crate::server::game::mobs::Gaze;
use crate::server::game::paths::Aim;

const HERE: [f64; 3] = [24.5, FEET, 24.5];
const FRIEND: [u8; 16] = [9; 16];

/// A game with one grown fox on the ground, which is not in it, and carries nothing.
fn with_fox() -> (Game, std::path::PathBuf, Animal) {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Fox);
    (animal.position, animal.on_ground) = (HERE, true);
    fox(&mut animal).mouth = None;
    // Noon.
    game.day_time = 6_000;
    (game, dir, animal)
}

fn fox(animal: &mut Animal) -> &mut Fox {
    animal.fox.as_mut().expect("a fox")
}

fn item(name: &str, count: u16) -> ItemStack {
    ItemStack::try_new(name, count, 64).expect("a stack")
}

/// Lets it go on for some ticks without moving. Returns whether it did anything.
fn act(game: &mut Game, animal: &mut Animal, people: &[Person], ticks: u32) -> bool {
    let nobody = Feared::default();
    (0..ticks).fold(false, |did, _| {
        game.tick += 1;
        game.fox_errand(animal, people, &nobody).is_some() || did
    })
}

fn put(game: &mut Game, at: Pos, state: &str) {
    let state = game.source.tables.state(state).expect("a state").id;
    assert!(game.set_block(at, state));
}

#[test]
fn one_new_fox_in_five_carries_something() {
    let mut random = RandomSource::from_world_seed(3);
    let mut counts = BTreeMap::new();
    for _ in 0..10_000 {
        *counts.entry(any_catch(&mut random)).or_insert(0) += 1;
    }
    assert!((7_800..8_200).contains(&counts[&None]), "{counts:?}");
    assert!((350..450).contains(&counts[&Some("minecraft:feather")]));
    assert!((60..140).contains(&counts[&Some("minecraft:emerald")]));
    assert_eq!(counts.len(), CARRIED.len() + 1);
}

#[test]
fn others_wake_it_but_no_foxes_and_nobody_who_sneaks() {
    let (mut game, dir, _) = with_fox();
    let mut near = person(HERE[0] + 11.0, false);
    near.sneaks = true;
    game.spawn_animal(AnimalKind::Fox, [28.5, FEET, 24.5], false, None);
    assert!(game.is_undisturbed(HERE, std::slice::from_ref(&near)));
    near.sneaks = false;
    assert!(!game.is_undisturbed(HERE, &[near]));
    game.spawn_animal(AnimalKind::Cow, [37.5, FEET, 24.5], false, None);
    assert!(game.is_undisturbed(HERE, &[]), "13 blocks away");
    game.spawn_animal(AnimalKind::Cow, [35.5, FEET, 24.5], false, None);
    assert!(!game.is_undisturbed(HERE, &[]));
    end(game, dir);
}

#[test]
fn it_sits_now_and_then_and_wakes_under_the_open_sky() {
    let (mut game, dir, mut animal) = with_fox();
    fox(&mut animal).rest = Rest::Sleeps;
    act(&mut game, &mut animal, &[], 4);
    assert_eq!(fox(&mut animal).rest, Rest::Up);
    let mut sat = 0;
    for _ in 0..4_000 {
        act(&mut game, &mut animal, &[], 1);
        sat += u32::from(fox(&mut animal).flags() == FLAG_SITS);
        // It gets up to go for a walk, which is short here.
        if animal.wander_target.take().is_some() {
            assert_eq!(fox(&mut animal).rest, Rest::Up);
        }
    }
    assert!((1_300..2_700).contains(&sat), "{sat}");
    end(game, dir);
}

#[test]
fn it_gets_up_to_look_at_a_player() {
    let (mut game, dir, mut animal) = with_fox();
    fox(&mut animal).rest = Rest::Sits(LOOK);
    let somewhere = Gaze::Direction(90.0);
    animal.mind.look.start(somewhere, LOOK);
    act(&mut game, &mut animal, &[], 1);
    assert!(fox(&mut animal).rest != Rest::Up || animal.wander_target.is_some());
    fox(&mut animal).rest = Rest::Sits(LOOK);
    animal.mind.look.start(Gaze::Player(1), LOOK);
    act(&mut game, &mut animal, &[], 1);
    assert_eq!(fox(&mut animal).rest, Rest::Up);
    end(game, dir);
}

#[test]
fn it_only_screeches_far_from_players() {
    let near = person(HERE[0] + 15.0, true);
    assert!(!is_alone(HERE, std::slice::from_ref(&near)));
    let far = person(HERE[0] + 17.0, false);
    assert!(is_alone(HERE, &[far]) && is_alone(HERE, &[]));
}

#[test]
fn it_looks_at_a_stranger_before_it_runs() {
    let (mut game, dir, mut animal) = with_fox();
    let stranger = person(HERE[0] + 5.0, false);
    let nobody = Feared::default();
    let mut soonest = u32::MAX;
    for _ in 0..200 {
        fox(&mut animal).flees_to = None;
        game.fox_errand(&mut animal, &[], &nobody);
        let mut ticks = 1..;
        let ran = ticks.find(|_| {
            game.fox_errand(&mut animal, std::slice::from_ref(&stranger), &nobody);
            fox(&mut animal).flees_to.is_some()
        });
        soonest = soonest.min(ran.expect("a tick"));
    }
    assert_eq!(soonest, HESITATES + 1);
    end(game, dir);
}

#[test]
fn it_runs_from_strangers_who_do_not_sneak_and_from_wolves() {
    let (mut game, dir, mut animal) = with_fox();
    let mut runs = |player: &Person, wolf: Option<f64>| {
        fox(&mut animal).flees_to = None;
        let mut wolves = Feared::default();
        if let Some(away) = wolf {
            wolves.add([HERE[0] + away, FEET, HERE[2]]);
        }
        let people = std::slice::from_ref(player);
        // It hesitates for some ticks.
        (0..100).any(|_| {
            game.fox_errand(&mut animal, people, &wolves);
            fox(&mut animal).flees_to.is_some()
        })
    };
    let far = person(HERE[0] + 17.0, false);
    let mut stranger = person(HERE[0] + 14.0, false);
    assert!(runs(&stranger, None) && !runs(&far, None));
    assert!(runs(&far, Some(7.5)) && !runs(&far, Some(11.0)));
    stranger.sneaks = true;
    assert!(!runs(&stranger, None));
    let mut friend = person(HERE[0] + 4.0, false);
    friend.uuid = FRIEND;
    assert!(runs(&friend, None));
    fox(&mut animal).trusted.push(FRIEND);
    let is_free = Feared::default();
    fox(&mut animal).flees_to = None;
    for _ in 0..100 {
        game.fox_errand(&mut animal, std::slice::from_ref(&friend), &is_free);
        assert_eq!(fox(&mut animal).flees_to, None);
    }
    end(game, dir);
}

#[test]
fn it_takes_one_item_and_no_second() {
    let (mut game, dir, mut animal) = with_fox();
    fox(&mut animal).picks_up = true;
    let beside = [HERE[0] + 1.0, FEET, HERE[2]];
    game.add_item(item("minecraft:stick", 3), beside, [0.0; 3], 0);
    act(&mut game, &mut animal, &[], 100);
    assert_eq!(fox(&mut animal).mouth, Some(item("minecraft:stick", 1)));
    act(&mut game, &mut animal, &[], 100);
    let left = game.drops.values().next().expect("the rest");
    assert_eq!(left.item.stack.count(), 2);
    fox(&mut animal).mouth = None;
    fox(&mut animal).picks_up = false;
    act(&mut game, &mut animal, &[], 100);
    assert_eq!(fox(&mut animal).mouth, None, "one that was summoned");
    end(game, dir);
}

#[test]
fn it_strips_a_bush_after_two_seconds() {
    let (mut game, dir, mut animal) = with_fox();
    let at = (25, FEET as i32, 24);
    put(&mut game, at, "minecraft:sweet_berry_bush[age=3]");
    fox(&mut animal).looks_in = 0;
    act(&mut game, &mut animal, &[], WAITS - 1);
    assert_eq!(game.ripe_bush(at), Some(3));
    act(&mut game, &mut animal, &[], 1);
    assert_eq!(game.ripe_bush(at), None);
    assert_eq!(fox(&mut animal).mouth, Some(item(BERRIES, 1)));
    let fallen: u16 = game
        .drops
        .values()
        .map(|drop| drop.item.stack.count())
        .sum();
    assert!((1..=2).contains(&fallen), "{fallen}");
    end(game, dir);
}

#[test]
fn files_keep_what_it_is_and_carries() {
    let fox = Fox {
        is_snowy: true,
        trusted: vec![FRIEND, [4; 16]],
        mouth: Some(item("minecraft:egg", 2)),
        picks_up: true,
        looks_in: FIRST_LOOK,
        ..Fox::default()
    };
    let mut tags = BTreeMap::new();
    fox.write(&mut tags);
    let read = |tags: &_| Fox::read(AnimalKind::Fox, tags, |_| Some(64)).expect("a fox");
    assert_eq!(read(&tags), fox);
    // What cannot be read stays, and leaves no room for anything else.
    let odd = Tag::Compound(BTreeMap::from([("id".to_owned(), Tag::Byte(1))]));
    put_slot(&mut tags, MOUTH, Some((odd.clone(), ALWAYS_DROPS)));
    let odd_one = read(&tags);
    assert!(odd_one.mouth.is_none() && !odd_one.is_free());
    odd_one.write(&mut tags);
    assert_eq!(slot_of(&tags, MOUTH), Some(&odd));
}

#[test]
fn a_dead_one_leaves_what_it_carried() {
    let (mut game, dir, mut animal) = with_fox();
    fox(&mut animal).mouth = Some(item("minecraft:egg", 2));
    let id = animal.entity_id;
    game.animals.insert(id, animal);
    assert!(game.strike_animal(id, 20.0, Striker::mob(1, HERE), 0.0, false));
    let left: Vec<_> = game
        .drops
        .values()
        .map(|drop| drop.item.stack.clone())
        .collect();
    assert_eq!(left, [item("minecraft:egg", 2)]);
    end(game, dir);
}

#[test]
fn a_pounce_goes_as_high_and_far_as_the_official_one() {
    let (mut game, dir, mut animal) = with_fox();
    let hen = game.spawn_animal(AnimalKind::Chicken, [35.0, FEET, 24.5], false, None);
    let hen = hen.expect("a hen");
    // It stands 5.2 blocks away and crouched long enough.
    animal.position[0] = 35.0 - 5.2;
    fox(&mut animal).hunt = Some(Hunt::ready(hen));
    let start = animal.position;
    let mut course = Vec::new();
    for _ in 0..30 {
        game.fox_errand(&mut animal, &[], &Feared::default());
        game.step_animal_physics(&mut animal, [0.0; 2]);
        course.push([animal.position[0] - start[0], animal.position[1] - start[1]]);
        if animal.on_ground {
            break;
        }
    }
    // The first tick, the one after it, and the highest place.
    for (is, should) in [(course[0], [0.8, 0.82]), (course[1], [1.24, 1.55])] {
        let off = [0, 1].map(|axis: usize| (is[axis] - should[axis]).abs());
        assert!(
            off[0] < 0.03 && off[1] < 0.03,
            "{is:?} instead of {should:?}"
        );
    }
    let highest = course.iter().map(|place| place[1]).fold(0.0, f64::max);
    assert!((4.1..4.25).contains(&highest), "{highest}");
    let far = course.last().expect("a place")[0];
    assert!((4.6..5.0).contains(&far), "{far}");
    // It bites when it lands.
    game.fox_errand(&mut animal, &[], &Feared::default());
    assert_eq!(game.animals[&hen].health, 2.0);
    end(game, dir);
}

#[test]
fn a_blow_wakes_it_and_a_leap_into_water_ends() {
    let (mut game, dir, mut animal) = with_fox();
    fox(&mut animal).rest = Rest::Sleeps;
    let id = animal.entity_id;
    game.animals.insert(id, animal);
    game.strike_animal(id, 1.0, Striker::mob(1, HERE), 0.0, false);
    let mut animal = game.animals.remove(&id).expect("the fox");
    assert!(!fox(&mut animal).is_asleep());
    // It swims and never comes to the ground.
    fox(&mut animal).hunt = Some(Hunt::ready(id));
    fox(&mut animal).hunt.as_mut().expect("a hunt").stage = Stage::Leaps(0);
    animal.on_ground = false;
    act(&mut game, &mut animal, &[], 101);
    assert_eq!(fox(&mut animal).flags() & FLAG_LEAPS, 0);
    end(game, dir);
}

#[test]
fn one_that_runs_into_a_wall_looks_for_another_way() {
    let (mut game, dir, mut animal) = with_fox();
    let y = FEET as i32;
    for (z, up) in (22..28).flat_map(|z| (0..2).map(move |up| (z, up))) {
        put(&mut game, (25, y + up, z), "minecraft:stone");
    }
    animal.position[0] = 24.699;
    fox(&mut animal).flees_to = Some([30.5, 24.5]);
    game.step_animal_physics(&mut animal, [0.3, 0.0]);
    assert_eq!(fox(&mut animal).flees_to, None);
    end(game, dir);
}

/// A fox `away` from a hen that does not move, with its hunt at `stage`.
fn with_prey(away: f64, stage: Option<Stage>) -> (Game, std::path::PathBuf, Animal, i32) {
    let (mut game, dir, mut animal) = with_fox();
    let at = [HERE[0] + away, HERE[1], HERE[2]];
    let hen = game.spawn_animal(AnimalKind::Chicken, at, false, None);
    let hen = hen.expect("a hen");
    animal.on_ground = true;
    fox(&mut animal).hunt = stage.map(|stage| {
        let mut hunt = Hunt::ready(hen);
        hunt.stage = stage;
        hunt
    });
    (game, dir, animal, hen)
}

#[test]
fn it_sets_off_at_near_prey_once_a_second() {
    let (mut game, dir, mut animal, _) = with_prey(5.5, None);
    let nobody = Feared::default();
    let mut set_off = Vec::new();
    for _ in 0..60 {
        fox(&mut animal).hunt = None;
        fox(&mut animal).sets_off_in = 0;
        // The first tick may see the hen at once.
        let after = (0..200).find(|_| {
            game.fox_errand(&mut animal, &[], &nobody);
            fox(&mut animal).hunt.is_some_and(|hunt| hunt.is_on())
        });
        set_off.push(after.expect("it sets off"));
        assert!(animal.charges);
    }
    assert!(set_off.iter().all(|after| after % 20 == 0), "{set_off:?}");
    assert!(set_off.iter().any(|after| *after > 0));
    end(game, dir);
}

#[test]
fn it_leaps_at_near_prey_only_before_it_sets_off() {
    for (stage, leaps) in [(Stage::Eyes, true), (Stage::Bites, false)] {
        let (mut game, dir, mut animal, _) = with_prey(3.0, Some(stage));
        let leapt = (0..200).any(|_| {
            fox(&mut animal).sets_off_in = 2;
            game.fox_errand(&mut animal, &[], &Feared::default());
            animal.mind.leaps
        });
        assert_eq!(leapt, leaps, "{stage:?}");
        end(game, dir);
    }
}

#[test]
fn it_crouches_on_while_it_runs_from_a_stranger_and_then_leaps() {
    let (mut game, dir, mut animal, _) = with_prey(5.0, Some(Stage::Crouches(10)));
    let nobody = Feared::default();
    let stranger = person(HERE[0] + 5.0, false);
    fox(&mut animal).flees_to = Some([HERE[0] - 9.0, HERE[2]]);
    for _ in 0..30 {
        game.fox_errand(&mut animal, std::slice::from_ref(&stranger), &nobody);
    }
    assert_eq!(fox(&mut animal).flags(), FLAG_CROUCHES | FLAG_AIMS);
    // Its prey is far away by now.
    animal.position[0] -= 30.0;
    fox(&mut animal).flees_to = None;
    game.fox_errand(&mut animal, &[], &nobody);
    assert_eq!(fox(&mut animal).flags(), FLAG_CROUCHES | FLAG_LEAPS);
    assert!(animal.velocity[1] > 0.8 && animal.velocity[0] > 0.0);
    end(game, dir);
}

#[test]
fn it_stays_where_it_landed_for_three_ticks() {
    let (mut game, dir, mut animal, _) = with_prey(4.0, Some(Stage::Leaps(20)));
    let nobody = Feared::default();
    let marks = [(); 5].map(|()| {
        game.fox_errand(&mut animal, &[], &nobody);
        fox(&mut animal).flags() & FLAG_LEAPS != 0
    });
    assert_eq!(marks, [true, true, true, false, false]);
    end(game, dir);
}

#[test]
fn it_sees_prey_from_32_blocks_and_goes_all_the_way() {
    for (away, sees) in [(31.0, true), (33.0, false)] {
        let (mut game, dir, mut animal, _) = with_prey(away, None);
        let nobody = Feared::default();
        let went = (0..200).any(|_| {
            game.fox_errand(&mut animal, &[], &nobody)
                .is_some_and(|errand| errand.parts().0.is_some())
        });
        assert_eq!(went, sees, "{away}");
        assert_eq!(animal.traveller(0.2, Aim::STROLL).range, SEES);
        end(game, dir);
    }
}

#[test]
fn the_last_blow_throws_it_as_far_as_any_other() {
    let (mut game, dir, mut animal) = with_fox();
    // Two ticks on the floor give it the speed of those that stand.
    for _ in 0..2 {
        game.step_animal_physics(&mut animal, [0.0; 2]);
    }
    assert!(animal.on_ground);
    let id = animal.entity_id;
    game.animals.insert(id, animal);
    let from = [HERE[0] - 2.0, HERE[1], HERE[2]];
    assert!(game.strike_animal(id, 100.0, Striker::mob(1, from), 0.4, false));
    let mut dead = game.animals.remove(&id).expect("the fox");
    assert!(!dead.is_alive());
    let mut highest = 0.0_f64;
    for _ in 0..19 {
        game.throw_dead_animal(&mut dead);
        highest = highest.max(dead.position[1] - FEET);
    }
    assert!((0.9..1.0).contains(&highest), "{highest}");
    let far = dead.position[0] - HERE[0];
    assert!(dead.on_ground && (1.8..2.2).contains(&far), "{far}");
    end(game, dir);
}

#[test]
fn one_that_is_struck_as_it_runs_flies_on_and_then_looks_for_a_new_way() {
    let (mut game, dir, mut animal) = with_fox();
    let id = animal.entity_id;
    // At full speed, to a place far ahead.
    let speed = 0.36;
    (animal.velocity[0], animal.mind.way) = (speed * 0.546, [speed, 0.0]);
    fox(&mut animal).flees_to = Some([HERE[0] + 12.0, HERE[2]]);
    game.animals.insert(id, animal);
    let from = [HERE[0] - 2.0, HERE[1], HERE[2]];
    // Animals move only near players.
    let _told = add_player(&mut game, 1, from);
    game.strike_animal(id, 1.0, Striker::mob(1, from), 0.4, false);
    game.tick_animals();
    let struck = game.animals.get_mut(&id).expect("the fox");
    // 0.4 from the blow, half of what it had, and one more push.
    let far = struck.position[0] - HERE[0];
    assert!((0.62..0.70).contains(&far), "{far}");
    assert!(!struck.on_ground && struck.wander_target.is_none());
    assert_eq!(fox(struck).flees_to, None);
    let landed = (0..20).find_map(|_| {
        game.tick_animals();
        let struck = &game.animals[&id];
        struck
            .wander_target
            .map(|place| (struck.position, place, struck.protection.is_knocked()))
    });
    let (at, [x, z], is_knocked) = landed.expect("it runs on");
    assert!(!is_knocked && at[0] - HERE[0] > 2.0, "{at:?}");
    assert!((x - at[0]).abs() < 7.0 && (z - at[2]).abs() < 7.0);
    end(game, dir);
}

#[test]
fn one_that_is_scared_while_it_stalks_crouches_there() {
    let (mut game, dir, mut animal, _) = with_prey(12.0, None);
    let nobody = Feared::default();
    let stalks = (0..200).any(|_| game.fox_errand(&mut animal, &[], &nobody).is_some());
    assert!(stalks && fox(&mut animal).flags() & FLAG_CROUCHES == 0);
    let stranger = person(HERE[0] + 14.0, false);
    let scared = (0..100).any(|_| {
        game.fox_errand(&mut animal, std::slice::from_ref(&stranger), &nobody);
        fox(&mut animal).flees_to.is_some()
    });
    assert!(scared && fox(&mut animal).flags() & FLAG_CROUCHES != 0);
    end(game, dir);
}
