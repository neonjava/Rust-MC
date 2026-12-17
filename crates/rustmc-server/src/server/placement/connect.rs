//! Neighbour-connection rules for fences, walls, glass panes, iron/copper bars,
//! fence gates, stair corners, and double chests.
//!
//! Why: block states for connectable blocks depend on their neighbours and must
//! stay in sync whenever any adjacent block is placed, broken, or toggled,
//! including across chunk borders.
//! Done:
//! - Measured sturdy horizontal side faces for all 1,286 Java 26.3 blocks
//!   (full blocks minus connection exceptions, plus directional sturdy faces
//!   on stairs, doors, trapdoors, shelves, extended pistons, piston heads,
//!   double slabs, and 8-layer snow).
//! - Wooden fences, nether brick fences, glass panes, iron/copper bars,
//!   fence gates (`in_wall`), walls (`none`/`low`/`tall` and `up`),
//!   stair corner shapes (`straight`, `inner_*`, `outer_*`), and double chests
//!   (`chest`, `trapped_chest`, `#minecraft:copper_chests`, sneaking override,
//!   and reverting to `single` when a partner breaks).
//! - Bounded neighbour-update worklist for place, break, and door/trapdoor/gate
//!   toggle events.
//!
//! Not done: redstone wire neighbour shapes, chorus plant connections, and
//! mushroom block faces.
//!
//! Sources: measured against the official 26.3 server (docs/PROVENANCE.md,
//! block placement); official 26.3 `reports/blocks.json` and
//! `data/minecraft/tags/block/` (`fences`, `wooden_fences`, `fence_gates`,
//! `walls`, `wall_post_override`, `bars`, `stairs`, `doors`, `trapdoors`,
//! `slabs`, `leaves`, `shulker_boxes`, `copper_chests`, `wool_carpets`).

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::double::is_full_block;
use super::single::horizontal_from_yaw;
use super::{BlockPos, Face, PlacementRequest, lookup_state, parse_state_key};
use crate::chunk_adapter::RegistryTables;
use crate::vanilla::feature::BlockTags;

/// Upper bound on neighbour-connection updates triggered by a single edit.
const MAX_NEIGHBOUR_UPDATES: usize = 256;

/// All four horizontal directions in compass order.
const HORIZONTAL: [Face; 4] = [Face::North, Face::South, Face::West, Face::East];

/// All six face directions for seeding neighbour updates.
const ALL_FACES: [Face; 6] = [
    Face::Down,
    Face::Up,
    Face::North,
    Face::South,
    Face::West,
    Face::East,
];

/// Parses a horizontal direction property value (`north`/`south`/`west`/`east`).
fn parse_horizontal(value: &str) -> Option<Face> {
    Some(match value {
        "north" => Face::North,
        "south" => Face::South,
        "west" => Face::West,
        "east" => Face::East,
        _ => return None,
    })
}

/// Parses any of the six direction property values.
fn parse_face(value: &str) -> Option<Face> {
    Some(match value {
        "down" => Face::Down,
        "up" => Face::Up,
        _ => parse_horizontal(value)?,
    })
}

/// Whether `block` is a glass pane or metal bar (`#minecraft:bars` or `*_glass_pane`).
fn is_pane_or_bar(block: &str, tags: &BlockTags) -> bool {
    tags.contains("minecraft:bars", block) || block.ends_with("glass_pane")
}

/// Whether `block` is a chest that can pair into a double chest.
pub(super) fn is_chest(block: &str, tags: &BlockTags) -> bool {
    matches!(block, "minecraft:chest" | "minecraft:trapped_chest")
        || tags.contains("minecraft:copper_chests", block)
}

/// Whether two chest block names can form a double chest together.
fn chests_compatible(a: &str, b: &str, tags: &BlockTags) -> bool {
    a == b
        || (tags.contains("minecraft:copper_chests", a)
            && tags.contains("minecraft:copper_chests", b))
}

