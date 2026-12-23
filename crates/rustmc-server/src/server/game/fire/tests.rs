//! Fires in a small world, without the official data, and one comparison with
//! lists that were measured on the official server.
//!
//! Why: fire is made of chances. These tests let many fires burn and check
//! what must always hold, such as that stone never keeps a fire.

use std::path::PathBuf;
use std::sync::Arc;

use super::blocks::{catches_from_lava, odds};
use super::*;
use crate::chunk_adapter::RegistryTables;
use crate::server::game::commands::WeatherKind;
use crate::server::game::fluids::tests::{make_game, set_named};
use crate::vanilla::feature::BlockTags;

const CHUNKS: [(i32, i32); 9] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (0, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];
/// High above the flat ground, so that nothing else is near.
const HEIGHT: i32 = 100;
/// Two of these are shorter than the time between two saves, after which
/// chunks that nobody sees are dropped.
const LONG: u64 = 2_500;

fn tables() -> Arc<RegistryTables> {
    let mut names: Vec<String> = [
        "netherrack",
        "oak_planks",
        "white_wool",
        "soul_sand",
        "soul_fire",
    ]
    .iter()
    .map(|name| format!("minecraft:{name}"))
    .collect();
    for age in 0..=OLDEST {
        for sides in 0..32 {
            let is = |bit: u32| sides >> bit & 1 == 1;
            names.push(format!(
                "{FIRE}[age={age},east={},north={},south={},up={},west={}]",
                is(0),
                is(1),
                is(2),
                is(3),
                is(4)
            ));
        }
    }
    let mut states = crate::server::world::flat::state_ids();
    for name in names {
        let id = states.len() as u32;
        states.entry(name).or_insert_with(|| id.into());
    }
    let biomes = crate::server::world::flat::biome_ids();
    let json = serde_json::json!({
        "version": crate::chunk_adapter::SUPPORTED_VERSION,
        "protocol": crate::chunk_adapter::SUPPORTED_PROTOCOL,
        "block_state_count": states.len(),
        "block_states": states,
        "biome_count": biomes.len(),
        "biomes": biomes,
    });
    Arc::new(RegistryTables::from_provisioned(&json.to_string()).expect("tables"))
}

fn world() -> (Game, PathBuf) {
    let tags = BlockTags::from_pairs(&[
        ("minecraft:planks", &["minecraft:oak_planks"]),
        (
            "minecraft:causes_suffocation",
            &[
                "minecraft:oak_planks",
                "minecraft:stone",
                "minecraft:netherrack",
            ],
        ),
        ("minecraft:infiniburn_overworld", &["minecraft:netherrack"]),
        ("minecraft:soul_fire_base_blocks", &["minecraft:soul_sand"]),
        (
            "minecraft:blocks_lava_fire_spread",
            &["minecraft:oak_planks", "minecraft:stone"],
        ),
    ]);
    let (mut game, dir) = make_game(tables(), tags, &CHUNKS);
    // Chunks that nobody sees stay only if something changed there.
    for (x, z) in CHUNKS {
        set_named(&mut game, (x * 16, HEIGHT + 50, z * 16), "minecraft:stone");
    }
    // Nobody is there, so fire has to live without a player.
    game.game_rules
        .set(GameRule::FireSpreadRadiusAroundPlayer, -1);
    (game, dir)
}

/// Puts `block` at the places with a new fire on each.
fn fires_on(game: &mut Game, block: &str) -> Vec<Pos> {
    let mut fires = Vec::new();
    for x in (-15..31).step_by(5) {
        for z in (-15..31).step_by(5) {
            set_named(game, (x, HEIGHT, z), block);
            let at = (x, HEIGHT + 1, z);
            let key = game.fire_at(at, 0).expect("it holds fire");
            set_named(game, at, &key);
            fires.push(at);
        }
    }
    fires
}

