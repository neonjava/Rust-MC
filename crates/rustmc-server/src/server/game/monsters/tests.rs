//! What monsters leave, whom they hunt and how long they stay sheared.
//!
//! Why: rare items and experience are the reward of a fight; a trap that kills
//! without a player must not give them.
//! Sources: docs/provenance/animals-and-monsters.md, minecraft.wiki `Drops`.

use super::super::falling::tests::test_game;
use super::super::fluids::tests::fill_floor;
use super::super::harm::Hazard;
use super::*;
use crate::loot::LootTables;
use crate::server::items::ItemTable;

const ZOMBIE: &str = r#"{"pools":[
    {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:sand"}]},
    {"rolls":1,"condition":{"type":"minecraft:killed_by_player"},
     "entries":[{"type":"minecraft:item","name":"minecraft:gravel"}]}]}"#;

/// The items and whether there is experience after a zombie died, `wait`
/// ticks after a player's blow if there was one.
fn after_death(wait: Option<u32>) -> (Vec<String>, bool) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.difficulty = Difficulty::Easy;
    game.items = ItemTable::from_pairs(&[("minecraft:sand", 64), ("minecraft:gravel", 64)]);
    game.monster_types = MonsterTypeIds::all_for_test();
    game.xp_orb_entity_type = Some(2);
    game.loot = Some(LootTables::from_json("minecraft:zombie", ZOMBIE).expect("table"));
    let at = [8.5, 70.0, 8.5];
    let id = game.spawn_monster(MonsterKind::Zombie, at).expect("zombie");
    if let Some(wait) = wait {
        assert!(game.strike_monster(id, 1.0, Striker::player(99, at), PUNCH, true));
        let mob = game.monsters.get_mut(&id).expect("zombie");
        mob.provoked_ticks -= wait;
        mob.protection = Protection::default();
    }
    let killed = game.hurt_monster(id, 100.0, Source::World(Hazard::Fall));
    assert_eq!(killed, Some(true));
    let mut items: Vec<_> = game
        .drops
        .values()
        .map(|drop| drop.item.stack.item().to_owned())
        .collect();
    items.sort();
    let has_xp = !game.xp_orbs.is_empty();
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
    (items, has_xp)
}

#[test]
fn a_fall_soon_after_a_blow_is_the_players_kill() {
    let both = vec!["minecraft:gravel".to_owned(), "minecraft:sand".to_owned()];
    let plain = vec!["minecraft:sand".to_owned()];
    assert_eq!(after_death(None), (plain.clone(), false));
    assert_eq!(after_death(Some(REMEMBERED_TICKS - 1)), (both, true));
    assert_eq!(after_death(Some(REMEMBERED_TICKS)), (plain, false));
}

#[test]
fn a_bogged_gives_its_mushrooms_once_also_after_a_restart() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.difficulty = Difficulty::Easy;
    game.monster_types = MonsterTypeIds::all_for_test();
    let mushrooms = ["minecraft:brown_mushroom", "minecraft:red_mushroom"];
    game.items = ItemTable::from_pairs(&mushrooms.map(|item| (item, 64)));
    let at = [8.5, 70.0, 8.5];
    let stray = game.spawn_monster(MonsterKind::Stray, at).expect("stray");
    let bogged = game.spawn_monster(MonsterKind::Bogged, at).expect("bogged");
    assert!(!game.shear(stray) && !game.shear(999));
    assert!(game.shear(bogged) && !game.shear(bogged));
    assert_eq!(game.drops.len(), 2);
    let saved = game.monsters.remove(&bogged).expect("bogged").saved();
    let again = game.add_monster(MonsterKind::Bogged, saved, None);
    assert!(!game.shear(again.expect("bogged")));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn by_day_a_drowned_hunts_only_who_is_in_water() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    let water = game.source.tables.state("minecraft:water").expect("water");
    game.store.set_block(4, 70, 4, water.id);
    let dry = [(1, [8.5, 70.0, 4.5])];
    let wet = [(1, [4.5, 70.0, 4.5])];
    // Whether it finds somebody within ten seconds.
    let mut hunts = |kind, players: &[_], night| {
        let mut mob = Monster::new_for_test(kind, 1, [6.5, 70.0, 6.5]);
        (0..200).any(|_| game.prey_of(&mut mob, players, night).is_some())
    };
    assert!(!hunts(MonsterKind::Drowned, &dry, false));
    assert!(hunts(MonsterKind::Drowned, &wet, false));
    assert!(hunts(MonsterKind::Drowned, &dry, true));
    assert!(hunts(MonsterKind::Zombie, &dry, false));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_monster_that_dies_in_the_air_falls() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.monster_types = MonsterTypeIds::all_for_test();
    let id = game.spawn_monster(MonsterKind::Zombie, [8.5, 80.0, 8.5]);
    let id = id.expect("zombie");
    game.hurt_monster(id, 100.0, Source::World(Hazard::Fall));
    let mut dead = game.monsters.remove(&id).expect("the zombie");
    for _ in 0..10 {
        game.throw_dead_monster(&mut dead);
    }
    let fallen = 80.0 - dead.position[1];
    assert!((3.0..5.0).contains(&fallen), "{fallen}");
    drop(game);
    std::fs::remove_dir_all(dir).expect("the folder goes");
}