/// Oxidation rank (`0..=3`) and waxed flag for a `#minecraft:copper_chests` block.
fn copper_chest_stage(block: &str) -> Option<(u8, bool)> {
    let name = block.strip_prefix("minecraft:")?;
    let (waxed, rest) = match name.strip_prefix("waxed_") {
        Some(stripped) => (true, stripped),
        None => (false, name),
    };
    let stage = match rest {
        "copper_chest" => 0,
        "exposed_copper_chest" => 1,
        "weathered_copper_chest" => 2,
        "oxidized_copper_chest" => 3,
        _ => return None,
    };
    Some((stage, waxed))
}

/// Joins two copper chest variants using the measured 26.3 rule: minimum
/// oxidation stage and unwaxed if either chest is unwaxed.
fn merged_copper_chest(a: &str, b: &str) -> Option<&'static str> {
    let (stage_a, waxed_a) = copper_chest_stage(a)?;
    let (stage_b, waxed_b) = copper_chest_stage(b)?;
    let stage = stage_a.min(stage_b);
    let waxed = waxed_a && waxed_b;
    Some(match (waxed, stage) {
        (false, 0) => "minecraft:copper_chest",
        (false, 1) => "minecraft:exposed_copper_chest",
        (false, 2) => "minecraft:weathered_copper_chest",
        (false, _) => "minecraft:oxidized_copper_chest",
        (true, 0) => "minecraft:waxed_copper_chest",
        (true, 1) => "minecraft:waxed_exposed_copper_chest",
        (true, 2) => "minecraft:waxed_weathered_copper_chest",
        (true, _) => "minecraft:waxed_oxidized_copper_chest",
    })
}

/// Resolves chest `facing`, `type` (`single`/`left`/`right`), and joined copper
/// chest variant when placing a chest at `target_pos`.
pub(super) fn apply_chest_placement(
    block: &mut String,
    props: &mut BTreeMap<String, String>,
    target_pos: BlockPos,
    request: &PlacementRequest<'_>,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) {
    if !is_chest(block, tags) {
        return;
    }
    let key_at = |pos: BlockPos| block_at(pos).and_then(|id| tables.state_name(id));
    let mut facing = horizontal_from_yaw(request.yaw).opposite();
    let mut chest_type = "single";

    if request.sneaking {
        // Sneaking only joins when clicking a horizontal side perpendicular to
        // an existing compatible single chest, adopting its facing.
        if request.face.is_horizontal()
            && let Some(clicked_key) = key_at(request.clicked_pos)
        {
            let (nbr_block, nbr_props) = parse_state_key(clicked_key);
            if chests_compatible(block, nbr_block, tags)
                && nbr_props.get("type").copied() == Some("single")
                && let Some(nbr_facing) =
                    nbr_props.get("facing").copied().and_then(parse_horizontal)
            {
                if request.face == nbr_facing.counter_clockwise() {
                    facing = nbr_facing;
                    chest_type = "left";
                    if let Some(joined) = merged_copper_chest(block, nbr_block) {
                        *block = joined.to_owned();
                    }
                } else if request.face == nbr_facing.clockwise() {
                    facing = nbr_facing;
                    chest_type = "right";
                    if let Some(joined) = merged_copper_chest(block, nbr_block) {
                        *block = joined.to_owned();
                    }
                }
            }
        }
    } else {
        // Not sneaking: check clockwise first (new becomes `left`), then
        // counter-clockwise (new becomes `right`), matching official tie-breaking.
        let candidates = [
            (facing.clockwise(), "left"),
            (facing.counter_clockwise(), "right"),
        ];
        for (side, next_type) in candidates {
            if let Some(nbr_key) = key_at(side.step(target_pos)) {
                let (nbr_block, nbr_props) = parse_state_key(nbr_key);
                if chests_compatible(block, nbr_block, tags)
                    && nbr_props.get("type").copied() == Some("single")
                    && nbr_props.get("facing").copied() == Some(facing.as_str())
                {
                    chest_type = next_type;
                    if let Some(joined) = merged_copper_chest(block, nbr_block) {
                        *block = joined.to_owned();
                    }
                    break;
                }
            }
        }
    }

    props.insert("facing".to_owned(), facing.as_str().to_owned());
    props.insert("type".to_owned(), chest_type.to_owned());
}

