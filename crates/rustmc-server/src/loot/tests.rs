//! Unit tests for loot tables.
//!
//! Why: drops should follow the official tables, also with Silk Touch and
//! Fortune.

use std::collections::BTreeMap;

use super::*;
use crate::vanilla::random::RandomSource;

/// The shape of vanilla's stone table: Silk Touch keeps the block,
/// anything else drops cobblestone.
const STONE: &str = r#"{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:alternatives","children":[
  {"type":"minecraft:item","condition":{"type":"minecraft:match_tool","predicate":{"predicates":{"minecraft:enchantments":[{"enchantments":"minecraft:silk_touch","levels":{"min":1}}]}}},"name":"minecraft:stone"},
  {"type":"minecraft:item","condition":{"type":"minecraft:survives_explosion"},"name":"minecraft:cobblestone"}]}]}]}"#;

/// A door drops only from its lower half.
const DOOR: &str = r#"{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:item",
  "condition":{"type":"minecraft:match_block","blocks":"minecraft:oak_door","state":{"half":"lower"}},"name":"minecraft:oak_door"}]}]}"#;

/// Ore drops with a uniform count and Fortune.
const ORE: &str = r#"{"type":"minecraft:block","pools":[{"rolls":1,"entries":[{"type":"minecraft:item","modifier":[
  {"type":"minecraft:set_count","count":{"type":"minecraft:uniform","min":4,"max":5}},
  {"type":"minecraft:apply_bonus","enchantment":"minecraft:fortune","formula":"minecraft:uniform_bonus_count","parameters":{"bonusMultiplier":1}},
  {"type":"minecraft:explosion_decay"}],"name":"minecraft:redstone"}]}]}"#;

fn roll(
    json: &str,
    block: &str,
    state: &[(&str, &str)],
    tool: Option<(&str, &[(&str, u8)])>,
    seed: u64,
) -> Vec<(String, u32)> {
    let tables = LootTables::from_json(block, json).expect("table");
    let state: BTreeMap<String, String> = state
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let levels: BTreeMap<String, u8> = tool
        .map(|(_, levels)| levels.iter().map(|(n, l)| ((*n).to_owned(), *l)).collect())
        .unwrap_or_default();
    let mut random = RandomSource::from_world_seed(seed);
    let mut context = Context {
        block,
        state: &state,
        tool: tool.map(|(item, _)| (item, &levels)),
        by_entity: true,
        explosion: None,
        random: &mut random,
        neighbour: &|_| None,
        death: None,
    };
    tables.block(block).expect("block").roll(&mut context)
}

#[test]
fn silk_touch_chooses_the_first_alternative() {
    assert_eq!(
        roll(STONE, "minecraft:stone", &[], None, 1),
        [("minecraft:cobblestone".to_owned(), 1)]
    );
    let silk = [("minecraft:silk_touch", 1)];
    assert_eq!(
        roll(
            STONE,
            "minecraft:stone",
            &[],
            Some(("minecraft:diamond_pickaxe", &silk)),
            1
        ),
        [("minecraft:stone".to_owned(), 1)]
    );
}

#[test]
fn block_state_conditions_select_the_dropping_half() {
    assert_eq!(
        roll(DOOR, "minecraft:oak_door", &[("half", "lower")], None, 1).len(),
        1
    );
    assert!(roll(DOOR, "minecraft:oak_door", &[("half", "upper")], None, 1).is_empty());
}

#[test]
fn counts_stay_in_range_and_fortune_adds() {
    for seed in 0..200 {
        let [(_, count)] = roll(ORE, "minecraft:redstone_ore", &[], None, seed)[..] else {
            panic!("one drop");
        };
        assert!((4..=5).contains(&count), "{count}");
        let fortune = [("minecraft:fortune", 3)];
        let [(_, count)] = roll(
            ORE,
            "minecraft:redstone_ore",
            &[],
            Some(("minecraft:iron_pickaxe", &fortune)),
            seed,
        )[..] else {
            panic!("one drop");
        };
        assert!((4..=8).contains(&count), "{count}");
    }
}

