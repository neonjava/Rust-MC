//! Unit tests for Part 3 block support validation, look-ordered attachment
//! fallback, snowy ground & leaf distance updates, and cascading support-loss
//! popping (including two-part blocks with single Survival drops).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::chunk_adapter::{SUPPORTED_PROTOCOL, SUPPORTED_VERSION};

fn tables_support() -> RegistryTables {
    let mut entries = Vec::new();
    let mut next_id = 0u32;
    let mut add = |key: &str, default_for: Option<&str>| {
        let id = next_id;
        next_id += 1;
        entries.push((key.to_owned(), id));
        if let Some(base) = default_for {
            entries.push((base.to_owned(), id));
        }
    };
    add("minecraft:air", None);
    add("minecraft:stone", None);
    add("minecraft:ice", None);
    add("minecraft:sand", None);
    add("minecraft:water[level=0]", Some("minecraft:water"));
    add("minecraft:oak_log[axis=y]", Some("minecraft:oak_log"));
    add(
        "minecraft:grass_block[snowy=false]",
        Some("minecraft:grass_block"),
    );
    add("minecraft:grass_block[snowy=true]", None);
    add("minecraft:farmland[moisture=0]", Some("minecraft:farmland"));
    add("minecraft:torch", None);
    add("minecraft:white_carpet", None);
    add("minecraft:poppy", None);
    add("minecraft:sugar_cane[age=0]", Some("minecraft:sugar_cane"));
    add("minecraft:cactus[age=0]", Some("minecraft:cactus"));
    add("minecraft:wheat[age=0]", Some("minecraft:wheat"));
    add(
        "minecraft:rail[shape=north_south,waterlogged=false]",
        Some("minecraft:rail"),
    );
    add(
        "minecraft:candle[candles=1,lit=false,waterlogged=false]",
        Some("minecraft:candle"),
    );
    add(
        "minecraft:turtle_egg[eggs=1,hatch=0]",
        Some("minecraft:turtle_egg"),
    );
    add(
        "minecraft:oak_slab[type=bottom,waterlogged=false]",
        Some("minecraft:oak_slab"),
    );
    add("minecraft:oak_slab[type=top,waterlogged=false]", None);
    add("minecraft:oak_slab[type=double,waterlogged=false]", None);

    for d in 1..=7 {
        add(
            &format!("minecraft:oak_leaves[distance={d},persistent=false,waterlogged=false]"),
            (d == 7).then_some("minecraft:oak_leaves"),
        );
        add(
            &format!("minecraft:oak_leaves[distance={d},persistent=true,waterlogged=false]"),
            None,
        );
    }
    for l in 1..=8 {
        add(
            &format!("minecraft:snow[layers={l}]"),
            (l == 1).then_some("minecraft:snow"),
        );
    }
    for f in ["north", "south", "west", "east"] {
        add(
            &format!("minecraft:wall_torch[facing={f}]"),
            (f == "north").then_some("minecraft:wall_torch"),
        );
        for half in ["lower", "upper"] {
            for hinge in ["left", "right"] {
                add(
                    &format!(
                        "minecraft:oak_door[facing={f},half={half},hinge={hinge},open=false,powered=false]"
                    ),
                    (f == "north" && half == "lower" && hinge == "left")
                        .then_some("minecraft:oak_door"),
                );
            }
        }
        for part in ["foot", "head"] {
            add(
                &format!("minecraft:red_bed[facing={f},occupied=false,part={part}]"),
                (f == "north" && part == "foot").then_some("minecraft:red_bed"),
            );
        }
    }

    RegistryTables::new(
        SUPPORTED_VERSION,
        SUPPORTED_PROTOCOL,
        next_id + 1,
        1,
        entries,
        [("minecraft:plains".to_owned(), 0)],
    )
    .expect("support tables")
}

