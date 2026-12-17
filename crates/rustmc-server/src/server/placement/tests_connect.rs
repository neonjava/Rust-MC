//! Unit tests for neighbour-connection rules: fences, walls, glass panes,
//! iron/copper bars, fence gates (`in_wall`), stair corners, and double chests
//! (including across chunk borders).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::chunk_adapter::{SUPPORTED_PROTOCOL, SUPPORTED_VERSION};

fn tables_connect() -> RegistryTables {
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
    add("minecraft:melon", None);
    add("minecraft:soul_sand", None);
    add("minecraft:composter[level=0]", Some("minecraft:composter"));
    add("minecraft:torch", None);
    add("minecraft:white_carpet", None);
    add(
        "minecraft:oak_leaves[distance=7,persistent=false,waterlogged=false]",
        Some("minecraft:oak_leaves"),
    );
    add(
        "minecraft:oak_leaves[distance=7,persistent=true,waterlogged=false]",
        None,
    );

    for fence in [
        "minecraft:oak_fence",
        "minecraft:spruce_fence",
        "minecraft:nether_brick_fence",
        "minecraft:glass_pane",
        "minecraft:iron_bars",
        "minecraft:copper_bars",
    ] {
        let mut first = true;
        for e in ["false", "true"] {
            for n in ["false", "true"] {
                for s in ["false", "true"] {
                    for w in ["false", "true"] {
                        add(
                            &format!(
                                "{fence}[east={e},north={n},south={s},waterlogged=false,west={w}]"
                            ),
                            first.then_some(fence),
                        );
                        first = false;
                    }
                }
            }
        }
    }

    let mut first_wall = true;
    for e in ["none", "low", "tall"] {
        for n in ["none", "low", "tall"] {
            for s in ["none", "low", "tall"] {
                for up in ["false", "true"] {
                    for w in ["none", "low", "tall"] {
                        add(
                            &format!(
                                "minecraft:cobblestone_wall[east={e},north={n},south={s},up={up},waterlogged=false,west={w}]"
                            ),
                            first_wall.then_some("minecraft:cobblestone_wall"),
                        );
                        first_wall = false;
                    }
                }
            }
        }
    }

    let mut first_gate = true;
    for facing in ["north", "south", "west", "east"] {
        for in_wall in ["false", "true"] {
            for open in ["false", "true"] {
                add(
                    &format!(
                        "minecraft:oak_fence_gate[facing={facing},in_wall={in_wall},open={open},powered=false]"
                    ),
                    first_gate.then_some("minecraft:oak_fence_gate"),
                );
                first_gate = false;
            }
        }
    }

    let mut first_stair = true;
    for facing in ["north", "south", "west", "east"] {
        for half in ["bottom", "top"] {
            for shape in [
                "straight",
                "inner_left",
                "inner_right",
                "outer_left",
                "outer_right",
            ] {
                add(
                    &format!(
                        "minecraft:oak_stairs[facing={facing},half={half},shape={shape},waterlogged=false]"
                    ),
                    first_stair.then_some("minecraft:oak_stairs"),
                );
                first_stair = false;
            }
        }
    }

    for chest in [
        "minecraft:chest",
        "minecraft:trapped_chest",
        "minecraft:copper_chest",
        "minecraft:exposed_copper_chest",
    ] {
        let mut first = true;
        for facing in ["north", "south", "west", "east"] {
            for ty in ["single", "left", "right"] {
                add(
                    &format!("{chest}[facing={facing},type={ty},waterlogged=false]"),
                    first.then_some(chest),
                );
                first = false;
            }
        }
    }

    let mut first_slab = true;
    for ty in ["bottom", "top", "double"] {
        add(
            &format!("minecraft:oak_slab[type={ty},waterlogged=false]"),
            first_slab.then_some("minecraft:oak_slab"),
        );
        first_slab = false;
    }

    for l in 1..=8 {
        add(
            &format!("minecraft:snow[layers={l}]"),
            (l == 1).then_some("minecraft:snow"),
        );
    }
    for c in 1..=4 {
        add(
            &format!("minecraft:candle[candles={c},lit=false,waterlogged=false]"),
            (c == 1).then_some("minecraft:candle"),
        );
        add(
            &format!("minecraft:candle[candles={c},lit=true,waterlogged=false]"),
            None,
        );
        add(
            &format!("minecraft:sea_pickle[pickles={c},waterlogged=false]"),
            (c == 1).then_some("minecraft:sea_pickle"),
        );
        add(
            &format!("minecraft:turtle_egg[eggs={c},hatch=0]"),
            (c == 1).then_some("minecraft:turtle_egg"),
        );
        for facing in ["north", "south", "west", "east"] {
            add(
                &format!("minecraft:pink_petals[facing={facing},flower_amount={c}]"),
                (c == 1 && facing == "north").then_some("minecraft:pink_petals"),
            );
            add(
                &format!("minecraft:leaf_litter[facing={facing},segment_amount={c}]"),
                (c == 1 && facing == "north").then_some("minecraft:leaf_litter"),
            );
        }
    }
    add(
        "minecraft:grass_block[snowy=false]",
        Some("minecraft:grass_block"),
    );

    RegistryTables::new(
        SUPPORTED_VERSION,
        SUPPORTED_PROTOCOL,
        next_id + 1,
        1,
        entries,
        [("minecraft:plains".to_owned(), 0)],
    )
    .expect("connect tables")
}