#[test]
fn an_explosion_leaves_one_drop_in_as_many_as_its_power() {
    // Clay drops four balls, each of which lasts or not; a chest is one roll.
    let clay = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:clay_ball","modifier":[{"type":"minecraft:set_count","count":4},{"type":"minecraft:explosion_decay"}]}]}]}"#;
    let chest = r#"{"pools":[{"rolls":1,"condition":{"type":"minecraft:survives_explosion"},"entries":[{"type":"minecraft:item","name":"minecraft:chest"}]}]}"#;
    let mut random = RandomSource::from_world_seed(7);
    let mut mean = |block: &str, json: &str, explosion: Option<f32>| {
        let tables = LootTables::from_json(block, json).expect("table");
        let runs = 6000;
        let mut total = 0;
        for _ in 0..runs {
            let mut context = Context {
                block,
                state: &BTreeMap::new(),
                tool: None,
                by_entity: true,
                explosion,
                random: &mut random,
                neighbour: &|_| None,
                death: None,
            };
            let drops = tables.block(block).expect("block").roll(&mut context);
            total += drops.iter().map(|(_, count)| count).sum::<u32>();
        }
        f64::from(total) / f64::from(runs)
    };
    assert_eq!(mean("minecraft:clay", clay, None), 4.0);
    assert_eq!(mean("minecraft:chest", chest, None), 1.0);
    // The official server: 1.31 balls and 0.28 chests in the recording.
    assert!((mean("minecraft:clay", clay, Some(3.0)) - 4.0 / 3.0).abs() < 0.06);
    assert!((mean("minecraft:chest", chest, Some(3.0)) - 1.0 / 3.0).abs() < 0.03);
}

/// Measured on the official server: a layer of snow that loses its ground
/// drops nothing, one that a player breaks drops snowballs.
#[test]
fn snow_drops_only_when_somebody_breaks_it() {
    let snow = r#"{"pools":[{"rolls":1,"condition":{"type":"minecraft:entity_properties","entity":"this","predicate":{}},"entries":[{"type":"minecraft:item","name":"minecraft:snowball"}]}]}"#;
    let tables = LootTables::from_json("minecraft:snow", snow).expect("table");
    for by_entity in [true, false] {
        let drops = tables
            .block("minecraft:snow")
            .expect("snow")
            .roll(&mut Context {
                block: "minecraft:snow",
                state: &BTreeMap::new(),
                tool: None,
                by_entity,
                explosion: None,
                random: &mut RandomSource::from_world_seed(1),
                neighbour: &|_| None,
                death: None,
            });
        assert_eq!(!drops.is_empty(), by_entity);
    }
}

/// What a mob with this table leaves in 4,000 deaths.
fn deaths(json: &str, death: Death) -> BTreeMap<(String, Option<String>, bool), u32> {
    let tables = LootTables::from_json("minecraft:mob", json).expect("table");
    let table = tables.entity("minecraft:mob").expect("mob");
    let mut random = RandomSource::from_world_seed(11);
    let mut all = BTreeMap::new();
    for _ in 0..4_000 {
        for drop in table.roll_drops(&mut Context::of_death(death, &mut random)) {
            *all.entry((drop.item, drop.potion, drop.is_smelted))
                .or_default() += drop.count;
        }
    }
    all
}