/// Whether `block` is explicitly excluded from fence, wall, pane, and bar
/// connections even when it fills its cell.
fn is_connection_exception(block: &str, tags: &BlockTags) -> bool {
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    tags.contains("minecraft:leaves", block)
        || tags.contains("minecraft:shulker_boxes", block)
        || matches!(
            name,
            "barrier"
                | "melon"
                | "pumpkin"
                | "carved_pumpkin"
                | "jack_o_lantern"
                | "chorus_flower"
                | "chorus_plant"
        )
}

/// Whether `state_key` presents a sturdy horizontal face on `side` (facing out
/// towards a neighbouring fence, wall, pane, or bar).
pub(super) fn has_sturdy_side_face(state_key: &str, side: Face, tags: &BlockTags) -> bool {
    if !side.is_horizontal() {
        return false;
    }
    let (block, props) = parse_state_key(state_key);
    if is_connection_exception(block, tags) {
        return false;
    }
    let name = block.strip_prefix("minecraft:").unwrap_or(block);

    // Directional sturdy faces measured against official 26.3.
    if tags.contains("minecraft:stairs", block) {
        let Some(facing) = props.get("facing").copied().and_then(parse_horizontal) else {
            return false;
        };
        return match props.get("shape").copied().unwrap_or("straight") {
            "straight" => side == facing,
            "inner_left" => side == facing || side == facing.counter_clockwise(),
            "inner_right" => side == facing || side == facing.clockwise(),
            _ => false,
        };
    }
    if tags.contains("minecraft:doors", block) {
        let Some(facing) = props.get("facing").copied().and_then(parse_horizontal) else {
            return false;
        };
        let open = props.get("open").copied() == Some("true");
        if !open {
            return side == facing.opposite();
        }
        return if props.get("hinge").copied() == Some("right") {
            side == facing.clockwise()
        } else {
            side == facing.counter_clockwise()
        };
    }
    if tags.contains("minecraft:trapdoors", block) {
        if props.get("open").copied() != Some("true") {
            return false;
        }
        return props
            .get("facing")
            .copied()
            .and_then(parse_horizontal)
            .is_some_and(|facing| side == facing.opposite());
    }
    if name.ends_with("_shelf") {
        return props
            .get("facing")
            .copied()
            .and_then(parse_horizontal)
            .is_some_and(|facing| side == facing.opposite());
    }
    if matches!(name, "piston" | "sticky_piston") && props.get("extended").copied() == Some("true")
    {
        return props
            .get("facing")
            .copied()
            .and_then(parse_face)
            .is_some_and(|facing| facing.is_horizontal() && side == facing.opposite());
    }
    if name == "piston_head" {
        return props
            .get("facing")
            .copied()
            .and_then(parse_face)
            .is_some_and(|facing| facing.is_horizontal() && side == facing);
    }

    // Blocks whose four side faces are full 16x16 even when their collision/top is not.
    if matches!(name, "composter" | "mud" | "soul_sand")
        || (name == "snow" && props.get("layers").copied() == Some("8"))
    {
        return true;
    }

    is_full_block(state_key, tags)
}

/// Whether `nbr_key` is a fence gate aligned perpendicular to `dir`.
fn is_perpendicular_fence_gate(nbr_key: &str, dir: Face, tags: &BlockTags) -> bool {
    let (block, props) = parse_state_key(nbr_key);
    tags.contains("minecraft:fence_gates", block)
        && props
            .get("facing")
            .copied()
            .and_then(parse_horizontal)
            .is_some_and(|facing| facing.axis() != dir.axis())
}

/// Whether a fence of type `self_block` connects in horizontal direction `dir`
/// to `nbr_key`.
fn fence_connects_to(self_block: &str, nbr_key: &str, dir: Face, tags: &BlockTags) -> bool {
    let (nbr_block, _) = parse_state_key(nbr_key);
    let same_fence_family = (tags.contains("minecraft:wooden_fences", self_block)
        && tags.contains("minecraft:wooden_fences", nbr_block))
        || (self_block == "minecraft:nether_brick_fence"
            && nbr_block == "minecraft:nether_brick_fence");
    same_fence_family
        || is_perpendicular_fence_gate(nbr_key, dir, tags)
        || has_sturdy_side_face(nbr_key, dir.opposite(), tags)
}