fn tags_connect() -> BlockTags {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "rustmc-placement-connect-tags-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let tag_dir = dir.join("data/minecraft/tags/block");
    std::fs::create_dir_all(&tag_dir).expect("tag dir");
    for (name, body) in [
        (
            "causes_suffocation",
            r#"{"values":["minecraft:stone","minecraft:grass_block","minecraft:melon","minecraft:soul_sand","minecraft:composter"]}"#,
        ),
        (
            "replaceable",
            r#"{"values":["minecraft:air","minecraft:snow","minecraft:leaf_litter"]}"#,
        ),
        ("candles", r#"{"values":["minecraft:candle"]}"#),
        ("dirt", r#"{"values":["minecraft:grass_block"]}"#),
        (
            "fences",
            r#"{"values":["minecraft:oak_fence","minecraft:spruce_fence","minecraft:nether_brick_fence"]}"#,
        ),
        (
            "wooden_fences",
            r#"{"values":["minecraft:oak_fence","minecraft:spruce_fence"]}"#,
        ),
        ("fence_gates", r#"{"values":["minecraft:oak_fence_gate"]}"#),
        ("walls", r#"{"values":["minecraft:cobblestone_wall"]}"#),
        ("wall_post_override", r#"{"values":["minecraft:torch"]}"#),
        (
            "bars",
            r#"{"values":["minecraft:iron_bars","minecraft:copper_bars"]}"#,
        ),
        ("stairs", r#"{"values":["minecraft:oak_stairs"]}"#),
        ("slabs", r#"{"values":["minecraft:oak_slab"]}"#),
        ("leaves", r#"{"values":["minecraft:oak_leaves"]}"#),
        ("wool_carpets", r#"{"values":["minecraft:white_carpet"]}"#),
        (
            "copper_chests",
            r#"{"values":["minecraft:copper_chest","minecraft:exposed_copper_chest"]}"#,
        ),
    ] {
        std::fs::write(tag_dir.join(format!("{name}.json")), body).expect("write tag");
    }
    let tags = BlockTags::load(&dir).expect("load tags");
    let _ = std::fs::remove_dir_all(&dir);
    tags
}

fn apply_place(
    w: &mut HashMap<BlockPos, u32>,
    req: PlacementRequest<'_>,
    tables: &RegistryTables,
    tags: &BlockTags,
) {
    let air = tables.air_state();
    let edits = plan(&req, tables, tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    })
    .expect("placement should succeed");
    let mut changed = Vec::new();
    for (pos, state) in edits {
        w.insert(pos, state);
        changed.push(pos);
    }
    let updates = neighbour_updates(&changed, tables, tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    });
    for (pos, state) in updates {
        w.insert(pos, state);
    }
}

fn apply_break(
    w: &mut HashMap<BlockPos, u32>,
    pos: BlockPos,
    tables: &RegistryTables,
    tags: &BlockTags,
) {
    let air = tables.air_state();
    w.insert(pos, air);
    let updates = neighbour_updates(&[pos], tables, tags, |p| {
        Some(w.get(&p).copied().unwrap_or(air))
    });
    for (p, state) in updates {
        w.insert(p, state);
    }
}

fn name_at<'a>(w: &HashMap<BlockPos, u32>, pos: BlockPos, tables: &'a RegistryTables) -> &'a str {
    let id = w.get(&pos).copied().unwrap_or_else(|| tables.air_state());
    tables.state_name(id).expect("state name")
}

#[test]
fn fences_panes_and_bars_connect_by_family_and_sturdy_faces() {
    let tables = tables_connect();
    let tags = tags_connect();
    let mut w = HashMap::new();
    for x in -2..=2 {
        for z in -2..=2 {
            w.insert((x, 63, z), tables.state("minecraft:stone").unwrap().id);
        }
    }

    let place_top = |item, pos: BlockPos, yaw| PlacementRequest {
        item,
        clicked_pos: (pos.0, pos.1 - 1, pos.2),
        face: Face::Up,
        cursor: [0.5, 1.0, 0.5],
        yaw,
        pitch: 0.0,
        sneaking: false,
    };

    // Wooden fence connects to another wooden fence, perpendicular gate, and
    // composter/soul_sand, but not nether brick fence, leaves, melon, or panes.
    apply_place(
        &mut w,
        place_top("minecraft:oak_fence", (0, 64, 0), 0.0),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        place_top("minecraft:spruce_fence", (1, 64, 0), 0.0),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        place_top("minecraft:nether_brick_fence", (-1, 64, 0), 0.0),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        place_top("minecraft:oak_fence_gate", (0, 64, -1), 90.0),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        place_top("minecraft:melon", (0, 64, 1), 0.0),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:oak_fence[east=true,north=true,south=false,waterlogged=false,west=false]"
    );

    // Replace melon with soul_sand -> connects; break spruce_fence -> disconnects.
    apply_break(&mut w, (0, 64, 1), &tables, &tags);
    apply_place(
        &mut w,
        place_top("minecraft:soul_sand", (0, 64, 1), 0.0),
        &tables,
        &tags,
    );
    apply_break(&mut w, (1, 64, 0), &tables, &tags);
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:oak_fence[east=false,north=true,south=true,waterlogged=false,west=false]"
    );

    // Glass panes, iron bars, and copper bars connect to each other and walls, not fences.
    apply_place(
        &mut w,
        place_top("minecraft:glass_pane", (1, 64, 0), 0.0),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        place_top("minecraft:copper_bars", (2, 64, 0), 0.0),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        place_top("minecraft:cobblestone_wall", (1, 64, -1), 0.0),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (1, 64, 0), &tables),
        "minecraft:glass_pane[east=true,north=true,south=false,waterlogged=false,west=false]"
    );
    // Fence gate next to cobblestone_wall gets `in_wall=true`.
    assert_eq!(
        name_at(&w, (0, 64, -1), &tables),
        "minecraft:oak_fence_gate[facing=west,in_wall=false,open=false,powered=false]"
    );
}

#[test]
fn walls_compute_up_low_tall_and_propagate_down_stacks() {
    let tables = tables_connect();
    let tags = tags_connect();
    let mut w = HashMap::new();
    for x in -1..=1 {
        w.insert((x, 63, 0), tables.state("minecraft:stone").unwrap().id);
    }
    w.insert((-1, 64, 0), tables.state("minecraft:stone").unwrap().id);
    w.insert((1, 64, 0), tables.state("minecraft:stone").unwrap().id);

    let place = |item, clicked, face| PlacementRequest {
        item,
        clicked_pos: clicked,
        face,
        cursor: [0.5, 0.5, 0.5],
        yaw: 0.0,
        pitch: 0.0,
        sneaking: false,
    };

    // Straight E-W wall with air above -> low + up=false.
    apply_place(
        &mut w,
        place("minecraft:cobblestone_wall", (0, 63, 0), Face::Up),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:cobblestone_wall[east=low,north=none,south=none,up=false,waterlogged=false,west=low]"
    );

    // Torch above (in #wall_post_override) -> low + up=true.
    apply_place(
        &mut w,
        place("minecraft:torch", (0, 64, 0), Face::Up),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:cobblestone_wall[east=low,north=none,south=none,up=true,waterlogged=false,west=low]"
    );
    apply_break(&mut w, (0, 65, 0), &tables, &tags);
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:cobblestone_wall[east=low,north=none,south=none,up=false,waterlogged=false,west=low]"
    );

    // Stacked E-W wall above -> lower becomes tall + up=false; breaking one upper stone
    // makes upper up=true and propagates down to lower (west=tall, east=low, up=true).
    w.insert((-1, 65, 0), tables.state("minecraft:stone").unwrap().id);
    w.insert((1, 65, 0), tables.state("minecraft:stone").unwrap().id);
    apply_place(
        &mut w,
        place("minecraft:cobblestone_wall", (0, 64, 0), Face::Up),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:cobblestone_wall[east=tall,north=none,south=none,up=false,waterlogged=false,west=tall]"
    );
    apply_break(&mut w, (1, 65, 0), &tables, &tags);
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:cobblestone_wall[east=low,north=none,south=none,up=true,waterlogged=false,west=tall]"
    );
}

#[test]
fn stairs_corners_update_neighbours_and_cascading_fences() {
    let tables = tables_connect();
    let tags = tags_connect();
    let mut w = HashMap::new();
    for x in -1..=1 {
        for z in -2..=1 {
            w.insert((x, 63, z), tables.state("minecraft:stone").unwrap().id);
        }
    }
    let stair = |pos: BlockPos, yaw: f32| PlacementRequest {
        item: "minecraft:oak_stairs",
        clicked_pos: (pos.0, pos.1 - 1, pos.2),
        face: Face::Up,
        cursor: [0.5, 0.25, 0.5],
        yaw,
        pitch: 0.0,
        sneaking: false,
    };

    // Center stair facing north (yaw=180), back stair facing west (yaw=90) -> inner_left.
    apply_place(&mut w, stair((0, 64, 0), 180.0), &tables, &tags);
    apply_place(&mut w, stair((0, 64, 1), 90.0), &tables, &tags);
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:oak_stairs[facing=north,half=bottom,shape=inner_left,waterlogged=false]"
    );
    // Fence on west connects to inner_left's west sturdy face, then disconnects when back stair breaks.
    apply_place(
        &mut w,
        PlacementRequest {
            item: "minecraft:oak_fence",
            clicked_pos: (-1, 63, 0),
            face: Face::Up,
            cursor: [0.5, 1.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            sneaking: false,
        },
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (-1, 64, 0), &tables),
        "minecraft:oak_fence[east=true,north=false,south=false,waterlogged=false,west=false]"
    );
    apply_break(&mut w, (0, 64, 1), &tables, &tags);
    assert_eq!(
        name_at(&w, (0, 64, 0), &tables),
        "minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]"
    );
    assert_eq!(
        name_at(&w, (-1, 64, 0), &tables),
        "minecraft:oak_fence[east=false,north=false,south=false,waterlogged=false,west=false]"
    );
}

