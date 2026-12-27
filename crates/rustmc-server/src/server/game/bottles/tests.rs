//! The flight of a bottle and what its splash does, against the official numbers.
//!
//! Sources: docs/provenance/witches.md.

use super::super::Difficulty;
use super::super::falling::tests::test_game;
use super::super::fluids::tests::fill_floor;
use super::super::harm::Protection;
use super::super::monsters::{MonsterKind, MonsterTypeIds};
use super::*;

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;
const NOBODY: Thrower = Thrower {
    entity_id: 9_999,
    who: Beast {
        kind: "minecraft:witch",
        uuid: [0; 16],
    },
};

fn on_stone() -> (Game, std::path::PathBuf) {
    let chunks: Vec<_> = (0..3).flat_map(|x| (0..3).map(move |z| (x, z))).collect();
    let (mut game, dir) = test_game(&chunks);
    fill_floor(&mut game, GROUND, 0..48, 0..48);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    (game, dir)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

fn bottle(potion: Potion, thrower: Thrower, position: [f64; 3], velocity: [f64; 3]) -> Bottle {
    Bottle {
        entity_id: 10_000,
        uuid: [0; 16],
        position,
        velocity,
        potion,
        thrower,
        left_thrower: false,
        flown: 0,
        waits: false,
    }
}

#[test]
fn a_splash_gets_weaker_with_the_gap_between_the_bodies() {
    // How long poison of 900 ticks lasted for a player so far from the bottle.
    let official = [
        (0.0, 900),
        (0.5, 894),
        (0.8, 827),
        (1.0, 782),
        (2.0, 557),
        (3.0, 332),
        (4.0, 107),
        (4.2, 62),
        (4.5, 0),
    ];
    for (away, lasted) in official {
        let player = Room::of_body([away, 0.0, 0.0], 0.3, 1.8);
        let room = Room::of_body([0.0; 3], HALF_WIDTH, HEIGHT);
        let ticks = (share(&room, &player, 3) * 900.0 + 0.5) as i32;
        assert!((ticks - lasted).abs() <= 1, "{away}: {ticks}");
    }
}

#[test]
fn a_splash_reaches_less_far_up_and_down() {
    let room = Room::of_body([0.0; 3], HALF_WIDTH, HEIGHT);
    let gets = |feet: [f64; 3]| share(&room, &Room::of_body(feet, 0.3, 1.8), 1) > 0.0;
    assert!(gets([0.0, 2.2, 0.0]) && !gets([0.0, 2.3, 0.0]));
    assert!(gets([0.0, -3.7, 0.0]) && !gets([0.0, -3.9, 0.0]));
}

#[test]
fn a_bottle_flies_as_the_official_one() {
    let (mut game, dir) = on_stone();
    let start = [8.5, FEET + 10.0, 8.5];
    let mut flying = bottle(Potion::Poison, NOBODY, start, [0.5, 0.3, 0.0]);
    // Where one was after each tick, from where it started.
    let official = [(0.495, 0.247_5), (0.985_05, 0.443_03), (1.470_2, 0.587_09)];
    for (x, y) in official {
        assert!(!game.fly_bottle(&mut flying, &[]));
        assert!((flying.position[0] - start[0] - x).abs() < 1e-4);
        assert!((flying.position[1] - start[1] - y).abs() < 1e-4);
    }
    end(game, dir);
}

#[test]
fn a_bottle_breaks_on_the_ground_and_is_gone() {
    let (mut game, dir) = on_stone();
    let mut flying = bottle(
        Potion::Harming,
        NOBODY,
        [8.5, FEET + 0.3, 8.5],
        [0.0, -0.5, 0.0],
    );
    assert!(game.fly_bottle(&mut flying, &[]));
    assert!((flying.position[1] - FEET).abs() < 1e-6);
    end(game, dir);
}

#[test]
fn instant_potions_do_the_opposite_to_the_undead() {
    let (mut game, dir) = on_stone();
    // From a bottle that broke at the feet of one who had 8 health.
    let official = [
        (MonsterKind::Zombie, Potion::Harming, 12.0),
        (MonsterKind::Zombie, Potion::Healing, 2.0),
        (MonsterKind::Skeleton, Potion::Harming, 12.0),
        (MonsterKind::Spider, Potion::Harming, 2.0),
        (MonsterKind::Spider, Potion::Healing, 12.0),
        (MonsterKind::Witch, Potion::Harming, 7.1),
        (MonsterKind::Witch, Potion::Healing, 12.0),
    ];
    let at = [8.5, FEET, 8.5];
    for (kind, potion, health) in official {
        let id = game.spawn_monster(kind, at).expect("one");
        game.monsters.get_mut(&id).expect("one").health = 8.0;
        let bodies = game.arrow_victims();
        game.splash(&bottle(potion, NOBODY, at, [0.0; 3]), &bodies);
        let left = game.monsters.remove(&id).expect("one").health;
        assert!((left - health).abs() < 0.01, "{kind:?} {potion:?}: {left}");
    }
    end(game, dir);
}

#[test]
fn poison_hurts_mobs_every_25_ticks_but_not_to_death() {
    let (mut game, dir) = on_stone();
    let at = [8.5, FEET, 8.5];
    // The health of each after 100 ticks, from 3.
    let official = [
        (MonsterKind::Creeper, 1.0),
        (MonsterKind::Witch, 2.4),
        (MonsterKind::Husk, 3.0),
        (MonsterKind::CaveSpider, 3.0),
    ];
    for (kind, health) in official {
        let id = game.spawn_monster(kind, at).expect("one");
        game.monsters.get_mut(&id).expect("one").health = 3.0;
        let bodies = game.arrow_victims();
        game.splash(&bottle(Potion::Poison, NOBODY, at, [0.0; 3]), &bodies);
        for _ in 0..100 {
            game.harm_mobs(&[(id, at)]);
            // The time between two hurts is longer than it is safe after one.
            game.monsters.get_mut(&id).expect("one").protection = Protection::default();
        }
        let left = game.monsters.remove(&id).expect("one").health;
        assert!((left - health).abs() < 0.01, "{kind:?}: {left}");
    }
    end(game, dir);
}

#[test]
fn a_witch_is_safe_from_her_own_bottle() {
    let (mut game, dir) = on_stone();
    let at = [8.5, FEET, 8.5];
    let id = game.spawn_monster(MonsterKind::Witch, at).expect("one");
    let own = Thrower {
        entity_id: id,
        who: NOBODY.who,
    };
    let bodies = game.arrow_victims();
    game.splash(&bottle(Potion::Harming, own, at, [0.0; 3]), &bodies);
    assert_eq!(game.monsters[&id].health, 26.0);
    // It leaves her hand without breaking on her.
    let hand = [8.5, FEET + 1.52, 8.5];
    let mut flying = bottle(Potion::Harming, own, hand, [0.4, 0.2, 0.0]);
    assert!(!game.fly_bottle(&mut flying, &bodies));
    end(game, dir);
}

#[test]
fn harm_from_a_bottle_pushes_mobs_and_the_witch_away() {
    let (mut game, dir) = on_stone();
    let witch = game
        .spawn_monster(MonsterKind::Witch, [8.5, FEET, 8.5])
        .expect("one");
    let spider = game
        .spawn_monster(MonsterKind::Spider, [6.5, FEET, 8.5])
        .expect("one");
    for mob in game.monsters.values_mut() {
        mob.on_ground = true;
    }
    let own = Thrower {
        entity_id: witch,
        who: NOBODY.who,
    };
    let bodies = game.arrow_victims();
    let at = [7.5, FEET, 8.5];
    game.splash(&bottle(Potion::Poison, own, at, [0.0; 3]), &bodies);
    assert_eq!(game.monsters[&witch].velocity, [0.0; 3]);
    game.splash(&bottle(Potion::Harming, own, at, [0.0; 3]), &bodies);
    for (id, x) in [(witch, PUSH), (spider, -PUSH)] {
        let [vx, vy, _] = game.monsters[&id].velocity;
        assert!((vx - x).abs() < 1e-9 && vy > 0.3, "{vx} {vy}");
    }
    end(game, dir);
}