/// Whether a glass pane or bar connects in horizontal direction `dir` to `nbr_key`.
fn pane_connects_to(nbr_key: &str, dir: Face, tags: &BlockTags) -> bool {
    let (nbr_block, _) = parse_state_key(nbr_key);
    is_pane_or_bar(nbr_block, tags)
        || tags.contains("minecraft:walls", nbr_block)
        || has_sturdy_side_face(nbr_key, dir.opposite(), tags)
}

/// Whether a wall connects in horizontal direction `dir` to `nbr_key`.
fn wall_connects_to(nbr_key: &str, dir: Face, tags: &BlockTags) -> bool {
    let (nbr_block, _) = parse_state_key(nbr_key);
    tags.contains("minecraft:walls", nbr_block)
        || is_pane_or_bar(nbr_block, tags)
        || is_perpendicular_fence_gate(nbr_key, dir, tags)
        || has_sturdy_side_face(nbr_key, dir.opposite(), tags)
}

/// Bottom-footprint summary of the block directly above a wall, used to decide
/// `low` vs `tall` arms and whether `up` must be `true`.
#[derive(Debug, Clone, Copy, Default)]
struct WallAboveCoverage {
    /// Forces the centre post (`up=true`), e.g. `#minecraft:wall_post_override`
    /// or an upper wall with `up=true`.
    force_post: bool,
    /// Block above occupies the centre post footprint at `y=0`.
    touches_center: bool,
    /// Block above covers the wall's arm strip in `[North, South, West, East]`.
    arms: [bool; 4],
}

