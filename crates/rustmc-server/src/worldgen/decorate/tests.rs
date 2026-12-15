//! Unit tests for the decoration, over a small synthetic block registry.

use serde_json::{Value, json};

use super::provider::{IntProvider, Loader, Predicate, StateProvider};
use crate::vanilla::feature::BlockTags;
use crate::vanilla::random::DecorationRandom;
use crate::worldgen::chunk::COLUMNS;
use crate::worldgen::{BlockTable, MIN_Y, Region, State, TerrainChunk};

/// A property and its values.
type Property<'a> = (&'a str, &'a [&'a str]);

/// A block report from `(name, [(property, values)])`, states numbered in
/// order with the last property changing fastest; the first state of each
/// block is its default.
pub fn report(blocks: &[(&str, &[Property<'_>])]) -> Value {
    let mut next = 0;
    let mut out = serde_json::Map::new();
    for (name, properties) in blocks {
        let count: usize = properties.iter().map(|(_, values)| values.len()).product();
        let states: Vec<Value> = (0..count)
            .map(|index| {
                let (mut rest, mut chosen) = (index, serde_json::Map::new());
                for (key, values) in properties.iter().rev() {
                    chosen.insert((*key).to_owned(), json!(values[rest % values.len()]));
                    rest /= values.len();
                }
                next += 1;
                json!({"id": next - 1, "default": index == 0, "properties": chosen})
            })
            .collect();
        let listed: serde_json::Map<String, Value> = properties
            .iter()
            .map(|(key, values)| ((*key).to_owned(), json!(values)))
            .collect();
        out.insert(
            format!("minecraft:{name}"),
            json!({"states": states, "properties": listed}),
        );
    }
    Value::Object(out)
}

/// Tags from `(name, members)` through a temporary pack.
pub fn tags(entries: &[(&str, &[&str])]) -> BlockTags {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "rustmc-decorate-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let folder = dir.join("data/minecraft/tags/block");
    std::fs::create_dir_all(&folder).expect("tag folder");
    for (name, members) in entries {
        let members: Vec<String> = members.iter().map(|m| format!("minecraft:{m}")).collect();
        std::fs::write(
            folder.join(format!("{name}.json")),
            json!({"values": members}).to_string(),
        )
        .expect("tag");
    }
    let tags = BlockTags::load(&dir).expect("tags");
    std::fs::remove_dir_all(&dir).expect("cleanup");
    tags
}

pub fn table() -> BlockTable {
    let half: &[Property<'_>] = &[("half", &["lower", "upper"])];
    let axis: &[Property<'_>] = &[("axis", &["y", "x", "z"])];
    let blocks = report(&[
        ("air", &[]),
        ("stone", &[]),
        ("grass_block", &[]),
        ("dirt", &[]),
        ("water", &[("level", &["0", "1"])]),
        ("short_grass", &[]),
        ("poppy", &[]),
        ("tall_grass", half),
        ("oak_log", axis),
        ("kelp", &[("age", &["0", "1", "2", "3"])]),
        ("coal_ore", &[]),
        ("oak_sapling", &[]),
    ]);
    let tags = tags(&[
        ("air", &["air"]),
        ("supports_vegetation", &["grass_block", "dirt"]),
        (
            "blocks_motion",
            &["stone", "grass_block", "dirt", "oak_log", "coal_ore"],
        ),
        (
            "replaceable",
            &["air", "water", "short_grass", "tall_grass"],
        ),
        ("base_stone_overworld", &["stone"]),
    ]);
    BlockTable::from_report(&blocks, tags).expect("table")
}

pub fn state(table: &BlockTable, key: &str) -> State {
    table.parse(&json!(format!("minecraft:{key}"))).expect(key)
}

/// Nine chunks of stone with grass on top at y 63.
pub fn meadow(table: &BlockTable) -> Vec<TerrainChunk> {
    let (stone, grass) = (state(table, "stone"), state(table, "grass_block"));
    (-1..=1)
        .flat_map(|z| (-1..=1).map(move |x| (x, z)))
        .map(|(x, z)| {
            let mut chunk = TerrainChunk::filled(x, z, 0);
            let top = (63 - MIN_Y) as usize * COLUMNS;
            chunk.blocks[..top].fill(stone);
            chunk.blocks[top..top + COLUMNS].fill(grass);
            chunk.surface = [64; COLUMNS];
            chunk.ocean_floor = [64; COLUMNS];
            chunk
        })
        .collect()
}

pub fn refs(chunks: &[TerrainChunk]) -> [&TerrainChunk; 9] {
    std::array::from_fn(|index| &chunks[index])
}

fn random(seed: i64) -> DecorationRandom {
    DecorationRandom::new(seed)
}

#[test]
fn int_providers_stay_in_their_bounds() {
    for document in [
        json!(4),
        json!({"type": "minecraft:constant", "value": 4}),
        json!({"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": 9}),
        json!({"type": "minecraft:biased_to_bottom", "min_inclusive": 2, "max_inclusive": 4}),
        json!({"type": "minecraft:very_biased_to_bottom", "min_inclusive": 0, "max_inclusive": 40, "inner": 8}),
        json!({"type": "minecraft:clamped", "min_inclusive": 0, "max_inclusive": 1,
               "source": {"type": "minecraft:uniform", "min_inclusive": -3, "max_inclusive": 1}}),
        json!({"type": "minecraft:clamped_normal", "mean": 0.0, "deviation": 3.0, "min_inclusive": -10, "max_inclusive": 10}),
        json!({"type": "minecraft:weighted_list", "distribution": [{"data": 0, "weight": 9}, {"data": 1, "weight": 1}]}),
        json!({"type": "minecraft:trapezoid", "min": -7, "max": 7, "plateau": 0}),
    ] {
        let provider = IntProvider::parse(&document).expect("provider");
        let (min, max) = provider.bounds();
        let mut random = random(7);
        let drawn: Vec<i32> = (0..500).map(|_| provider.sample(&mut random)).collect();
        assert!(drawn.iter().all(|v| (min..=max).contains(v)), "{document}");
        if max > min {
            assert!(drawn.iter().any(|v| *v != drawn[0]), "{document}");
        }
    }
    assert!(IntProvider::parse(&json!({"type": "minecraft:dice"})).is_err());
}

#[test]
fn state_providers_give_the_states_the_data_names() {
    let table = table();
    let loader = Loader::new(&table, "");
    loader.insert(
        "block_state_provider",
        "minecraft:patch",
        json!({"type": "minecraft:rule_based", "rules": [{
            "if_true": {"type": "minecraft:matching_blocks", "blocks": "minecraft:grass_block", "offset": [0, -1, 0]},
            "then": "minecraft:poppy"}]}),
    );
    let chunks = meadow(&table);
    let region = Region::new(&table, refs(&chunks));
    let sample = |document: Value, y: i32, seed: i64| {
        StateProvider::parse(&document, &loader)
            .expect("provider")
            .sample(&region, &mut random(seed), 3, y, 5)
            .map(|found| table.key(found))
    };
    assert_eq!(
        sample(json!({"id": "minecraft:dirt"}), 64, 0),
        Some("minecraft:dirt".to_owned())
    );
    assert_eq!(
        sample(json!("minecraft:patch"), 64, 0),
        Some("minecraft:poppy".to_owned())
    );
    assert_eq!(sample(json!("minecraft:patch"), 66, 0), None);
    let kelp = json!({"type": "minecraft:randomized_int", "property": "age", "source": "minecraft:kelp",
        "values": {"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 3}});
    for seed in 0..20 {
        let found = sample(kelp.clone(), 64, seed).expect("kelp");
        assert!(found.ends_with("age=2]") || found.ends_with("age=3]"));
    }
    let turned =
        json!({"type": "minecraft:rotated", "state": "minecraft:oak_log", "direction": "east"});
    assert_eq!(
        sample(turned, 64, 1),
        Some("minecraft:oak_log[axis=x]".to_owned())
    );
    let noise = json!({"type": "minecraft:noise", "noise": {"base_octave": 0}, "scale": 0.02, "seed": 5,
        "states": ["minecraft:poppy", "minecraft:dirt"]});
    assert!(sample(noise, 64, 1).is_some());
    assert!(StateProvider::parse(&json!("minecraft:missing"), &loader).is_err());
}

#[test]
fn predicates_read_the_terrain() {
    let table = table();
    let loader = Loader::new(&table, "");
    let chunks = meadow(&table);
    let region = Region::new(&table, refs(&chunks));
    let test = |document: Value, y: i32| {
        Predicate::parse(&document, &loader)
            .expect("predicate")
            .test(&region, 0, y, 0)
    };
    let air = json!({"type": "minecraft:matching_block_tag", "tag": "minecraft:air"});
    assert!(test(air.clone(), 64) && !test(air.clone(), 63));
    assert!(test(json!({"type": "minecraft:not", "predicate": air}), 63));
    let survive = json!({"type": "minecraft:would_survive", "state": "minecraft:oak_sapling"});
    assert!(test(survive.clone(), 64) && !test(survive, 63));
    let dry = json!({"type": "minecraft:matching_fluids", "fluids": "minecraft:empty"});
    assert!(test(dry, 64));
    let sturdy =
        json!({"type": "minecraft:has_sturdy_face", "direction": "up", "offset": [0, -1, 0]});
    assert!(test(sturdy.clone(), 64) && !test(sturdy, 65));
    assert!(Predicate::parse(&json!({"type": "minecraft:psychic"}), &loader).is_err());
}

mod official;
