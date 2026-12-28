//! Which blocks monsters appear on, and how many appear.
//!
//! Sources: docs/provenance/natural-spawning.md.

use serde_json::json;

use super::super::super::falling::tests::test_game;
use super::super::super::fluids::tests::fill_floor;
use super::super::MonsterKind;
use super::super::{Difficulty, MonsterTypeIds};
use super::lists::SpawnLists;
use super::place::Spot;
use super::*;
use crate::server::game::movement::room::Room;
use crate::vanilla::feature::BlockTags;
use crate::vanilla::random::RandomSource;

fn biome(monsters: serde_json::Value) -> serde_json::Value {
    json!({"attributes": {"minecraft:gameplay/natural_mob_spawns": {
        "argument": {"spawns_by_category": {"monster": monsters}}}}})
}

#[test]
fn kinds_come_by_weight_and_unknown_ones_keep_their_share() {
    let lists = SpawnLists::everywhere(
        0..1,
        &biome(json!([
            {"type": "minecraft:zombie", "weight": 30, "count": 4},
            {"type": "minecraft:not_there", "weight": 60, "count": 1},
            {"type": "minecraft:husk", "weight": 10,
             "count": {"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 3}},
        ])),
    );
    let mut random = RandomSource::from_world_seed(7);
    let mut seen = [0; 3];
    for _ in 0..10_000 {
        match lists.draw(Category::Monsters, 0, &mut random) {
            Some((Some(Newcomer::Monster(MonsterKind::Zombie)), 4)) => seen[0] += 1,
            Some((None, 1)) => seen[1] += 1,
            Some((Some(Newcomer::Monster(MonsterKind::Husk)), 2 | 3)) => seen[2] += 1,
            other => panic!("{other:?}"),
        }
    }
    for (seen, wanted) in seen.into_iter().zip([3_000_i32, 6_000, 1_000]) {
        assert!((seen - wanted).abs() < 200, "{seen} instead of {wanted}");
    }
    let has = |kind| lists.has(0, Newcomer::Monster(kind));
    assert!(has(MonsterKind::Husk) && !has(MonsterKind::Stray));
    assert_eq!(lists.draw(Category::Monsters, 1, &mut random), None);
    assert_eq!(lists.draw(Category::Animals, 0, &mut random), None);
}

#[test]
fn the_limit_counts_every_chunk_once() {
    let square = SQUARE as usize;
    assert_eq!(chunks_around(&[(0, 0)]), square);
    assert_eq!(chunks_around(&[(0, 0), (0, 0), (100, 0)]), 2 * square);
    assert_eq!(chunks_around(&[(0, 0), (1, 0)]), square + SIDE as usize);
}

#[test]
fn every_chunk_of_a_square_gets_its_turn() {
    let mut turns: Vec<_> = square((5, -7)).collect();
    turns.sort_unstable();
    turns.dedup();
    assert_eq!(turns.len(), SQUARE as usize);
    assert!(turns.contains(&(5 - CHUNKS_AWAY, -7 + CHUNKS_AWAY)));
}

#[test]
fn nothing_appears_near_players_or_the_spawn() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.spawn = [200.0, 70.0, 0.0];
    let players = [[0.5, 70.0, 0.5]];
    let is_right = |x| game.is_right_distance((x, 70, 0), &players);
    assert!(!is_right(24) && is_right(25));
    assert!(is_right(127) && !is_right(128));
    game.spawn = [100.0, 70.0, 0.0];
    assert!(!game.is_right_distance((110, 70, 0), &players));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn groups_of_at_most_four_stand_on_the_ground_at_night() {
    const GROUND: i32 = 70;
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, GROUND, 0..16, 0..16);
    game.spawn = [500.0, 70.0, 0.0];
    game.difficulty = Difficulty::Normal;
    game.monster_types = MonsterTypeIds::all_for_test();
    let monsters = json!([{"type": "minecraft:zombie", "weight": 1, "count": 4}]);
    game.spawn_lists = Some(SpawnLists::everywhere(0..1_000, &biome(monsters)));
    // Under the open sky, and 40 blocks from a player.
    let player = [[8.5, f64::from(GROUND) + 41.0, 8.5]];
    let tries = |game: &mut Game, time| {
        game.day_time = time;
        let mut most = 0;
        for _ in 0..500 {
            let starts = game.starts((0, 0), &[(0, 0)], TURNS);
            for (chunk, start) in starts {
                assert_eq!(chunk, (0, 0));
                most = most.max(game.spawn_from(Category::Monsters, start, &player));
            }
        }
        most
    };
    assert_eq!(tries(&mut game, 6_000), 0, "by day");
    let most = tries(&mut game, 18_000);
    assert!((1..=MOST_AT_ONCE).contains(&most), "{most} at once");
    for mob in game.monsters.values() {
        assert_eq!(mob.position[1], f64::from(GROUND + 1));
        assert!(mob.position[0].fract() == 0.5 && mob.position[2].fract() == 0.5);
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// `RUSTMC_SPAWN_SPOTS` names a file with the names of the blocks `judged` on the
/// official server, and those monsters appeared on (`floor`) and in (`inside`).
#[test]
#[ignore = "needs RUSTMC_VANILLA_DATA and RUSTMC_SPAWN_SPOTS, measured on the official server"]
fn every_block_is_what_the_official_server_makes_of_it() {
    let path = |name: &str| std::path::PathBuf::from(std::env::var(name).expect(name));
    let read = |path: &std::path::Path| -> serde_json::Value {
        let text = std::fs::read_to_string(path).expect("file");
        serde_json::from_str(&text).expect("json")
    };
    let data = path("RUSTMC_VANILLA_DATA");
    let tags = BlockTags::load(&data).expect("tags");
    let blocks = read(&data.join("reports/blocks.json"));
    let official = read(&path("RUSTMC_SPAWN_SPOTS"));
    let names = |key: &str| -> Vec<&str> {
        let list = official[key].as_array().expect("list");
        list.iter().filter_map(serde_json::Value::as_str).collect()
    };
    let (floors, insides) = (names("floor"), names("inside"));
    let mut shapes = crate::server::game::movement::WallShapes::of_mobs();
    let mut wrong = Vec::new();
    for (index, name) in names("judged").into_iter().enumerate() {
        let states = blocks[name]["states"].as_array().expect("states");
        let state = states.iter().find(|state| state["default"] == true);
        let properties = state.and_then(|state| state["properties"].as_object());
        let list: Vec<String> = properties
            .into_iter()
            .flatten()
            .map(|(key, value)| format!("{key}={}", value.as_str().unwrap_or_default()))
            .collect();
        let key = if list.is_empty() {
            name.to_owned()
        } else {
            format!("{name}[{}]", list.join(","))
        };
        let spot = Spot::of(&key, &tags);
        if spot.carries != floors.contains(&name) {
            wrong.push(format!("floor {}: {key}", spot.carries));
        }
        let is_wet = key.contains("waterlogged=true")
            || ["kelp", "seagrass"]
                .iter()
                .any(|plant| name.contains(plant));
        let body = Room::of_body([0.5, 0.0, 0.5], 0.3, 1.95);
        let is_free = !shapes
            .of(index as u32, &key, &tags)
            .iter()
            .any(|cuboid| Room::of_block([0; 3], cuboid).overlaps(&body));
        if (spot.is_open && is_free && !is_wet) != insides.contains(&name) {
            wrong.push(format!("inside {} {is_free}: {key}", spot.is_open));
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