/// Classifies the block directly above a wall based on our measured 26.3 table.
fn wall_above_coverage(above_key: Option<&str>, tags: &BlockTags) -> WallAboveCoverage {
    let Some(key) = above_key else {
        return WallAboveCoverage::default();
    };
    let (block, props) = parse_state_key(key);
    let name = block.strip_prefix("minecraft:").unwrap_or(block);

    if matches!(name, "air" | "cave_air" | "void_air" | "water" | "lava")
        || tags.contains("minecraft:replaceable", block)
    {
        return WallAboveCoverage::default();
    }

    if tags.contains("minecraft:wall_post_override", block) {
        return WallAboveCoverage {
            force_post: true,
            touches_center: true,
            arms: [false; 4],
        };
    }

    // Upper wall: covers each arm where upper != none, and forces post if upper up=true.
    if tags.contains("minecraft:walls", block) {
        let arms = [
            props.get("north").copied().is_some_and(|v| v != "none"),
            props.get("south").copied().is_some_and(|v| v != "none"),
            props.get("west").copied().is_some_and(|v| v != "none"),
            props.get("east").copied().is_some_and(|v| v != "none"),
        ];
        let upper_up = props.get("up").copied() == Some("true");
        return WallAboveCoverage {
            force_post: upper_up,
            touches_center: upper_up || arms.iter().any(|&a| a),
            arms,
        };
    }

    // Upper fence, pane, or bar: covers connected arms and always touches centre.
    if tags.contains("minecraft:fences", block) || is_pane_or_bar(block, tags) {
        let arms = [
            props.get("north").copied() == Some("true"),
            props.get("south").copied() == Some("true"),
            props.get("west").copied() == Some("true"),
            props.get("east").copied() == Some("true"),
        ];
        return WallAboveCoverage {
            force_post: false,
            touches_center: true,
            arms,
        };
    }

    // Fence gate: closed covers the two perpendicular arms; open leaves the cell clear.
    if tags.contains("minecraft:fence_gates", block) {
        if props.get("open").copied() == Some("true") {
            return WallAboveCoverage::default();
        }
        let arms = match props.get("facing").copied().and_then(parse_horizontal) {
            Some(Face::North | Face::South) => [false, false, true, true],
            Some(Face::West | Face::East) => [true, true, false, false],
            _ => [false; 4],
        };
        return WallAboveCoverage {
            force_post: false,
            touches_center: true,
            arms,
        };
    }

    // Blocks that never touch the wall top at y=0 (or have empty collision at y=0).
    if tags.contains("minecraft:doors", block)
        || tags.contains("minecraft:buttons", block)
        || name == "lever"
        || name.ends_with("_wall_torch")
        || name == "wall_torch"
        || tags.contains("minecraft:wall_signs", block)
        || tags.contains("minecraft:wall_hanging_signs", block)
        || name.ends_with("_wall_banner")
        || name.ends_with("_wall_skull")
        || name.ends_with("_wall_head")
        || matches!(name, "ladder" | "vine" | "tripwire_hook" | "sculk_vein")
    {
        return WallAboveCoverage::default();
    }

    // Slabs: bottom/double cover all 4 arms; top leaves bottom open.
    if tags.contains("minecraft:slabs", block) {
        let covers = matches!(props.get("type").copied(), Some("bottom" | "double"));
        return WallAboveCoverage {
            force_post: false,
            touches_center: covers,
            arms: [covers; 4],
        };
    }

    // Stairs: bottom covers all 4 arms; top leaves bottom open.
    if tags.contains("minecraft:stairs", block) {
        let covers = props.get("half").copied() == Some("bottom");
        return WallAboveCoverage {
            force_post: false,
            touches_center: covers,
            arms: [covers; 4],
        };
    }

    // Trapdoors: bottom closed covers all 4 arms; top or open leaves bottom open.
    if tags.contains("minecraft:trapdoors", block) {
        let covers = props.get("open").copied() != Some("true")
            && props.get("half").copied() == Some("bottom");
        return WallAboveCoverage {
            force_post: false,
            touches_center: covers,
            arms: [covers; 4],
        };
    }

    // Carpets cover the whole bottom face.
    if tags.contains("minecraft:wool_carpets", block)
        || matches!(name, "moss_carpet" | "pale_moss_carpet")
    {
        return WallAboveCoverage {
            force_post: false,
            touches_center: true,
            arms: [true; 4],
        };
    }

    // Full bottom face blocks (full cubes, leaves, glass, double slabs, etc.).
    if is_full_block(key, tags)
        || matches!(
            name,
            "composter"
                | "mud"
                | "soul_sand"
                | "farmland"
                | "dirt_path"
                | "honey_block"
                | "daylight_detector"
                | "enchanting_table"
                | "end_portal_frame"
                | "stonecutter"
                | "lectern"
                | "campfire"
                | "soul_campfire"
                | "sculk_sensor"
                | "calibrated_sculk_sensor"
        )
        || tags.contains("minecraft:beds", block)
        || tags.contains("minecraft:cauldrons", block)
    {
        return WallAboveCoverage {
            force_post: false,
            touches_center: true,
            arms: [true; 4],
        };
    }

    // Narrow / inset blocks resting on the wall (lanterns, chains, rods, chests,
    // hoppers, pots, candles, skulls, anvils, bells, grindstones, etc.): touch
    // the centre post without reaching the outer edges of the wall arms.
    if name.ends_with("lantern") && props.get("hanging").copied() == Some("true") {
        return WallAboveCoverage::default();
    }
    if name.ends_with("chain") && props.get("axis").copied() != Some("y") {
        return WallAboveCoverage::default();
    }
    if name.ends_with("lantern")
        || name.ends_with("chain")
        || name == "end_rod"
        || name.ends_with("lightning_rod")
        || name == "flower_pot"
        || name.starts_with("potted_")
        || tags.contains("minecraft:candles", block)
        || is_chest(block, tags)
        || matches!(
            name,
            "ender_chest"
                | "hopper"
                | "brewing_stand"
                | "bell"
                | "grindstone"
                | "dragon_egg"
                | "heavy_core"
                | "decorated_pot"
                | "cactus"
                | "bamboo"
                | "cake"
                | "sniffer_egg"
                | "turtle_egg"
        )
        || tags.contains("minecraft:anvil", block)
        || name.ends_with("_skull")
        || name.ends_with("_head")
    {
        return WallAboveCoverage {
            force_post: false,
            touches_center: true,
            arms: [false; 4],
        };
    }

    WallAboveCoverage::default()
}