#[test]
fn a_creeper_swells_near_somebody_and_shrinks_when_they_leave() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    let mut creeper = Monster::new_for_test(MonsterKind::Creeper, 1, [8.5, 70.0, 8.5]);
    assert!(!game.swell(&mut creeper, Some(3.1)) && !creeper.swelling);
    assert!(!game.swell(&mut creeper, Some(2.9)) && creeper.swelling);
    // Once it began, it goes on until they are 7 blocks away.
    assert!(!game.swell(&mut creeper, Some(6.9)) && creeper.swelling);
    assert!(!game.swell(&mut creeper, Some(7.1)) && !creeper.swelling);
    assert!(!game.swell(&mut creeper, None) && creeper.fuse_ticks == 0);
    let fuse = (1..=40).find(|_| game.swell(&mut creeper, Some(2.0)));
    assert_eq!(fuse, Some(CREEPER_FUSE_TICKS));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_blow_moves_a_tough_zombie_less_and_hushes_it() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.difficulty = Difficulty::Easy;
    game.monster_types = MonsterTypeIds::all_for_test();
    let at = [8.5, 70.0, 8.5];
    let mut flies = |toughness: f64| {
        let id = game.spawn_monster(MonsterKind::Zombie, at).expect("zombie");
        let mob = game.monsters.get_mut(&id).expect("zombie");
        assert!((0.0..=0.05).contains(&mob.toughness), "as new ones have");
        (mob.toughness, mob.on_ground) = (toughness, false);
        assert!(game.strike_monster(id, 1.0, Striker::player(99, [7.5, 70.0, 8.5]), PUNCH, true));
        let mut mob = game.monsters.remove(&id).expect("zombie");
        let calls = (0..SILENCE).any(|_| mob.mind.voice.calls(SILENCE, &mut game.random));
        assert!(!calls, "it is silent for a while");
        mob.velocity[0]
    };
    let (soft, tough, hard) = (flies(0.0), flies(0.05), flies(1.0));
    assert!(soft > 0.3 && hard == 0.0);
    assert!((tough - soft * 0.95).abs() < 1e-9);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_push_is_told_at_once() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.monster_types = MonsterTypeIds::all_for_test();
    game.difficulty = Difficulty::Easy;
    let at = [8.5, 70.0, 8.5];
    let [pushed, other] = [0, 1].map(|_| game.spawn_monster(MonsterKind::Husk, at).expect("husk"));
    game.shove(&[(pushed, [0.05, -0.02]), (999, [1.0; 2])]);
    let mob = &game.monsters[&pushed];
    assert!(mob.mind.jolted && mob.velocity == [0.05, 0.0, -0.02]);
    assert!(!game.monsters[&other].mind.jolted);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_charged_creeper_blows_a_larger_hole() {
    let hole = |charge: bool| {
        let (mut game, dir) = test_game(&[(0, 0)]);
        game.monster_types = MonsterTypeIds::all_for_test();
        fill_floor(&mut game, 69, 0..16, 0..16);
        let at = [8.5, 70.0, 8.5];
        let id = game.spawn_monster(MonsterKind::Creeper, at).expect("one");
        let mut creeper = game.monsters.remove(&id).expect("one");
        creeper.is_charged = charge;
        game.detonate_creeper(&creeper);
        let air = game.source.tables.air_state();
        let is_gone = |&(x, z): &(i32, i32)| game.store.block(x, 69, z) == Some(air);
        let floor = (0..16).flat_map(|x| (0..16).map(move |z| (x, z)));
        let gone = floor.filter(is_gone).count();
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
        gone
    };
    let (plain, charged) = (hole(false), hole(true));
    assert!(plain > 0 && charged > plain * 2, "{plain} {charged}");
}