#[test]
fn rare_drops_of_mobs_need_a_player_and_fire_bakes_potatoes() {
    let zombie = r##"{"pools":[
      {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:rotten_flesh","modifier":[
        {"type":"minecraft:set_count","count":{"type":"minecraft:uniform","min":0,"max":2}},
        {"type":"minecraft:enchanted_count_increase","enchantment":"minecraft:looting","count":1}]}]},
      {"rolls":1,"condition":{"type":"minecraft:all_of","terms":[{"type":"minecraft:killed_by_player"},
        {"type":"minecraft:random_chance_with_enchanted_bonus","enchantment":"minecraft:looting","unenchanted_chance":0.3}]},
       "entries":[{"type":"minecraft:item","name":"minecraft:carrot","weight":2},
        {"type":"minecraft:item","name":"minecraft:potato","modifier":{"type":"minecraft:furnace_smelt","condition":
         {"type":"minecraft:any_of","terms":[
          {"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:flags":{"is_on_fire":true}}},
          {"type":"minecraft:entity_properties","entity":"direct_attacker","predicate":{"minecraft:equipment":{}}}]}}}]},
      {"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:mushroom","condition":
        {"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:vehicle":{}}}}]}]}"##;
    for (by_player, burns) in [(false, false), (true, false), (true, true)] {
        let drops = deaths(
            zombie,
            Death {
                by_player,
                burns,
                size: None,
            },
        );
        let count = |item: &str, smelted| {
            let key = (format!("minecraft:{item}"), None, smelted);
            drops.get(&key).copied().unwrap_or(0)
        };
        assert!((3_800..4_200).contains(&count("rotten_flesh", false)));
        assert_eq!(count("mushroom", false), 0);
        let (carrots, potatoes) = (count("carrot", false), count("potato", burns));
        if by_player {
            assert!((700..900).contains(&carrots), "{carrots}");
            assert!((330..470).contains(&potatoes), "{potatoes}");
        } else {
            assert_eq!(carrots + potatoes, 0);
        }
        assert_eq!(count("potato", !burns), 0);
    }
}

#[test]
fn arrows_of_mobs_keep_their_potion() {
    let stray = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:tipped_arrow",
      "modifier":{"type":"minecraft:set_potion","id":"minecraft:slowness"}}]}]}"#;
    let death = Death {
        by_player: false,
        burns: false,
        size: None,
    };
    let slowness = Some("minecraft:slowness".to_owned());
    let key = ("minecraft:tipped_arrow".to_owned(), slowness, false);
    assert_eq!(deaths(stray, death), BTreeMap::from([(key, 4_000)]));
}

#[test]
fn alternatives_without_a_match_let_the_next_one_try() {
    let table = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:alternatives","children":[
      {"type":"minecraft:alternatives","children":[{"type":"minecraft:item","name":"minecraft:a",
        "condition":{"type":"minecraft:killed_by_player"}}]},
      {"type":"minecraft:item","name":"minecraft:b"}]}]}]}"#;
    for (by_player, item) in [(true, "minecraft:a"), (false, "minecraft:b")] {
        let burns = false;
        let key = (item.to_owned(), None, false);
        let all = deaths(
            table,
            Death {
                by_player,
                burns,
                size: None,
            },
        );
        assert_eq!(all, BTreeMap::from([(key, 4_000)]));
    }
}

#[test]
fn unsupported_shapes_are_load_errors() {
    let heavy = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:a","weight":4000000000}]}]}"#;
    assert!(LootTables::from_json("minecraft:a", heavy).is_err());
    let unknown = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:a","condition":{"type":"minecraft:weather_check"}}]}]}"#;
    assert!(LootTables::from_json("minecraft:a", unknown).is_err());
}

/// Every vanilla table loads, and common blocks drop what they do in vanilla
/// when broken by hand.
#[test]
#[ignore = "needs RUSTMC_VANILLA_DATA, the directory holding data/minecraft"]
fn every_vanilla_table_loads() {
    let root = std::path::PathBuf::from(
        std::env::var_os("RUSTMC_VANILLA_DATA").expect("set RUSTMC_VANILLA_DATA"),
    );
    let tables = LootTables::load(&root.join("data")).expect("load");
    assert_eq!(tables.len(), 1_201 + 93, "blocks and mobs");
    let state = BTreeMap::new();
    let hand = |block: &str| {
        let mut random = RandomSource::from_world_seed(7);
        let mut context = Context {
            block,
            state: &state,
            tool: None,
            by_entity: true,
            explosion: None,
            random: &mut random,
            neighbour: &|_| None,
            death: None,
        };
        tables.block(block).expect(block).roll(&mut context)
    };
    assert_eq!(
        hand("minecraft:stone"),
        [("minecraft:cobblestone".to_owned(), 1)]
    );
    assert_eq!(
        hand("minecraft:grass_block"),
        [("minecraft:dirt".to_owned(), 1)]
    );
    assert!(hand("minecraft:glass").is_empty(), "glass needs Silk Touch");
    assert_eq!(
        hand("minecraft:oak_log"),
        [("minecraft:oak_log".to_owned(), 1)]
    );
}