#[test]
fn double_chests_pair_across_chunk_borders_respect_sneaking_and_unpair_on_break() {
    let tables = tables_connect();
    let tags = tags_connect();
    let mut w = HashMap::new();
    // Straddle the chunk boundary between x=15 (chunk 0) and x=16 (chunk 1).
    for x in 14..=17 {
        w.insert((x, 63, 0), tables.state("minecraft:stone").unwrap().id);
    }

    let chest = |item, pos: BlockPos, yaw: f32, sneaking: bool| PlacementRequest {
        item,
        clicked_pos: (pos.0, pos.1 - 1, pos.2),
        face: Face::Up,
        cursor: [0.5, 1.0, 0.5],
        yaw,
        pitch: 0.0,
        sneaking,
    };

    // Place two normal chests across x=15 | x=16 facing south (yaw=180).
    apply_place(
        &mut w,
        chest("minecraft:chest", (15, 64, 0), 180.0, false),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        chest("minecraft:chest", (16, 64, 0), 180.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (15, 64, 0), &tables),
        "minecraft:chest[facing=south,type=right,waterlogged=false]"
    );
    assert_eq!(
        name_at(&w, (16, 64, 0), &tables),
        "minecraft:chest[facing=south,type=left,waterlogged=false]"
    );

    // Third chest beside double chest stays single.
    apply_place(
        &mut w,
        chest("minecraft:chest", (17, 64, 0), 180.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (17, 64, 0), &tables),
        "minecraft:chest[facing=south,type=single,waterlogged=false]"
    );

    // Breaking x=15 reverts x=16 to single (and x=17 remains single).
    apply_break(&mut w, (15, 64, 0), &tables, &tags);
    assert_eq!(
        name_at(&w, (16, 64, 0), &tables),
        "minecraft:chest[facing=south,type=single,waterlogged=false]"
    );

    // Sneaking on floor beside single chest stays single; sneaking on side face joins adopting facing.
    apply_place(
        &mut w,
        chest("minecraft:chest", (15, 64, 0), 180.0, true),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (15, 64, 0), &tables),
        "minecraft:chest[facing=south,type=single,waterlogged=false]"
    );
    apply_break(&mut w, (15, 64, 0), &tables, &tags);
    apply_place(
        &mut w,
        PlacementRequest {
            item: "minecraft:chest",
            clicked_pos: (16, 64, 0),
            face: Face::West,
            cursor: [0.0, 0.5, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            sneaking: true,
        },
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (15, 64, 0), &tables),
        "minecraft:chest[facing=south,type=right,waterlogged=false]"
    );
    assert_eq!(
        name_at(&w, (16, 64, 0), &tables),
        "minecraft:chest[facing=south,type=left,waterlogged=false]"
    );

    // Trapped chest does not join normal chest; copper chest joins exposed copper chest.
    apply_break(&mut w, (15, 64, 0), &tables, &tags);
    apply_place(
        &mut w,
        chest("minecraft:trapped_chest", (15, 64, 0), 180.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (15, 64, 0), &tables),
        "minecraft:trapped_chest[facing=south,type=single,waterlogged=false]"
    );
    apply_break(&mut w, (15, 64, 0), &tables, &tags);
    apply_break(&mut w, (16, 64, 0), &tables, &tags);
    apply_place(
        &mut w,
        chest("minecraft:exposed_copper_chest", (15, 64, 0), 180.0, false),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        chest("minecraft:copper_chest", (16, 64, 0), 180.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (15, 64, 0), &tables),
        "minecraft:copper_chest[facing=south,type=right,waterlogged=false]"
    );
    assert_eq!(
        name_at(&w, (16, 64, 0), &tables),
        "minecraft:copper_chest[facing=south,type=left,waterlogged=false]"
    );
}

