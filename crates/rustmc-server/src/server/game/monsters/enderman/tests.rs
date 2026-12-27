//! Gazes, anger, teleports and what those who see an enderman are told.
//!
//! Sources: docs/provenance/endermen.md.

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::super::harm::{Hazard, Source};
use super::super::packets::monster_metadata_packet;
use super::super::{Difficulty, MonsterTypeIds};
use super::*;
use crate::server::game::harm::Striker;
use crate::server::game::mobs::Foe;

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;
const PLAYER: ConnectionId = 1;

/// A stone floor of seven by seven chunks at night, and an enderman in its middle.
fn with_enderman() -> (Game, std::path::PathBuf, i32) {
    let chunks: Vec<_> = (0..7).flat_map(|x| (0..7).map(move |z| (x, z))).collect();
    let (mut game, dir) = test_game(&chunks);
    fill_floor(&mut game, GROUND, 0..112, 0..112);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    game.day_time = 18_000;
    let at = [56.5, FEET, 56.5];
    let id = game.spawn_monster(MonsterKind::Enderman, at).expect("one");
    (game, dir, id)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_gaze_may_miss_the_eyes_by_less_the_farther_away_they_are() {
    for away in [3.0, 10.0, 60.0] {
        let most = (1.0 - GAZE / away).acos();
        let turned = |angle: f64| [angle.sin(), 0.0, angle.cos()];
        let hits = |angle| gazes_at([0.0; 3], turned(angle), [0.0, 0.0, away]);
        assert!(hits(0.0) && hits(most * 0.99), "{away}");
        assert!(!hits(most * 1.01) && !hits(std::f64::consts::PI), "{away}");
    }
}

#[test]
fn projectiles_never_hurt_it() {
    let (mut game, dir, id) = with_enderman();
    assert_eq!(game.dodges(id + 1), None);
    for _ in 0..20 {
        let before = game.monsters[&id].position;
        // From the middle of the floor there is a place in reach.
        game.monsters.get_mut(&id).expect("one").position = [56.5, FEET, 56.5];
        assert_eq!(game.dodges(id), Some(true));
        let mob = &game.monsters[&id];
        assert_ne!(mob.position, before);
        assert_eq!((mob.position[1], mob.health), (FEET, 40.0));
        for axis in [0, 2] {
            assert!((mob.position[axis] - 56.5).abs() <= REACH);
        }
    }
    end(game, dir);
}

#[test]
fn it_goes_nowhere_without_dry_ground_and_room() {
    let (mut game, dir, id) = with_enderman();
    let mut mob = game.monsters.remove(&id).expect("one");
    let state = |game: &Game, name| game.source.tables.state(name).expect("state").id;
    let (stone, water) = (
        state(&game, "minecraft:stone"),
        state(&game, "minecraft:water"),
    );
    // It has to be three blocks high.
    game.store.set_block(40, GROUND + 3, 40, stone);
    assert!(!game.teleport(&mut mob, [40.5, FEET + 1.0, 40.5]));
    game.store.set_block(41, GROUND + 4, 41, stone);
    assert!(game.teleport(&mut mob, [41.5, FEET + 1.0, 41.5]));
    game.store.set_block(42, GROUND + 1, 42, water);
    assert!(!game.teleport(&mut mob, [42.5, FEET + 5.0, 42.5]));
    // Nothing is known of the land beyond the floor.
    assert!(!game.teleport(&mut mob, [-9.5, FEET + 5.0, 42.5]));
    assert_eq!(mob.position, [41.5, FEET, 41.5]);
    end(game, dir);
}

#[test]
fn a_long_way_down_does_not_hurt_it() {
    let (mut game, dir, id) = with_enderman();
    let mob = game.monsters.get_mut(&id).expect("one");
    mob.position[1] = FEET + 40.0;
    mob.exposure = crate::server::game::harm::Exposure::of_mob(&BTreeMap::new(), FEET + 40.0);
    let mut mob = game.monsters.remove(&id).expect("one");
    assert!(game.teleport(&mut mob, [41.5, FEET + 39.0, 41.5]));
    let place = mob.position;
    game.monsters.insert(id, mob);
    game.harm_mobs(&[(id, place)]);
    assert_eq!(game.monsters[&id].health, 40.0);
    end(game, dir);
}

#[test]
fn harm_by_the_world_drives_it_away_and_blows_do_not() {
    let (mut game, dir, id) = with_enderman();
    let flees = |game: &mut Game, source| {
        (0..40).any(|_| {
            let mob = game.monsters.get_mut(&id).expect("one");
            (mob.position, mob.health) = ([56.5, FEET, 56.5], 40.0);
            mob.protection = Default::default();
            game.hurt_monster(id, 1.0, source);
            let mut mob = game.monsters.remove(&id).expect("one");
            game.flee_enderman(&mut mob);
            let is_away = mob.position != [56.5, FEET, 56.5];
            game.monsters.insert(id, mob);
            is_away
        })
    };
    let from = [55.5, FEET, 56.5];
    assert!(!flees(
        &mut game,
        Source::Creature(Striker::player(99, from))
    ));
    assert!(flees(&mut game, Source::World(Hazard::Drown)));
    end(game, dir);
}

#[test]
fn water_hurts_it() {
    let (mut game, dir, id) = with_enderman();
    let water = game
        .source
        .tables
        .state("minecraft:water")
        .expect("water")
        .id;
    game.store.set_block(56, GROUND + 1, 56, water);
    game.harm_mobs(&[(id, [56.5, FEET, 56.5])]);
    assert_eq!(game.monsters[&id].health, 40.0 - 1.0);
    end(game, dir);
}

#[test]
fn a_blow_makes_it_angry_until_the_player_is_gone() {
    let (mut game, dir, id) = with_enderman();
    let near = [(PLAYER, [60.5, FEET, 56.5])];
    let mut mob = game.monsters.remove(&id).expect("one");
    assert_eq!(game.mood_of(&mut mob, &near), None);
    mob.provoked_ticks = PROVOKED_TICKS - 1;
    let prey = game.mood_of(&mut mob, &near).expect("prey");
    assert_eq!((prey.player(), prey.distance), (Some(PLAYER), 4.0));
    assert_eq!(mob.call(false), Some("minecraft:entity.enderman.scream"));
    mob.provoked_ticks -= 1;
    assert!(game.mood_of(&mut mob, &near).is_some());
    let far = [(PLAYER, [56.5 + NOTICES_WITHIN + 1.0, FEET, 56.5])];
    assert!(game.mood_of(&mut mob, &far).is_some());
    // They left, died or turned Creative.
    assert_eq!(game.mood_of(&mut mob, &[]), None);
    assert_eq!(game.mood_of(&mut mob, &far), None);
    assert_eq!(mob.call(false), Some("minecraft:entity.enderman.ambient"));
    end(game, dir);
}

#[test]
fn a_target_far_away_is_followed_by_teleports() {
    let (mut game, dir, id) = with_enderman();
    let mut mob = game.monsters.remove(&id).expect("one");
    mob.position = [20.5, FEET, 56.5];
    mob.provoked_ticks = PROVOKED_TICKS - 1;
    let far = [(PLAYER, [60.5, FEET, 56.5])];
    for _ in 0..FAR_TICKS - 1 {
        game.mood_of(&mut mob, &far);
        mob.provoked_ticks = 1;
    }
    assert_eq!(mob.position, [20.5, FEET, 56.5]);
    // A try can fail, and the next comes in the next tick.
    let ways = (0..40).map(|_| {
        game.mood_of(&mut mob, &far);
        mob.position[0] - 20.5
    });
    let way = ways
        .into_iter()
        .find(|way| *way != 0.0)
        .expect("a teleport");
    assert!((way - STRIDE).abs() <= SPREAD / 2.0 + 0.1, "{way}");
    end(game, dir);
}

#[test]
fn daylight_drives_an_old_one_away() {
    let (mut game, dir, id) = with_enderman();
    let mut mob = game.monsters.remove(&id).expect("one");
    let flees = |game: &mut Game, mob: &mut Monster| {
        let before = mob.position;
        (0..2_000).any(|_| {
            game.flee_enderman(mob);
            mob.position != before
        })
    };
    mob.ender.as_mut().expect("ender").age = DAY_PATIENCE;
    assert!(!flees(&mut game, &mut mob), "at night");
    game.day_time = 6_000;
    assert!(flees(&mut game, &mut mob));
    mob.ender.as_mut().expect("ender").age = DAY_PATIENCE - 1;
    assert!(!flees(&mut game, &mut mob), "a new one");
    end(game, dir);
}

#[test]
fn clients_are_told_of_gaze_anger_and_block() {
    let mut mob = Monster::new_for_test(MonsterKind::Enderman, 1, [0.0; 3]);
    let health = [0x09, 0x03, 0x42, 0x20, 0x00, 0x00];
    let told = |mob: &Monster| monster_metadata_packet(mob).body[1..].to_vec();
    assert_eq!(told(&mob), [&health[..], &[0xff]].concat());
    let ender = mob.ender.as_mut().expect("ender");
    assert!(ender.show(true, false) && ender.show(true, true) && !ender.show(true, true));
    ender.changed = false;
    let both = [0x11, 0x08, 0x01, 0x12, 0x08, 0x01, 0xff];
    assert_eq!(told(&mob), [&health[..], &both].concat());
    mob.ender.as_mut().expect("ender").show(false, false);
    let calm = [0x11, 0x08, 0x00, 0x12, 0x08, 0x00, 0x10, 0x0f, 0x00, 0xff];
    assert_eq!(told(&mob), [&health[..], &calm].concat());
}

#[test]
fn it_hunts_endermites_and_they_bite_back() {
    let (mut game, dir, id) = with_enderman();
    let far = [56.5 + 12.0, FEET, 56.5];
    let mite = game.spawn_monster(MonsterKind::Endermite, far);
    let mite = mite.expect("an endermite");
    let mut mob = game.monsters.remove(&id).expect("one");
    let mites = game.endermites();
    assert_eq!(mites.len(), 1);
    let noticed = (0..200).find(|_| {
        game.notice_mites(&mut mob, &mites);
        game.biter_of(&mut mob).is_some()
    });
    assert!(noticed.is_some());
    assert_eq!(mob.call(false), Some("minecraft:entity.enderman.scream"));
    game.monsters.insert(id, mob);
    let who = game.monsters[&id].beast();
    let striker = Striker::mob(id, [56.5, FEET, 56.5]);
    let calm = game.monsters.remove(&mite).map(|mut mob| {
        let is_calm = game.biter_of(&mut mob).is_none();
        game.monsters.insert(mite, mob);
        is_calm
    });
    assert_eq!(calm, Some(true));
    assert!(game.strike_foe(Foe::Monster(mite), 1.0, (striker, who), 0.4));
    let mut mob = game.monsters.remove(&mite).expect("an endermite");
    let prey = game.biter_of(&mut mob).expect("the enderman");
    assert_eq!(prey.id, Foe::Monster(id));
    // One that is gone is forgotten.
    let mut mob = game.monsters.remove(&id).expect("one");
    assert!(game.biter_of(&mut mob).is_none());
    assert!(game.endermites().is_empty());
    end(game, dir);
}
