//! What witches throw and drink.
//!
//! Sources: docs/provenance/witches.md.

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::packets::monster_metadata_packet;
use super::super::{Difficulty, MonsterTypeIds};
use super::*;

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;

fn with_witch() -> (Game, std::path::PathBuf, Monster) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, GROUND, 0..16, 0..16);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    let at = [8.5, FEET, 8.5];
    let id = game.spawn_monster(MonsterKind::Witch, at).expect("one");
    let mob = game.monsters.remove(&id).expect("one");
    (game, dir, mob)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Sips until she emptied one bottle; which one, and after how many ticks.
fn emptied(game: &mut Game, mob: &mut Monster) -> (Potion, u32) {
    let drinks = |mob: &Monster| mob.witch.as_ref().and_then(Witch::drinks);
    let mut potion = None;
    for _ in 0..2_000 {
        game.sip(mob);
        potion = drinks(mob);
        if potion.is_some() {
            break;
        }
    }
    let mut ticks = 0;
    while drinks(mob).is_some() {
        game.sip(mob);
        ticks += 1;
    }
    (potion.expect("a bottle"), ticks)
}

#[test]
fn the_bottle_goes_by_distance_health_and_effects() {
    let mut random = RandomSource::from_world_seed(7);
    let plain = Target {
        away: 5.0,
        health: 20.0,
        is_slow: false,
        is_poisoned: false,
        is_weak: false,
    };
    let mut bottle = |target: Target| target.bottle(&mut random);
    let far = Target { away: 8.0, ..plain };
    assert_eq!(bottle(far), Potion::Slowness);
    assert_eq!(bottle(Target { away: 7.9, ..plain }), Potion::Poison);
    assert_eq!(
        bottle(Target {
            is_slow: true,
            ..far
        }),
        Potion::Poison
    );
    assert_eq!(
        bottle(Target {
            health: 7.9,
            ..plain
        }),
        Potion::Harming
    );
    let poisoned = Target {
        is_poisoned: true,
        ..plain
    };
    assert_eq!(bottle(poisoned), Potion::Harming);
    let near = Target {
        away: 3.0,
        ..poisoned
    };
    let mut weakened = |target| {
        let is_weakness = |_: &u32| bottle(target) == Potion::Weakness;
        (0..1_000).filter(is_weakness).count()
    };
    assert!((200..300).contains(&weakened(near)));
    assert_eq!(
        weakened(Target {
            is_weak: true,
            ..near
        }),
        0
    );
}

#[test]
fn bottles_leave_slower_towards_those_close_by() {
    let mut random = RandomSource::from_world_seed(7);
    let mut speed = |x: f64| {
        let all = (0..500).map(|_| {
            let way = thrown([x, 0.52, 0.0], &mut random);
            way.iter().map(|part| part * part).sum::<f64>().sqrt()
        });
        all.sum::<f64>() / 500.0
    };
    assert!((speed(1.9) - 0.45).abs() < 0.01);
    assert!((speed(2.1) - 0.75).abs() < 0.01);
}

#[test]
fn a_wounded_witch_heals_herself_standing_still() {
    let (mut game, dir, mut mob) = with_witch();
    mob.health = 20.0;
    assert_eq!(emptied(&mut game, &mut mob), (Potion::Healing, DRINKS));
    assert_eq!(mob.health, 24.0);
    assert_eq!(emptied(&mut game, &mut mob), (Potion::Healing, DRINKS));
    assert_eq!(mob.health, 26.0);
    let witch = mob.witch.as_mut().expect("witch");
    assert_eq!(witch.haste(), 1.0);
    witch.drinks = Some((Potion::Healing, 1));
    assert_eq!(witch.haste(), 0.0);
    end(game, dir);
}

#[test]
fn water_and_fire_make_her_drink_against_them() {
    let (mut game, dir, mut mob) = with_witch();
    let water = game.source.tables.state("minecraft:water");
    let water = water.expect("water").id;
    for y in 1..=2 {
        game.store.set_block(8, GROUND + y, 8, water);
    }
    assert!(mob.kind.frailty().drowns);
    assert_eq!(emptied(&mut game, &mut mob).0, Potion::WaterBreathing);
    assert!(mob.witch.as_ref().is_some_and(Witch::breathes_under_water));
    let witch = mob.witch.as_mut().expect("witch");
    witch.stands_fire = 10;
    assert_eq!(witch.resists(4.0, Hazard::Lava), 0.0);
    assert_eq!(witch.resists(4.0, Hazard::Fall), 4.0);
    witch.stands_fire = 0;
    assert_eq!(witch.resists(4.0, Hazard::Lava), 4.0);
    end(game, dir);
}

#[test]
fn a_healthy_witch_with_nobody_around_does_not_drink() {
    let (mut game, dir, mut mob) = with_witch();
    for _ in 0..500 {
        game.sip(&mut mob);
    }
    assert!(
        mob.witch
            .as_ref()
            .is_some_and(|witch| witch.drinks().is_none())
    );
    end(game, dir);
}

#[test]
fn clients_are_told_when_she_drinks() {
    let mut mob = Monster::new_for_test(MonsterKind::Witch, 1, [0.0; 3]);
    let health = [0x09, 0x03, 0x41, 0xd0, 0x00, 0x00];
    let told = |mob: &Monster| monster_metadata_packet(mob).body[1..].to_vec();
    assert_eq!(told(&mob), [&health[..], &[0xff]].concat());
    mob.witch.as_mut().expect("witch").drinks = Some((Potion::Healing, 3));
    let drinks = [0x11, 0x08, 0x01, 0xff];
    assert_eq!(told(&mob), [&health[..], &drinks].concat());
}
