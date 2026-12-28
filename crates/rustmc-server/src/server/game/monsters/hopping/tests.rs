//! Hops, hits, splitting and files of slimes.
//!
//! Sources: docs/provenance/slimes.md.

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::super::harm::{Hazard, Source};
use super::super::MonsterTypeIds;
use super::*;

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;

fn with_floor() -> (Game, std::path::PathBuf) {
    let (mut game, dir) = test_game(&[(0, 0), (1, 0)]);
    fill_floor(&mut game, GROUND, 0..32, 0..16);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    (game, dir)
}

fn slime(game: &mut Game, size: u8, x: f64) -> i32 {
    let id = game
        .spawn_monster(MonsterKind::Slime, [x, FEET, 8.5])
        .expect("slime");
    let mob = game.monsters.get_mut(&id).expect("slime");
    mob.hopper.as_mut().expect("hopper").size = size;
    mob.health = mob.max_health();
    mob.on_ground = true;
    mob.yaw = -90.0;
    id
}

/// Where a slime that hunts east is in the 20 ticks after it hops.
fn hop(size: u8) -> Vec<[f64; 2]> {
    let (mut game, dir) = with_floor();
    let id = slime(&mut game, size, 4.5);
    let mut mob = game.monsters.remove(&id).expect("slime");
    let feet = [24.5, FEET, 8.5];
    let prey = Prey {
        id: crate::server::game::mobs::Foe::Player(1),
        feet,
        distance: 20.0,
    };
    game.tick = id as u64 % ACTS_EVERY;
    let mut places = Vec::new();
    for tick in 0..20 {
        mob.mind.jolted = false;
        game.tick_slime(&mut mob, Some(&prey), &[]);
        assert_eq!(
            mob.mind.jolted,
            tick == 0,
            "viewers are told of the hop at once"
        );
        // One hop only.
        mob.hopper.as_mut().expect("hopper").wait = 50;
        places.push([mob.position[0] - 4.5, mob.position[1] - FEET]);
        game.tick += 1;
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
    places
}

#[test]
fn slimes_hop_as_far_and_as_high_as_on_the_official_server() {
    // The tick after the hop, and how far and how high it was then.
    let large = [
        (0, 0.36, 0.42),
        (1, 0.557, 0.75),
        (4, 1.097, 1.25),
        (7, 1.544, 1.02),
        (10, 1.928, 0.12),
        (13, 2.213, 0.0),
        (16, 2.264, 0.0),
    ];
    let small = [
        (0, 0.09, 0.42),
        (2, 0.19, 1.0),
        (5, 0.33, 1.25),
        (8, 0.46, 0.8),
        (11, 0.58, 0.0),
        (14, 0.65, 0.0),
    ];
    for (size, official) in [(4, &large[..]), (1, &small[..])] {
        let places = hop(size);
        for (tick, far, high) in official {
            let [x, y] = places[*tick];
            assert!(
                (x - far).abs() < 0.015,
                "size {size}, tick {tick}: {x} {far}"
            );
            assert!(
                (y - high).abs() < 0.01,
                "size {size}, tick {tick}: {y} {high}"
            );
        }
    }
}

#[test]
fn the_wait_is_shorter_for_one_that_hunts() {
    let mut random = RandomSource::from_world_seed(3);
    for (hunts, waits) in [(false, 10..30), (true, 3..10)] {
        for _ in 0..200 {
            let mut hopper = Hopper::of(MonsterKind::Slime, &BTreeMap::new(), 0.0).expect("one");
            let ground = Place::Ground { acts: true };
            assert!(hopper.push(ground, hunts, &mut random).1);
            assert!(waits.contains(&hopper.wait), "{}", hopper.wait);
            assert!(!hopper.push(ground, hunts, &mut random).1);
        }
    }
}

#[test]
fn a_slime_looks_for_a_new_way_only_while_it_is_not_in_the_air() {
    let (mut game, dir) = with_floor();
    let id = slime(&mut game, 1, 8.5);
    let mut mob = game.monsters.remove(&id).expect("slime");
    let left = |mob: &Monster| mob.hopper.as_ref().expect("hopper").turns_in;
    let mut ticks = [0; 2];
    for _ in 0..400 {
        let (before, stood) = (left(&mob), mob.on_ground);
        game.tick_slime(&mut mob, None, &[]);
        game.tick += 1;
        if before > 1 {
            assert_eq!(before - left(&mob), u32::from(stood));
            ticks[usize::from(stood)] += 1;
        }
    }
    assert!(ticks.iter().all(|ticks| *ticks > 50), "{ticks:?}");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_slime_hurts_by_its_size_but_the_smallest_do_not() {
    let damage = |size: u8| {
        let tags = BTreeMap::from([(SIZE.to_owned(), Tag::Int(i32::from(size) - 1))]);
        let hopper = Hopper::of(MonsterKind::Slime, &tags, 0.0).expect("hopper");
        [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard].map(|d| hopper.damage(d))
    };
    assert_eq!(damage(1), [0.0; 3]);
    assert_eq!(damage(2), [2.0, 2.0, 3.0]);
    assert_eq!(damage(4), [3.0, 4.0, 6.0]);
}

#[test]
fn a_dead_slime_leaves_two_to_four_of_half_its_size() {
    for (size, half) in [(4, Some(2)), (2, Some(1)), (1, None)] {
        let (mut game, dir) = with_floor();
        let id = slime(&mut game, size, 8.5);
        let mob = game.monsters.get_mut(&id).expect("slime");
        let name = Tag::String("Bob".to_owned());
        mob.other.insert("CustomName".to_owned(), name.clone());
        game.hurt_monster(id, 100.0, Source::World(Hazard::Fall));
        let mob = game.monsters.remove(&id).expect("dying");
        game.split_slime(&mob);
        let small: Vec<_> = game.monsters.values().collect();
        match half {
            Some(_) => assert!((2..=4).contains(&small.len()), "{}", small.len()),
            None => assert!(small.is_empty()),
        }
        for one in small {
            assert_eq!(one.hopper.as_ref().map(|hopper| hopper.size), half);
            assert_eq!(one.health, one.max_health());
            assert_eq!(one.other.get("CustomName"), Some(&name));
            let aside = (one.position[0] - 8.5).abs();
            assert!((aside - 0.13 * f64::from(size)).abs() < 1.0e-9, "{aside}");
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn sizes_are_kept_in_files_and_strange_ones_do_no_harm() {
    for (in_file, size) in [(0, 1), (3, 4), (-5, 1), (i32::MAX, 127), (i32::MIN, 1)] {
        let tags = BTreeMap::from([(SIZE.to_owned(), Tag::Int(in_file))]);
        let hopper = Hopper::of(MonsterKind::Slime, &tags, 0.0).expect("hopper");
        assert_eq!(i32::from(hopper.size), size);
        let mut written = BTreeMap::new();
        hopper.write(&mut written);
        assert_eq!(written.get(SIZE), Some(&Tag::Int(size - 1)));
    }
    assert!(Hopper::of(MonsterKind::Zombie, &BTreeMap::new(), 0.0).is_none());
}
