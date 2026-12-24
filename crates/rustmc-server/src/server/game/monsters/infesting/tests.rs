//! Calling, hiding, broken blocks and the life of endermites.
//!
//! Sources: docs/provenance/silverfish.md.

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::{Difficulty, MonsterTypeIds};
use super::*;

const GROUND: i32 = 70;
const FEET: f64 = GROUND as f64 + 1.0;
const MIDDLE: Pos = (24, GROUND + 1, 24);

/// A stone floor of three by three chunks, and a silverfish in its middle.
fn with_silverfish() -> (Game, std::path::PathBuf, Monster) {
    let chunks: Vec<_> = (0..3).flat_map(|x| (0..3).map(move |z| (x, z))).collect();
    let (mut game, dir) = test_game(&chunks);
    fill_floor(&mut game, GROUND, 0..48, 0..48);
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    let at = [24.5, FEET, 24.5];
    let id = game.spawn_monster(MonsterKind::Silverfish, at);
    let mob = game.monsters.remove(&id.expect("one")).expect("one");
    (game, dir, mob)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

fn state(game: &Game, name: &str) -> u32 {
    game.source.tables.state(name).expect("state").id
}

fn beside(east: i32, up: i32, south: i32) -> Pos {
    (MIDDLE.0 + east, MIDDLE.1 + up, MIDDLE.2 + south)
}

fn put(game: &mut Game, (x, y, z): Pos, name: &str) {
    let state = state(game, name);
    game.store.set_block(x, y, z, state);
}

/// Which of the infested stones at `places` a call wakes.
fn woken(game: &mut Game, mob: &mut Monster, places: &[Pos]) -> Vec<bool> {
    for &at in places {
        put(game, at, "minecraft:infested_stone");
    }
    let id = 99;
    let from = mob.position;
    let vermin = mob.vermin.as_mut().expect("vermin");
    vermin.is_hurt_by(&Source::Creature { id, from });
    for _ in 0..CALLS_AFTER {
        game.call_others(mob);
    }
    let infested = state(game, "minecraft:infested_stone");
    places
        .iter()
        .map(|&(x, y, z)| game.store.block(x, y, z) != Some(infested))
        .collect()
}

#[test]
fn a_call_goes_ten_blocks_far_and_five_up() {
    let (mut game, dir, mut mob) = with_silverfish();
    let official = [
        ((10, 0, 0), true),
        ((11, 0, 0), false),
        ((-10, 0, 0), true),
        ((0, 0, -11), false),
        ((0, 5, 0), true),
        ((0, 6, 0), false),
        ((0, -5, 1), true),
        ((10, 5, 10), true),
    ];
    for ((east, up, south), wakes) in official {
        let at = beside(east, up, south);
        assert_eq!(woken(&mut game, &mut mob, &[at]), [wakes], "{at:?}");
        put(&mut game, at, "minecraft:air");
    }
    assert_eq!(game.monsters.len(), 5);
    end(game, dir);
}

#[test]
fn a_call_begins_nearby_and_may_end_after_each_block() {
    let (mut game, dir, mut mob) = with_silverfish();
    // The first of each pair always woke on the official server.
    let official = [
        ((3, 0, 0), (-3, 0, 0)),
        ((0, 0, 3), (0, 0, -3)),
        ((0, 3, 0), (0, -3, 0)),
        ((0, 0, 3), (3, 0, 0)),
        ((3, 0, 0), (0, 3, 0)),
        ((0, 0, 9), (1, 0, 0)),
        ((1, 0, 0), (0, 5, 0)),
        ((-1, 0, 0), (2, 0, 0)),
    ];
    let mut both = 0;
    for (first, second) in official.repeat(10) {
        let places = [first, second].map(|(east, up, south)| beside(east, up, south));
        let woken = woken(&mut game, &mut mob, &places);
        assert!(woken[0], "{first:?} before {second:?}");
        both += u32::from(woken[1]);
        put(&mut game, places[1], "minecraft:air");
    }
    // Half of the 80 in the long run.
    assert!((25..=55).contains(&both), "{both}");
    end(game, dir);
}

#[test]
fn only_somebody_and_magic_alarm_it() {
    let hurt = |kind, source| {
        let mut vermin = Vermin::of(kind, &BTreeMap::new()).expect("vermin");
        vermin.is_hurt_by(&source);
        vermin.calls_in > 0
    };
    let silverfish = MonsterKind::Silverfish;
    let creature = Source::Creature {
        id: 1,
        from: [0.0; 3],
    };
    assert!(hurt(silverfish, creature));
    assert!(hurt(silverfish, Source::World(Hazard::Magic)));
    for hazard in [Hazard::Fall, Hazard::Burning, Hazard::Cactus, Hazard::Drown] {
        assert!(!hurt(silverfish, Source::World(hazard)), "{hazard:?}");
    }
    assert!(!hurt(MonsterKind::Endermite, creature));
}

#[test]
fn without_mob_griefing_blocks_are_healed_and_nobody_hides() {
    let (mut game, dir, mut mob) = with_silverfish();
    game.game_rules.set(GameRule::MobGriefing, 0);
    let at = beside(2, 0, 0);
    assert_eq!(woken(&mut game, &mut mob, &[at]), [true]);
    let stone = state(&game, "minecraft:stone");
    assert_eq!(game.store.block(at.0, at.1, at.2), Some(stone));
    assert!(game.monsters.is_empty());
    assert!((0..1_000).all(|_| !game.hide(&mut mob)));
    end(game, dir);
}

#[test]
fn an_idle_one_goes_into_the_stone_below() {
    let (mut game, dir, mut mob) = with_silverfish();
    // One try in ten, on one of six sides: a sixtieth in each tick.
    let ticks = (0..5_000).position(|_| game.hide(&mut mob));
    assert!(ticks.is_some());
    let (x, y, z) = beside(0, -1, 0);
    let infested = state(&game, "minecraft:infested_stone");
    assert_eq!(game.store.block(x, y, z), Some(infested));
    // There is no other block beside it, and an infested one takes no second.
    assert!((0..5_000).all(|_| !game.hide(&mut mob)));
    end(game, dir);
}

#[test]
fn blocks_keep_what_they_look_like() {
    for host in HOSTS {
        let key = format!("minecraft:{host}");
        let inside = infested(&key).expect("a host");
        assert_eq!(inside, format!("minecraft:infested_{host}"));
        assert_eq!(freed(&inside), Some(key));
    }
    let lying = infested("minecraft:deepslate[axis=x]");
    assert_eq!(
        lying.as_deref(),
        Some("minecraft:infested_deepslate[axis=x]")
    );
    for other in [
        "smooth_stone",
        "andesite",
        "mossy_cobblestone",
        "infested_stone",
    ] {
        assert_eq!(infested(&format!("minecraft:{other}")), None, "{other}");
    }
    assert_eq!(freed("minecraft:stone"), None);
}

#[test]
fn one_comes_out_of_a_broken_block_but_not_with_silk_touch() {
    let (mut game, dir, _) = with_silverfish();
    let inside = state(&game, "minecraft:infested_stone");
    let stone = state(&game, "minecraft:stone");
    game.release_silverfish(MIDDLE, inside, true);
    game.release_silverfish(MIDDLE, stone, false);
    game.game_rules.set(GameRule::BlockDrops, 0);
    game.release_silverfish(MIDDLE, inside, false);
    assert!(game.monsters.is_empty());
    game.game_rules.set(GameRule::BlockDrops, 1);
    game.release_silverfish(MIDDLE, inside, false);
    let mob = game.monsters.values().next().expect("one");
    assert_eq!(mob.position, [24.5, FEET, 24.5]);
    assert!(mob.vermin.as_ref().is_some_and(|vermin| vermin.emerges));
    end(game, dir);
}

#[test]
fn endermites_live_for_two_minutes_unless_they_have_to_stay() {
    let mut tags = BTreeMap::from([(LIFETIME.to_owned(), Tag::Int(LIFE_TICKS - 2))]);
    let mut old = Vermin::of(MonsterKind::Endermite, &tags).expect("vermin");
    assert!(!old.grows_old());
    old.write(&mut tags);
    assert_eq!(tags.get(LIFETIME), Some(&Tag::Int(LIFE_TICKS - 1)));
    assert!(old.grows_old());
    let mut fish = Vermin::of(MonsterKind::Silverfish, &tags).expect("vermin");
    assert!(!fish.grows_old());
}

#[test]
fn it_takes_a_new_run_up_once_when_it_arrives() {
    let mut vermin = Vermin::default();
    assert!(!vermin.arrives(true, false));
    assert!(vermin.arrives(true, true));
    assert!(!vermin.arrives(true, true));
    assert!(!vermin.arrives(false, false));
    assert!(vermin.arrives(true, true));
}