fn age_at(game: &Game, pos: Pos) -> Option<u8> {
    let key = game.key_at(pos)?;
    (split_state(key).0 == FIRE).then(|| number(key, "age").expect("an age"))
}

#[test]
fn fire_goes_out_on_stone_at_age_four_and_lasts_on_netherrack() {
    let (mut game, dir) = world();
    let fires = fires_on(&mut game, "minecraft:stone");
    for _ in 0..LONG {
        game.tick();
        assert!(fires.iter().all(|at| age_at(&game, *at).unwrap_or(0) <= 4));
    }
    assert!(
        fires
            .iter()
            .all(|at| game.key_at(*at) == Some("minecraft:air"))
    );

    let fires = fires_on(&mut game, "minecraft:netherrack");
    for _ in 0..LONG {
        game.tick();
    }
    let ages: Vec<_> = fires.iter().map(|at| age_at(&game, *at)).collect();
    assert!(ages.iter().all(Option::is_some), "{ages:?}");
    assert!(ages.iter().flatten().filter(|age| **age == OLDEST).count() > ages.len() / 2);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn wood_burns_away_and_the_rule_stops_it() {
    let (mut game, dir) = world();
    game.game_rules
        .set(GameRule::FireSpreadRadiusAroundPlayer, 0);
    let fires = fires_on(&mut game, "minecraft:oak_planks");
    let planks = |game: &Game| {
        let under = fires.iter().map(|at| beside(*at, (0, -1, 0)));
        under
            .filter(|at| game.key_at(*at) == Some("minecraft:oak_planks"))
            .count()
    };
    for _ in 0..LONG {
        game.tick();
    }
    assert!(fires.iter().all(|at| age_at(&game, *at) == Some(0)));
    assert_eq!(planks(&game), fires.len());

    game.game_rules
        .set(GameRule::FireSpreadRadiusAroundPlayer, -1);
    for _ in 0..LONG {
        game.tick();
    }
    assert!(planks(&game) < fires.len() / 4, "{}", planks(&game));
    assert!(fires.iter().all(|at| game.key_at(*at).is_some()));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn rain_ends_fire_but_not_on_netherrack() {
    let (mut game, dir) = world();
    game.weather
        .set(WeatherKind::Rain, Some(100_000), &mut game.random);
    // The rain needs a few seconds to begin.
    for _ in 0..100 {
        game.tick();
    }
    let wood = fires_on(&mut game, "minecraft:oak_planks");
    for _ in 0..LONG / 2 {
        game.tick();
    }
    assert!(
        wood.iter()
            .all(|at| game.key_at(*at) == Some("minecraft:air"))
    );
    let kept = wood
        .iter()
        .filter(|at| game.key_at(beside(**at, (0, -1, 0))) == Some("minecraft:oak_planks"))
        .count();
    assert!(kept > wood.len() / 2, "{kept}");
    let lasting = fires_on(&mut game, "minecraft:netherrack");
    for _ in 0..LONG / 2 {
        game.tick();
    }
    assert!(lasting.iter().all(|at| age_at(&game, *at).is_some()));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn fire_follows_the_blocks_that_hold_it() {
    let (mut game, dir) = world();
    let at = (3, HEIGHT, 3);
    assert_eq!(game.fire_at(at, 0), None);
    set_named(&mut game, (4, HEIGHT, 3), "minecraft:oak_planks");
    set_named(&mut game, (3, HEIGHT, 2), "minecraft:white_wool");
    let key = game.fire_at(at, 2).expect("held by its sides");
    assert_eq!(
        key,
        "minecraft:fire[age=2,east=true,north=true,south=false,up=false,west=false]"
    );
    set_named(&mut game, at, &key);
    set_named(&mut game, (3, HEIGHT, 2), "minecraft:air");
    assert!(game.key_at(at).expect("loaded").contains("north=false"));
    set_named(&mut game, (4, HEIGHT, 3), "minecraft:stone");
    assert_eq!(game.key_at(at), Some("minecraft:air"));

    set_named(&mut game, (3, HEIGHT - 1, 3), "minecraft:soul_sand");
    assert_eq!(game.fire_at(at, 0).as_deref(), Some(SOUL_FIRE));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn fire_at_the_edge_of_loaded_land_stays() {
    let (mut game, dir) = world();
    // The block that holds it is in a chunk that is not loaded.
    let (edge, ground) = ((31, HEIGHT, 3), (31, HEIGHT - 1, 3));
    set_named(&mut game, ground, "minecraft:stone");
    let key = game.fire_at(edge, 0).expect("held by stone");
    set_named(&mut game, edge, &key);
    set_named(&mut game, ground, "minecraft:air");
    assert_eq!(age_at(&game, edge), Some(0));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn lava_lights_wood_above_it_and_spares_stone() {
    for (block, burns) in [("minecraft:oak_planks", true), ("minecraft:stone", false)] {
        let (mut game, dir) = world();
        for x in 0..7 {
            for z in 0..7 {
                set_named(&mut game, (x, HEIGHT + 3, z), block);
            }
        }
        for _ in 0..200 {
            game.light_by_lava((3, HEIGHT, 3));
        }
        let lit = |y| {
            let layer = (0..7).flat_map(|x| (0..7).map(move |z| (x, y, z)));
            layer.filter(|at| age_at(&game, *at).is_some()).count()
        };
        // Two steps up and two aside at most.
        assert_eq!((lit(HEIGHT + 1), lit(HEIGHT + 2) > 15), (0, burns));
        assert!(lit(HEIGHT + 2) <= 25);
        std::fs::remove_dir_all(dir).ok();
    }
}

#[test]
fn old_fires_and_damp_air_spread_less() {
    let chance = |ease, age, damp| reach(ease, Difficulty::Easy, age, damp);
    assert_eq!((chance(5, 0, false), chance(60, 0, false)), (1, 3));
    assert_eq!(
        (chance(60, OLDEST, false), chance(5, OLDEST, false)),
        (2, 1)
    );
    assert_eq!((chance(60, 0, true), chance(5, 0, true)), (1, 0));
}

/// `RUSTMC_FIRE_BLOCKS` names a file with the blocks that held fire at their
/// side and those that lava lit on the official server, and all that were
/// tried.
#[test]
#[ignore = "needs RUSTMC_VANILLA_DATA and RUSTMC_FIRE_BLOCKS, measured on the official server"]
fn the_same_blocks_catch_fire_as_on_the_official_server() {
    let env = |name| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
    let tags = BlockTags::load(std::path::Path::new(&env("RUSTMC_VANILLA_DATA"))).expect("tags");
    let file = std::fs::read_to_string(env("RUSTMC_FIRE_BLOCKS")).expect("the lists");
    let lists: serde_json::Value = serde_json::from_str(&file).expect("json");
    let list = |name: &str| -> Vec<String> {
        serde_json::from_value(lists[name].clone()).expect("a list of names")
    };
    let (side, lava) = (list("side"), list("lava"));
    let mut wrong = Vec::new();
    for name in list("asked_side") {
        let key = format!("minecraft:{name}");
        if (odds(&key, &tags).0 > 0) != side.contains(&name) {
            wrong.push(format!("fire: {name}"));
        }
    }
    let top = list("top");
    for key in list("asked_top") {
        let stands = holds(&key, Face::Up, Grip::Whole, &tags) || odds(&key, &tags).0 > 0;
        let soul = tags.contains("minecraft:soul_fire_base_blocks", split_state(&key).0);
        if (stands || soul) != top.contains(&key) {
            wrong.push(format!("on top: {key}"));
        }
    }
    for name in list("asked_lava") {
        let key = format!("minecraft:{name}");
        if catches_from_lava(&key, &tags) != lava.contains(&name) {
            wrong.push(format!("lava: {name}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