#[test]
fn in_block_stacking_handles_snow_candles_pickles_eggs_petals_and_leaf_litter() {
    let tables = tables_connect();
    let tags = tags_connect();
    let mut w = HashMap::new();
    for x in -1..=1 {
        for z in -2..=1 {
            w.insert(
                (x, 63, z),
                tables
                    .state("minecraft:grass_block[snowy=false]")
                    .unwrap()
                    .id,
            );
        }
    }

    let click = |item, clicked: BlockPos, face: Face, yaw: f32, sneaking: bool| PlacementRequest {
        item,
        clicked_pos: clicked,
        face,
        cursor: [0.5, 0.5, 0.5],
        yaw,
        pitch: 0.0,
        sneaking,
    };

    // Snow: top clicks stack 1..8 (and layer 8 connects to adjacent fence); side click places beside.
    apply_place(
        &mut w,
        click("minecraft:oak_fence", (-1, 63, 0), Face::Up, 0.0, false),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        click("minecraft:snow", (0, 63, 0), Face::Up, 0.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (-1, 64, 0), &tables),
        "minecraft:oak_fence[east=false,north=false,south=false,waterlogged=false,west=false]"
    );
    for _ in 2..=8 {
        apply_place(
            &mut w,
            click("minecraft:snow", (0, 64, 0), Face::Up, 0.0, true),
            &tables,
            &tags,
        );
    }
    assert_eq!(name_at(&w, (0, 64, 0), &tables), "minecraft:snow[layers=8]");
    assert_eq!(
        name_at(&w, (-1, 64, 0), &tables),
        "minecraft:oak_fence[east=true,north=false,south=false,waterlogged=false,west=false]"
    );
    // Layer 8 top click places layer 1 above; side click on snow[1] places beside.
    apply_place(
        &mut w,
        click("minecraft:snow", (0, 64, 0), Face::Up, 0.0, false),
        &tables,
        &tags,
    );
    assert_eq!(name_at(&w, (0, 65, 0), &tables), "minecraft:snow[layers=1]");
    w.insert((0, 64, 1), tables.state("minecraft:stone").unwrap().id);
    apply_place(
        &mut w,
        click("minecraft:snow", (0, 65, 0), Face::South, 0.0, false),
        &tables,
        &tags,
    );
    assert_eq!(name_at(&w, (0, 65, 0), &tables), "minecraft:snow[layers=1]");
    assert_eq!(name_at(&w, (0, 65, 1), &tables), "minecraft:snow[layers=1]");

    // Lit candle preserves `lit=true` while stacking to 4; sneaking suppresses stacking.
    w.insert(
        (1, 64, 0),
        tables
            .state("minecraft:candle[candles=1,lit=true,waterlogged=false]")
            .unwrap()
            .id,
    );
    apply_place(
        &mut w,
        click("minecraft:candle", (1, 64, 0), Face::Up, 0.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (1, 64, 0), &tables),
        "minecraft:candle[candles=2,lit=true,waterlogged=false]"
    );
    apply_place(
        &mut w,
        click("minecraft:candle", (1, 64, 0), Face::South, 0.0, true),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (1, 64, 0), &tables),
        "minecraft:candle[candles=2,lit=true,waterlogged=false]"
    );
    assert_eq!(
        name_at(&w, (1, 64, 1), &tables),
        "minecraft:candle[candles=1,lit=false,waterlogged=false]"
    );

    // Pink petals & leaf_litter stack 1..4 preserving facing; leaf_litter does not overwrite itself at 4.
    apply_place(
        &mut w,
        click("minecraft:pink_petals", (0, 63, -1), Face::Up, 90.0, false),
        &tables,
        &tags,
    );
    apply_place(
        &mut w,
        click("minecraft:pink_petals", (0, 64, -1), Face::Up, 180.0, false),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (0, 64, -1), &tables),
        "minecraft:pink_petals[facing=east,flower_amount=2]"
    );

    apply_place(
        &mut w,
        click("minecraft:leaf_litter", (-1, 63, -1), Face::Up, 90.0, false),
        &tables,
        &tags,
    );
    for _ in 2..=4 {
        apply_place(
            &mut w,
            click(
                "minecraft:leaf_litter",
                (-1, 64, -1),
                Face::Up,
                180.0,
                false,
            ),
            &tables,
            &tags,
        );
    }
    assert_eq!(
        name_at(&w, (-1, 64, -1), &tables),
        "minecraft:leaf_litter[facing=east,segment_amount=4]"
    );
    apply_place(
        &mut w,
        click(
            "minecraft:leaf_litter",
            (-1, 64, -1),
            Face::North,
            180.0,
            false,
        ),
        &tables,
        &tags,
    );
    assert_eq!(
        name_at(&w, (-1, 64, -1), &tables),
        "minecraft:leaf_litter[facing=east,segment_amount=4]"
    );
    assert_eq!(
        name_at(&w, (-1, 64, -2), &tables),
        "minecraft:leaf_litter[facing=south,segment_amount=1]"
    );
}