/// Computes the `shape` property (`straight`, `outer_left`, `outer_right`,
/// `inner_left`, `inner_right`) for a stair at `pos` with `facing` and `half`.
fn compute_stair_shape(
    pos: BlockPos,
    facing: Face,
    half: &str,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> &'static str {
    let stair_at = |at: BlockPos| -> Option<(Face, &str)> {
        let key = block_at(at).and_then(|id| tables.state_name(id))?;
        let (block, props) = parse_state_key(key);
        if !tags.contains("minecraft:stairs", block) {
            return None;
        }
        let nbr_facing = props.get("facing").copied().and_then(parse_horizontal)?;
        let nbr_half = props.get("half").copied()?;
        Some((nbr_facing, nbr_half))
    };

    let same_orientation =
        |at: BlockPos| -> bool { stair_at(at).is_some_and(|(nf, nh)| nf == facing && nh == half) };

    // 1. Front neighbour has priority: forms an outer corner if perpendicular
    //    with the same half and not guarded on the opposite side.
    if let Some((front_facing, front_half)) = stair_at(facing.step(pos))
        && front_half == half
        && front_facing.axis() != facing.axis()
        && !same_orientation(front_facing.opposite().step(pos))
    {
        return if front_facing == facing.counter_clockwise() {
            "outer_left"
        } else {
            "outer_right"
        };
    }

    // 2. Back neighbour: forms an inner corner if perpendicular with the same
    //    half and not guarded on that side.
    if let Some((back_facing, back_half)) = stair_at(facing.opposite().step(pos))
        && back_half == half
        && back_facing.axis() != facing.axis()
        && !same_orientation(back_facing.step(pos))
    {
        return if back_facing == facing.counter_clockwise() {
            "inner_left"
        } else {
            "inner_right"
        };
    }

    "straight"
}

