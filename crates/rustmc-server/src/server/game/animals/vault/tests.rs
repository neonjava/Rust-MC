//! Long jumps: their speeds, the places they are for, and the flight.
//!
//! Sources: docs/provenance/goats.md.

use super::*;
use crate::server::game::animals::AnimalKind;
use crate::server::game::animals::cats::tests::{FEET, end, with_one};

#[test]
fn speeds_are_those_of_official_jumps() {
    // Blocks away and up, the angle, and the speed ahead and up that was seen: that of
    // two ticks together, so the second is slower by the gravity of one.
    for (far, high, angle, ahead, up) in [
        (2.0, 2.0, 75.0, 0.3238, 1.1286),
        (3.0, 5.0, 80.0, 0.3225, 1.7489),
        (4.0, 2.0, 80.0, 0.3193, 1.7309),
        (5.0, 4.0, 65.0, 0.7535, 1.5359),
        (5.0, 3.0, 75.0, 0.469, 1.6703),
    ] {
        let [x, y, z] = launch([far, high, 0.0], angle).expect("a jump");
        assert!(
            (x * 2.0 - ahead).abs() < 1.0e-3,
            "{far} {high} {angle}: {x}"
        );
        assert!(
            (y * 2.0 - GRAVITY - up).abs() < 1.0e-3,
            "{far} {high} {angle}: {y}"
        );
        assert_eq!(z, 0.0);
    }
    assert_eq!(launch([1.0, 5.0, 0.0], 65.0), None);
}

/// Puts a pillar on the ground.
fn pillar(game: &mut Game, (x, z): (i32, i32), high: i32) {
    let stone = game
        .source
        .tables
        .state("minecraft:stone")
        .expect("stone")
        .id;
    for up in 0..high {
        game.set_block((x, FEET as i32 + up, z), stone);
    }
}

#[test]
fn it_jumps_to_what_it_cannot_walk_to() {
    let (mut game, dir, mut animal) = with_one(AnimalKind::Goat);
    (animal.position, animal.on_ground) = ([24.5, FEET, 24.5], true);
    let walker = animal.traveller(0.0, Aim::Exactly).walker;
    let from = animal.position;
    let places = |game: &mut Game| {
        game.tick += 1;
        game.out_of_reach(from, walker, RANGE, PLACES)
    };
    assert_eq!(places(&mut game), [[0.0; 3]; 0], "flat ground");
    pillar(&mut game, (26, 26), 1);
    assert_eq!(places(&mut game), [[0.0; 3]; 0], "one step up");
    pillar(&mut game, (20, 24), 3);
    let top = [20.5, FEET + 3.0, 24.5];
    assert_eq!(places(&mut game), [top]);
    // And so it does, in one of a few tries.
    let mut goat = animal.goat.take().expect("a goat");
    let found = (0..40).any(|_| {
        game.tick += 1;
        game.look_for_a_jump(&mut goat, &animal).is_some()
    });
    assert!(found);
    animal.goat = Some(goat);
    let mut highest = f64::MIN;
    for _ in 0..90 {
        game.goat_errand(&mut animal, false);
        game.step_animal_physics(&mut animal, [0.0; 2]);
        highest = highest.max(animal.position[1]);
        let goat = animal.goat.as_ref().expect("a goat");
        if goat.jumps_in > 600 - 50 {
            break;
        }
    }
    assert_eq!(animal.position[1], top[1], "{:?}", animal.position);
    assert!(highest > top[1] + 0.3, "{highest}");
    end(game, dir);
}

#[test]
fn it_stops_at_a_pillar_with_its_whole_body() {
    // Four official goats that flew against pillars were held 0.45 blocks from them, and
    // fell to the ground there unhurt.
    let (mut game, dir, mut animal) = with_one(AnimalKind::Goat);
    (animal.position, animal.on_ground) = ([24.5, FEET, 24.5], true);
    pillar(&mut game, (26, 24), 4);
    animal.goat.as_mut().expect("a goat").act = Act::Jumps(Vault {
        velocity: [0.2, 0.5, 0.0],
        face: [26.5, FEET, 24.5],
        waits: 0,
        flies: 0,
    });
    for _ in 0..40 {
        game.goat_errand(&mut animal, false);
        game.step_animal_physics(&mut animal, [0.0; 2]);
    }
    assert_eq!(animal.position[1], FEET);
    assert!(
        (animal.position[0] - 25.55).abs() < 1.0e-6,
        "{:?}",
        animal.position
    );
    end(game, dir);
}
