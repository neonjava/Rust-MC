//! What monsters leave, whom they hunt and how long they stay sheared.
//!
//! Why: rare items and experience are the reward of a fight; a trap that kills
//! without a player must not give them.
//! Sources: docs/provenance/animals-and-monsters.md, minecraft.wiki `Drops`.

use super::super::falling::tests::{add_player, test_game};
use super::super::fluids::tests::fill_floor;
use super::super::harm::Hazard;
use super::*;
use crate::loot::LootTables;
use crate::server::game::harm::EASY_DROP;
use crate::server::game::paths::Route;
use crate::server::items::ItemTable;
use crate::vanilla::random::RandomSource;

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

const FLOOR: i32 = 70;
const MIDNIGHT: u64 = 18_000;
const FEET: f64 = FLOOR as f64 + 1.0;
/// Where the player of the hunts below stands: in the middle of a block.
const PREY: [f64; 3] = [8.5, FEET, 8.5];

/// The places of a monster in so many ticks, one for each, that begins its hunt as far away as
/// `gap` along z, and the ticks in which it struck.
fn hunt(kind: MonsterKind, gap: f64, ticks: usize, seed: u64) -> (Vec<[f64; 3]>, Vec<usize>) {
    let (mut game, dir) = test_game(&[(0, 0), (0, 1)]);
    fill_floor(&mut game, FLOOR, 0..16, 0..32);
    game.monster_types = MonsterTypeIds::all_for_test();
    game.day_time = MIDNIGHT;
    game.random = RandomSource::from_world_seed(seed);
    let _told = add_player(&mut game, 1, PREY);
    let player = game.players.get_mut(&1).expect("player");
    (player.position, player.on_ground) = (PREY, true);
    let from = [PREY[0], FEET, PREY[2] + gap];
    let id = game.spawn_monster(kind, from).expect("a monster");
    let (mut places, mut strikes) = (Vec::new(), Vec::new());
    for tick in 0..ticks {
        game.tick += 1;
        let ready = game.monsters[&id].attack_cooldown;
        game.tick_monsters();
        // A silverfish may hide in a block before it notices anybody.
        let Some(mob) = game.monsters.get(&id) else {
            break;
        };
        if mob.attack_cooldown == MELEE_COOLDOWN_TICKS && ready != MELEE_COOLDOWN_TICKS {
            strikes.push(tick);
        }
        places.push(mob.position);
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
    (places, strikes)
}

#[test]
fn a_zombie_strikes_as_its_round_begins_and_walks_from_the_next_tick() {
    // Its first blow comes with the step that brings it near enough.
    let (places, strikes) = hunt(MonsterKind::Zombie, 5.0, 200, 1);
    let away = |tick: usize| places[tick][2] - PREY[2];
    let first = *strikes.first().expect("a blow");
    assert!(
        away(first) < 1.43 && away(first - 1) >= 1.43,
        "{}",
        away(first)
    );
    // Nothing pushes it here: it goes on to the middle of the player's block and stays.
    // Later it may stroll off for a while.
    let stops = (first + 1..200).find(|&tick| places[tick] == places[tick - 1]);
    let last = away(stops.expect("it stops"));
    assert!((0.0..0.45).contains(&last), "{last}");

    // Some stroll until they notice the player; here is one that stood.
    let stood = (0..20).find_map(|seed| {
        let (places, strikes) = hunt(MonsterKind::Zombie, 1.2, 60, seed);
        let struck = *strikes.first()?;
        (struck > 0 && places[struck] == places[struck - 1]).then_some((places, struck))
    });
    let (places, struck) = stood.expect("one that stands and strikes");
    assert!(places[struck + 1][2] < places[struck][2], "and goes");
}

#[test]
fn a_silverfish_that_is_near_enough_still_steps_in_once() {
    // It is in the next block, and nearer to the middle of the player's than it has to be.
    const NEAR: f64 = 0.52;
    let ends: Vec<_> = (0..20)
        .filter_map(|seed| {
            let (places, _) = hunt(MonsterKind::Silverfish, NEAR, 70, seed);
            places.get(69).map(|place| place[2] - PREY[2])
        })
        .collect();
    // Then it is in the player's block, and nothing pushes it out of there here.
    let stepped_in = ends
        .iter()
        .filter(|away| (0.3..0.5).contains(*away))
        .count();
    assert!(stepped_in > 10, "{ends:?}");
}

#[test]
fn the_legs_of_a_spider_push_on_in_a_leap() {
    // Not every one of them leaps on its way.
    let leap = (0..20).find_map(|seed| {
        let (places, _) = hunt(MonsterKind::CaveSpider, 9.0, 120, seed);
        let up = places.iter().position(|place| place[1] > FEET + 0.3)?;
        // From here on the player's block does not matter yet.
        (places[up][2] - PREY[2] > 2.0).then_some((places, up))
    });
    let (places, up) = leap.expect("a leap");
    let went = |ticks: usize| {
        let [from, to] = [places[up], places[up + ticks]];
        (from[0] - to[0]).hypot(from[2] - to[2])
    };
    // The official one: 0.285 blocks in the next tick, 0.797 in three and 1.447 in six.
    for (ticks, way) in [(1, 0.285), (3, 0.797), (6, 1.447)] {
        assert!(
            (went(ticks) - way).abs() < 0.015,
            "{ticks}: {}",
            went(ticks)
        );
    }
    // It pushes towards the north-west corner of its goal's block, not at the player.
    let aside = |tick: usize| {
        let [from, to] = [places[up + tick], places[up + tick + 1]];
        (from[0] - to[0]) / (from[2] - to[2])
    };
    assert!(aside(6) > aside(0) + 0.002, "{} {}", aside(0), aside(6));
}

#[test]
fn a_spider_does_not_get_more_patient_with_the_same_way() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, FLOOR, 0..16, 0..16);
    // It walks from a corner to the middle of a block, and somebody holds it where it is.
    let mob = Monster::new_for_test(MonsterKind::CaveSpider, 1, [7.97, FEET, 7.97]);
    let who = mob.traveller(mob.pace(true), EASY_DROP, (16.0, Aim::WHOLE_WAY));
    let mut route = None;
    let gave_up = (0..400).find(|tick| {
        game.tick += 1;
        if let Some(route) = route.as_mut().filter(|_| tick % 10 == 0) {
            Route::is_wanted_anew(route);
        }
        game.step_towards(&mut route, &who, PREY).is_stuck
    });
    // Its patience for 0.75 blocks, however often it looks for the way again.
    let gave_up = gave_up.expect("it gives up");
    assert!((140..=160).contains(&gave_up), "{gave_up}");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