/// Recomputes the connected state of the block at `pos` (currently `state_id`),
/// returning `Some(new_id)` if its state changes.
fn recompute_block(
    pos: BlockPos,
    state_id: u32,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> Option<u32> {
    let key = tables.state_name(state_id)?;
    let (block, borrowed) = parse_state_key(key);
    let key_at = |at: BlockPos| block_at(at).and_then(|id| tables.state_name(id));

    let owned_props = || -> BTreeMap<String, String> {
        borrowed
            .iter()
            .map(|(&k, &v)| (k.to_owned(), v.to_owned()))
            .collect()
    };

    // 1. Fences
    if tags.contains("minecraft:fences", block) {
        let mut props = owned_props();
        for dir in HORIZONTAL {
            let conn =
                key_at(dir.step(pos)).is_some_and(|nbr| fence_connects_to(block, nbr, dir, tags));
            props.insert(
                dir.as_str().to_owned(),
                if conn { "true" } else { "false" }.to_owned(),
            );
        }
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 2. Glass panes and iron/copper bars
    if is_pane_or_bar(block, tags) {
        let mut props = owned_props();
        for dir in HORIZONTAL {
            let conn = key_at(dir.step(pos)).is_some_and(|nbr| pane_connects_to(nbr, dir, tags));
            props.insert(
                dir.as_str().to_owned(),
                if conn { "true" } else { "false" }.to_owned(),
            );
        }
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 3. Walls
    if tags.contains("minecraft:walls", block) {
        let conns = [
            key_at(Face::North.step(pos))
                .is_some_and(|nbr| wall_connects_to(nbr, Face::North, tags)),
            key_at(Face::South.step(pos))
                .is_some_and(|nbr| wall_connects_to(nbr, Face::South, tags)),
            key_at(Face::West.step(pos)).is_some_and(|nbr| wall_connects_to(nbr, Face::West, tags)),
            key_at(Face::East.step(pos)).is_some_and(|nbr| wall_connects_to(nbr, Face::East, tags)),
        ];
        let above = wall_above_coverage(key_at(Face::Up.step(pos)), tags);
        let side_val = |idx: usize| -> &'static str {
            if !conns[idx] {
                "none"
            } else if above.arms[idx] {
                "tall"
            } else {
                "low"
            }
        };
        let (n, s, w, e) = (side_val(0), side_val(1), side_val(2), side_val(3));
        let is_aligned = (conns[0] && conns[1] && !conns[2] && !conns[3])
            || (conns[2] && conns[3] && !conns[0] && !conns[1])
            || (conns[0] && conns[1] && conns[2] && conns[3]);
        let has_tall_line = (n == "tall" && s == "tall") || (w == "tall" && e == "tall");
        let up = if above.force_post || !is_aligned {
            true
        } else if above.touches_center {
            !has_tall_line
        } else {
            false
        };

        let mut props = owned_props();
        props.insert("north".to_owned(), n.to_owned());
        props.insert("south".to_owned(), s.to_owned());
        props.insert("west".to_owned(), w.to_owned());
        props.insert("east".to_owned(), e.to_owned());
        props.insert(
            "up".to_owned(),
            if up { "true" } else { "false" }.to_owned(),
        );
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 4. Fence gates (`in_wall`)
    if tags.contains("minecraft:fence_gates", block) {
        let facing = borrowed.get("facing").copied().and_then(parse_horizontal)?;
        let is_wall = |side: Face| {
            key_at(side.step(pos))
                .is_some_and(|nbr| tags.contains("minecraft:walls", parse_state_key(nbr).0))
        };
        let in_wall = is_wall(facing.clockwise()) || is_wall(facing.counter_clockwise());
        let mut props = owned_props();
        props.insert(
            "in_wall".to_owned(),
            if in_wall { "true" } else { "false" }.to_owned(),
        );
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 5. Stairs (`shape`)
    if tags.contains("minecraft:stairs", block) {
        let facing = borrowed.get("facing").copied().and_then(parse_horizontal)?;
        let half = borrowed.get("half").copied()?;
        let shape = compute_stair_shape(pos, facing, half, tables, tags, block_at);
        let mut props = owned_props();
        props.insert("shape".to_owned(), shape.to_owned());
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 6. Snowy ground (`grass_block`, `podzol`, `mycelium`) turns `snowy=true`
    //    under `#minecraft:snow` (`snow`, `snow_block`, `powder_snow`).
    if borrowed.contains_key("snowy") {
        let snowy = key_at(Face::Up.step(pos)).is_some_and(|above| {
            let ab = parse_state_key(above).0;
            tags.contains("minecraft:snow", ab)
                || matches!(
                    ab,
                    "minecraft:snow" | "minecraft:snow_block" | "minecraft:powder_snow"
                )
        });
        let mut props = owned_props();
        props.insert(
            "snowy".to_owned(),
            if snowy { "true" } else { "false" }.to_owned(),
        );
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 7. Leaves (`distance` 1..=7 from `#minecraft:logs`)
    if tags.contains("minecraft:leaves", block) && borrowed.contains_key("distance") {
        let mut best: u8 = 7;
        for face in ALL_FACES {
            if let Some(nbr_key) = key_at(face.step(pos)) {
                let (nb, np) = parse_state_key(nbr_key);
                let d = if tags.contains("minecraft:logs", nb) {
                    1
                } else if tags.contains("minecraft:leaves", nb) {
                    np.get("distance")
                        .and_then(|v| v.parse::<u8>().ok())
                        .map_or(7, |v| v.saturating_add(1).min(7))
                } else {
                    7
                };
                best = best.min(d);
            }
        }
        let mut props = owned_props();
        props.insert("distance".to_owned(), best.to_string());
        let next = lookup_state(tables, block, &props)?;
        return (next != state_id).then_some(next);
    }

    // 7. Double chests (joining partner on placement, reverting to `single` on break)
    if is_chest(block, tags) {
        let facing = borrowed.get("facing").copied().and_then(parse_horizontal)?;
        let cur_type = borrowed.get("type").copied()?;
        let mut next_block = block.to_owned();
        let next_type = match cur_type {
            "single" => {
                let cw_match = key_at(facing.clockwise().step(pos)).and_then(|nbr_key| {
                    let (nb, np) = parse_state_key(nbr_key);
                    (chests_compatible(block, nb, tags)
                        && np.get("facing").copied() == Some(facing.as_str())
                        && np.get("type").copied() == Some("right"))
                    .then_some(nb)
                });
                let ccw_match = key_at(facing.counter_clockwise().step(pos)).and_then(|nbr_key| {
                    let (nb, np) = parse_state_key(nbr_key);
                    (chests_compatible(block, nb, tags)
                        && np.get("facing").copied() == Some(facing.as_str())
                        && np.get("type").copied() == Some("left"))
                    .then_some(nb)
                });
                if let Some(nb) = cw_match {
                    if let Some(joined) = merged_copper_chest(block, nb) {
                        next_block = joined.to_owned();
                    }
                    "left"
                } else if let Some(nb) = ccw_match {
                    if let Some(joined) = merged_copper_chest(block, nb) {
                        next_block = joined.to_owned();
                    }
                    "right"
                } else {
                    "single"
                }
            }
            "left" => {
                let partner_ok = key_at(facing.clockwise().step(pos)).is_some_and(|nbr_key| {
                    let (nb, np) = parse_state_key(nbr_key);
                    chests_compatible(block, nb, tags)
                        && np.get("facing").copied() == Some(facing.as_str())
                        && np.get("type").copied() == Some("right")
                });
                if partner_ok { "left" } else { "single" }
            }
            "right" => {
                let partner_ok =
                    key_at(facing.counter_clockwise().step(pos)).is_some_and(|nbr_key| {
                        let (nb, np) = parse_state_key(nbr_key);
                        chests_compatible(block, nb, tags)
                            && np.get("facing").copied() == Some(facing.as_str())
                            && np.get("type").copied() == Some("left")
                    });
                if partner_ok { "right" } else { "single" }
            }
            _ => return None,
        };
        let mut props = owned_props();
        props.insert("type".to_owned(), next_type.to_owned());
        let next = lookup_state(tables, &next_block, &props)?;
        return (next != state_id).then_some(next);
    }

    None
}

/// Computes the initial connected state of a newly placed block (fences, walls,
/// panes, bars, fence gates, stairs) before it is written to the world.
pub(super) fn recompute_placed(
    pos: BlockPos,
    state_id: u32,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> u32 {
    if let Some(key) = tables.state_name(state_id) {
        let (block, _) = parse_state_key(key);
        // Chests already resolved their initial `facing`/`type` in `apply_chest_placement`.
        if is_chest(block, tags) {
            return state_id;
        }
    }
    recompute_block(pos, state_id, tables, tags, block_at).unwrap_or(state_id)
}

/// Computes all neighbour state updates caused by the blocks at `changed`
/// having already been written to the world store.
///
/// Propagates bounded secondary updates (for example, a wall above updating
/// a wall below, or a stair corner changing a neighbouring fence).
pub fn neighbour_updates(
    changed: &[BlockPos],
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: impl Fn(BlockPos) -> Option<u32>,
) -> Vec<(BlockPos, u32)> {
    let mut overlay: BTreeMap<BlockPos, u32> = BTreeMap::new();
    let mut queue: VecDeque<BlockPos> = VecDeque::new();
    let mut queued: HashSet<BlockPos> = HashSet::new();
    let mut order: Vec<BlockPos> = Vec::new();
    let mut seen_order: HashSet<BlockPos> = HashSet::new();

    for &origin in changed {
        for face in ALL_FACES {
            let nbr = face.step(origin);
            if !changed.contains(&nbr) && queued.insert(nbr) {
                queue.push_back(nbr);
            }
        }
    }

    let mut steps = 0usize;
    while let Some(pos) = queue.pop_front() {
        queued.remove(&pos);
        if steps >= MAX_NEIGHBOUR_UPDATES {
            break;
        }
        steps += 1;

        let read = |p: BlockPos| overlay.get(&p).copied().or_else(|| block_at(p));
        let Some(current) = read(pos) else {
            continue;
        };
        if let Some(next) = recompute_block(pos, current, tables, tags, &read) {
            overlay.insert(pos, next);
            if seen_order.insert(pos) {
                order.push(pos);
            }
            for face in ALL_FACES {
                let nbr = face.step(pos);
                if queued.insert(nbr) {
                    queue.push_back(nbr);
                }
            }
        }
    }

    order
        .into_iter()
        .filter_map(|pos| overlay.get(&pos).copied().map(|state| (pos, state)))
        .collect()
}