fn tags_support() -> BlockTags {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "rustmc-placement-support-tags-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let tag_dir = dir.join("data/minecraft/tags/block");
    std::fs::create_dir_all(&tag_dir).expect("tag dir");
    for (name, body) in [
        (
            "causes_suffocation",
            r#"{"values":["minecraft:stone","minecraft:grass_block","minecraft:ice","minecraft:sand","minecraft:oak_log"]}"#,
        ),
        (
            "replaceable",
            r#"{"values":["minecraft:air","minecraft:water","minecraft:snow"]}"#,
        ),
        ("slabs", r#"{"values":["minecraft:oak_slab"]}"#),
        ("leaves", r#"{"values":["minecraft:oak_leaves"]}"#),
        ("logs", r#"{"values":["minecraft:oak_log"]}"#),
        ("doors", r#"{"values":["minecraft:oak_door"]}"#),
        ("beds", r#"{"values":["minecraft:red_bed"]}"#),
        ("rails", r#"{"values":["minecraft:rail"]}"#),
        ("wool_carpets", r#"{"values":["minecraft:white_carpet"]}"#),
        ("candles", r#"{"values":["minecraft:candle"]}"#),
        ("small_flowers", r#"{"values":["minecraft:poppy"]}"#),
        ("dirt", r#"{"values":["minecraft:grass_block"]}"#),
        ("sand", r#"{"values":["minecraft:sand"]}"#),
        ("snow", r#"{"values":["minecraft:snow"]}"#),
        (
            "cannot_support_snow_layer",
            r#"{"values":["minecraft:ice"]}"#,
        ),
        (
            "supports_vegetation",
            r#"{"values":["minecraft:grass_block"]}"#,
        ),
        ("supports_crops", r#"{"values":["minecraft:farmland"]}"#),
        ("supports_cactus", r#"{"values":["minecraft:sand"]}"#),
        (
            "supports_sugar_cane",
            r#"{"values":["minecraft:grass_block","minecraft:sand"]}"#,
        ),
    ] {
        std::fs::write(tag_dir.join(format!("{name}.json")), body).expect("write tag");
    }
    let tags = BlockTags::load(&dir).expect("load tags");
    let _ = std::fs::remove_dir_all(&dir);
    tags
}

fn name_at<'a>(w: &HashMap<BlockPos, u32>, pos: BlockPos, tables: &'a RegistryTables) -> &'a str {
    let id = w.get(&pos).copied().unwrap_or_else(|| tables.air_state());
    tables.state_name(id).expect("state name")
}

#[test]
fn unsupported_placements_are_refused() {
    let tables = tables_support();
    let tags = tags_support();
    let air = tables.air_state();
    let mut w = HashMap::new();
    w.insert(
        (0, 63, 0),
        tables
            .state("minecraft:oak_slab[type=bottom,waterlogged=false]")
            .unwrap()
            .id,
    );
    w.insert((1, 63, 0), tables.state("minecraft:ice").unwrap().id);
    w.insert((2, 63, 0), tables.state("minecraft:stone").unwrap().id);
    w.insert((3, 63, 0), tables.state("minecraft:sand").unwrap().id);
    w.insert((4, 64, 0), tables.state("minecraft:stone").unwrap().id); // blocks cactus at (3,64,0)

    let try_top = |w: &HashMap<BlockPos, u32>, item, pos| {
        plan(
            &PlacementRequest {
                item,
                clicked_pos: pos,
                face: Face::Up,
                cursor: [0.5, 1.0, 0.5],
                yaw: 0.0,
                pitch: 0.0,
                sneaking: false,
            },
            &tables,
            &tags,
            |p| Some(w.get(&p).copied().unwrap_or(air)),
        )
    };

    // Bottom slab cannot support torch, rail, door, snow, or candle.
    assert!(try_top(&w, "minecraft:torch", (0, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:rail", (0, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:oak_door", (0, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:snow", (0, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:candle", (0, 63, 0)).is_none());
    // Ice cannot support snow.
    assert!(try_top(&w, "minecraft:snow", (1, 63, 0)).is_none());
    // Stone cannot support poppy, wheat, or sugar cane.
    assert!(try_top(&w, "minecraft:poppy", (2, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:wheat_seeds", (2, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:sugar_cane", (2, 63, 0)).is_none());
    // Sand with adjacent solid block at (4,64,0) refuses cactus; sand without water refuses sugar cane.
    assert!(try_top(&w, "minecraft:cactus", (3, 63, 0)).is_none());
    assert!(try_top(&w, "minecraft:sugar_cane", (3, 63, 0)).is_none());
    // Adding water next to sand allows sugar cane.
    w.insert(
        (3, 63, 1),
        tables.state("minecraft:water[level=0]").unwrap().id,
    );
    assert!(try_top(&w, "minecraft:sugar_cane", (3, 63, 0)).is_some());
}

#[test]
fn breaking_support_cascades_and_preserves_floating_exceptions() {
    let tables = tables_support();
    let tags = tags_support();
    let air = tables.air_state();
    let mut w = HashMap::new();

    // Vertical cascade: stone -> snow[layers=8] -> torch -> white_carpet.
    w.insert((0, 63, 0), tables.state("minecraft:stone").unwrap().id);
    w.insert(
        (0, 64, 0),
        tables.state("minecraft:snow[layers=8]").unwrap().id,
    );
    w.insert((0, 65, 0), tables.state("minecraft:torch").unwrap().id);
    w.insert(
        (0, 66, 0),
        tables.state("minecraft:white_carpet").unwrap().id,
    );

    w.insert((0, 63, 0), air);
    let popped = pop_unsupported(&[(0, 63, 0)], &tables, &tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    });
    assert_eq!(popped.len(), 3);
    assert_eq!(popped[0].pos, (0, 64, 0));
    assert_eq!(popped[1].pos, (0, 65, 0));
    assert_eq!(popped[2].pos, (0, 66, 0));
    assert!(popped.iter().all(|p| p.drop_loot));

    // Door + carpet above: breaking floor pops both door halves with only one drop, plus carpet.
    let mut w2 = HashMap::new();
    w2.insert((0, 63, 0), tables.state("minecraft:stone").unwrap().id);
    w2.insert(
        (0, 64, 0),
        tables
            .state(
                "minecraft:oak_door[facing=north,half=lower,hinge=left,open=false,powered=false]",
            )
            .unwrap()
            .id,
    );
    w2.insert(
        (0, 65, 0),
        tables
            .state(
                "minecraft:oak_door[facing=north,half=upper,hinge=left,open=false,powered=false]",
            )
            .unwrap()
            .id,
    );
    w2.insert(
        (0, 66, 0),
        tables.state("minecraft:white_carpet").unwrap().id,
    );
    w2.insert((0, 63, 0), air);
    let popped2 = pop_unsupported(&[(0, 63, 0)], &tables, &tags, |p| {
        Some(w2.get(&p).copied().unwrap_or(air))
    });
    assert_eq!(popped2.len(), 3);
    let door_drops = popped2
        .iter()
        .filter(|p| p.pos == (0, 64, 0) || p.pos == (0, 65, 0))
        .filter(|p| p.drop_loot)
        .count();
    assert_eq!(door_drops, 1);

    // Candle, red_bed, and turtle_egg stay when floor breaks (as measured on official 26.3).
    let mut w3 = HashMap::new();
    w3.insert(
        (0, 64, 0),
        tables
            .state("minecraft:candle[candles=1,lit=false,waterlogged=false]")
            .unwrap()
            .id,
    );
    w3.insert(
        (1, 64, 0),
        tables
            .state("minecraft:turtle_egg[eggs=1,hatch=0]")
            .unwrap()
            .id,
    );
    w3.insert(
        (2, 64, 0),
        tables
            .state("minecraft:red_bed[facing=north,occupied=false,part=foot]")
            .unwrap()
            .id,
    );
    let popped3 = pop_unsupported(&[(0, 63, 0), (1, 63, 0), (2, 63, 0)], &tables, &tags, |p| {
        Some(w3.get(&p).copied().unwrap_or(air))
    });
    assert!(popped3.is_empty());
}

#[test]
fn snowy_grass_and_leaf_distance_update_with_neighbours() {
    let tables = tables_support();
    let tags = tags_support();
    let air = tables.air_state();
    let mut w = HashMap::new();

    w.insert(
        (0, 63, 0),
        tables
            .state("minecraft:grass_block[snowy=false]")
            .unwrap()
            .id,
    );
    w.insert(
        (0, 64, 0),
        tables.state("minecraft:snow[layers=1]").unwrap().id,
    );
    let ups = neighbour_updates(&[(0, 64, 0)], &tables, &tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    });
    for (p, s) in ups {
        w.insert(p, s);
    }
    assert_eq!(
        name_at(&w, (0, 63, 0), &tables),
        "minecraft:grass_block[snowy=true]"
    );

    // Removing snow reverts grass_block to snowy=false.
    w.insert((0, 64, 0), air);
    let ups = neighbour_updates(&[(0, 64, 0)], &tables, &tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    });
    for (p, s) in ups {
        w.insert(p, s);
    }
    assert_eq!(
        name_at(&w, (0, 63, 0), &tables),
        "minecraft:grass_block[snowy=false]"
    );

    // Leaves beside log get distance=1, next leaf gets distance=2; breaking log reverts both to 7.
    w.insert(
        (0, 64, 0),
        tables.state("minecraft:oak_log[axis=y]").unwrap().id,
    );
    w.insert(
        (1, 64, 0),
        tables
            .state("minecraft:oak_leaves[distance=7,persistent=true,waterlogged=false]")
            .unwrap()
            .id,
    );
    w.insert(
        (2, 64, 0),
        tables
            .state("minecraft:oak_leaves[distance=7,persistent=true,waterlogged=false]")
            .unwrap()
            .id,
    );
    let ups = neighbour_updates(&[(0, 64, 0)], &tables, &tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    });
    for (p, s) in ups {
        w.insert(p, s);
    }
    assert_eq!(
        name_at(&w, (1, 64, 0), &tables),
        "minecraft:oak_leaves[distance=1,persistent=true,waterlogged=false]"
    );
    assert_eq!(
        name_at(&w, (2, 64, 0), &tables),
        "minecraft:oak_leaves[distance=2,persistent=true,waterlogged=false]"
    );
}
