//! Rams: where they start, whom they throw, and what walls do.
//!
//! Sources: docs/provenance/goats.md.

use super::*;
use crate::server::game::animals::cats::tests::{FEET, end, with_one};

const HERE: [f64; 3] = [18.5, FEET, 24.5];

fn with_goat() -> (Game, std::path::PathBuf, i32) {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Goat);
    (animal.position, animal.on_ground) = (HERE, true);
    animal.voice_type = VoiceType::Classic;
    let goat = animal.goat.as_mut().expect("a goat");
    (goat.rams_in, goat.jumps_in, goat.horns) = (0, 100_000, [true; 2]);
    let id = animal.entity_id;
    game.animals.insert(id, animal);
    (game, dir, id)
}

/// Lets a goat go on for some ticks as the game would. Returns how far it came.
fn act(game: &mut Game, id: i32, ticks: u32) -> f64 {
    let mut farthest = f64::MIN;
    for _ in 0..ticks {
        game.tick += 1;
        let mut animal = game.animals.remove(&id).expect("the goat");
        let errand = game.goat_errand(&mut animal, false);
        let runs = animal.goat.as_ref().and_then(Goat::runs);
        let mut way = [0.0; 2];
        if let Some((goal, does)) = errand.and_then(|errand| errand.parts().0) {
            let [dx, dz] = [0, 2].map(|axis| goal[axis] - animal.position[axis]);
            let speed = animal.kind.pace(does) / dx.hypot(dz);
            way = [dx * speed, dz * speed];
        }
        if let Some(run) = runs {
            way = run.map(|part| part * animal.kind.pace(Doing::Bolts));
        }
        let before = animal.position[0];
        game.step_animal_physics(&mut animal, way);
        if runs.is_some() && animal.position[0] == before {
            game.run_into_wall(&mut animal);
        }
        farthest = farthest.max(animal.position[0]);
        game.animals.insert(id, animal);
    }
    farthest
}

fn rams_in(game: &Game, id: i32) -> u32 {
    game.animals[&id].goat.as_ref().expect("a goat").rams_in
}

#[test]
fn it_starts_seven_blocks_away_on_the_nearest_axis() {
    let first = |feet, position| rams_at(Foe::Animal(1), feet, position)[0].start;
    let at = |x: f64, z: f64| [x + 0.5, FEET, z + 0.5];
    // The places of official goats, which stood at 0 0.
    for (target, start) in [
        ([6.0, 3.0], [-1.0, 3.0]),
        ([2.0, 10.0], [2.0, 3.0]),
        ([-6.0, 1.0], [1.0, 1.0]),
        ([-1.0, -12.0], [-1.0, -5.0]),
        ([0.0, 3.0], [0.0, -4.0]),
    ] {
        let found = first(at(target[0], target[1]), at(0.0, 0.0));
        assert_eq!(found, [start[0] + 0.5, start[1] + 0.5], "{target:?}");
    }
}

#[test]
fn it_throws_a_cow_and_then_rests() {
    let (mut game, dir, id) = with_goat();
    let cow = game.spawn_animal(AnimalKind::Cow, [24.5, FEET, 24.5], false, None);
    let cow = cow.expect("a cow");
    act(&mut game, id, 90);
    let hit = &game.animals[&cow];
    assert_eq!(hit.health, 8.0);
    assert!((2.3..2.9).contains(&hit.velocity[0]), "{:?}", hit.velocity);
    assert!((500..=6_000).contains(&rams_in(&game, id)));
    end(game, dir);
}

#[test]
fn it_follows_somebody_who_moves_until_it_runs() {
    for goes_early in [true, false] {
        let (mut game, dir, id) = with_goat();
        let cow = game.spawn_animal(AnimalKind::Cow, [25.5, FEET, 24.5], false, None);
        let cow = cow.expect("a cow");
        let runs = |game: &Game| game.animals[&id].goat.as_ref().and_then(Goat::runs);
        act(&mut game, id, 3);
        for _ in 0..100 {
            if goes_early || runs(&game).is_some() {
                break;
            }
            act(&mut game, id, 1);
        }
        assert_eq!(runs(&game).is_none(), goes_early);
        game.animals.get_mut(&cow).expect("a cow").position[2] = 28.5;
        act(&mut game, id, 130);
        let is_hit = game.animals[&cow].health < 10.0;
        assert_eq!(is_hit, goes_early);
        end(game, dir);
    }
}

#[test]
fn it_leaves_other_goats_alone_and_looks_again_later() {
    let (mut game, dir, id) = with_goat();
    game.spawn_animal(AnimalKind::Goat, [24.5, FEET, 24.5], false, None);
    act(&mut game, id, 1);
    assert_eq!(rams_in(&game, id), 600);
    end(game, dir);
}

#[test]
fn rock_breaks_a_horn_and_earth_does_not() {
    for (block, breaks) in [("minecraft:stone", true), ("minecraft:dirt", false)] {
        let (mut game, dir, id) = with_goat();
        let y = FEET as i32;
        let state = game.source.tables.state(block).expect("a block").id;
        for (z, up) in (22..28).flat_map(|z| (0..2).map(move |up| (z, up))) {
            game.set_block((26, y + up, z), state);
        }
        let mut animal = game.animals.remove(&id).expect("the goat");
        animal.goat.as_mut().expect("a goat").act = Act::Rams(Ram {
            at: Foe::Animal(1),
            start: [18.5, 24.5],
            towards: [1.0, 0.0],
            end: [30.5, 24.5],
            stage: Stage::Runs(0),
        });
        game.animals.insert(id, animal);
        act(&mut game, id, 40);
        assert_eq!(game.drops.len(), usize::from(breaks), "{block}");
        assert!(rams_in(&game, id) > 500);
        end(game, dir);
    }
}
