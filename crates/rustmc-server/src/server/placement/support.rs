//! Block support validation and support-loss popping rules.
//!
//! Why: torches, buttons, levers, signs, banners, rails, carpets, pressure
//! plates, lanterns, doors, snow layers, ladders, tripwire hooks, plants,
//! crops, cactus, sugar cane, bamboo, and redstone components all require
//! specific supporting faces or soils to be placed and must pop off with their
//! loot drops when that support disappears.
//! Done:
//! - Measured geometric face-support predicates (`supports_full_face`,
//!   `supports_center`, `supports_rigid`, `is_solid_legacy`) matching official
//!   Java 26.3 across full blocks, slabs, stairs, trapdoors, fences, walls,
//!   hoppers, composters, chests, leaves, glass, ice, soul sand, mud, and snow.
//! - Placement-time support checks (including clicked-face fallback for
//!   attachable blocks such as torches, buttons, levers, signs, and banners)
//!   and post-edit survival checks using official `#minecraft:supports_*` tags.
//! - Bounded support-loss popping (`pop_unsupported`) handling cascading
//!   chains and two-part blocks (doors, two-high plants) with single Survival
//!   drops.
//!
//! Not done: hanging-sign `attached` under narrow ceilings, coral water
//! dehydration ticks, and gravity-falling blocks (handled in the fluids &
//! falling-blocks workstream).
//!
//! Sources: measured against the official 26.3 server (docs/PROVENANCE.md,
//! block support); official 26.3 `reports/blocks.json` and
//! `data/minecraft/tags/block/` (`supports_*`, `cannot_support_snow_layer`,
//! `support_override_snow_layer`, `buttons`, `doors`, `rails`,
//! `pressure_plates`, `wool_carpets`, `lanterns`, `standing_signs`,
//! `wall_signs`, `ceiling_hanging_signs`, `wall_hanging_signs`, `banners`,
//! `candles`, `small_flowers`, `saplings`, `crops`, `leaves`).

use std::collections::{BTreeMap, HashSet, VecDeque};

use super::double::{break_partner, is_full_block};
use super::single::is_soil;
use super::{BlockPos, Face, is_replaceable, is_water_source, parse_state_key};
use crate::chunk_adapter::RegistryTables;
use crate::vanilla::feature::BlockTags;

/// Upper bound on blocks popped by a single edit cascade.
const MAX_POP_CASCADE: usize = 256;

const HORIZONTAL: [Face; 4] = [Face::North, Face::South, Face::West, Face::East];

const ALL_FACES: [Face; 6] = [
    Face::Down,
    Face::Up,
    Face::North,
    Face::South,
    Face::West,
    Face::East,
];

fn parse_horizontal(value: &str) -> Option<Face> {
    Some(match value {
        "north" => Face::North,
        "south" => Face::South,
        "west" => Face::West,
        "east" => Face::East,
        _ => return None,
    })
}

fn parse_face(value: &str) -> Option<Face> {
    Some(match value {
        "down" => Face::Down,
        "up" => Face::Up,
        _ => parse_horizontal(value)?,
    })
}

fn is_air(block: &str) -> bool {
    matches!(
        block,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

/// Whether `state_key` provides a full 16x16 supporting face on `face`
/// (measured against official 26.3 buttons, levers, wall torches, ladders,
/// doors, and amethyst clusters).
pub(super) fn supports_full_face(state_key: &str, face: Face, tags: &BlockTags) -> bool {
    let (block, props) = parse_state_key(state_key);
    if is_air(block) || tags.contains("minecraft:leaves", block) {
        return false;
    }
    let name = block.strip_prefix("minecraft:").unwrap_or(block);

    if tags.contains("minecraft:slabs", block) {
        return match props.get("type").copied() {
            Some("double") => true,
            Some("top") => face == Face::Up,
            Some("bottom") => face == Face::Down,
            _ => false,
        };
    }
    if tags.contains("minecraft:stairs", block) {
        let half = props.get("half").copied();
        if face == Face::Up {
            return half == Some("top");
        }
        if face == Face::Down {
            return half == Some("bottom");
        }
        let Some(facing) = props.get("facing").copied().and_then(parse_horizontal) else {
            return false;
        };
        return match props.get("shape").copied().unwrap_or("straight") {
            "straight" => face == facing,
            "inner_left" => face == facing || face == facing.counter_clockwise(),
            "inner_right" => face == facing || face == facing.clockwise(),
            _ => false,
        };
    }
    if tags.contains("minecraft:trapdoors", block) {
        let open = props.get("open").copied() == Some("true");
        if open {
            return face.is_horizontal()
                && props
                    .get("facing")
                    .copied()
                    .and_then(parse_horizontal)
                    .is_some_and(|f| face == f.opposite());
        }
        return match props.get("half").copied() {
            Some("top") => face == Face::Up,
            Some("bottom") => face == Face::Down,
            _ => false,
        };
    }
    if tags.contains("minecraft:doors", block) {
        if !face.is_horizontal() {
            return false;
        }
        let Some(facing) = props.get("facing").copied().and_then(parse_horizontal) else {
            return false;
        };
        let open = props.get("open").copied() == Some("true");
        if !open {
            return face == facing.opposite();
        }
        return if props.get("hinge").copied() == Some("right") {
            face == facing.clockwise()
        } else {
            face == facing.counter_clockwise()
        };
    }
    if name.ends_with("_shelf") {
        return face.is_horizontal()
            && props
                .get("facing")
                .copied()
                .and_then(parse_horizontal)
                .is_some_and(|f| face == f.opposite());
    }
    if matches!(name, "piston" | "sticky_piston") && props.get("extended").copied() == Some("true")
    {
        return props
            .get("facing")
            .copied()
            .and_then(parse_face)
            .is_some_and(|f| face == f.opposite());
    }
    if name == "piston_head" {
        return props
            .get("facing")
            .copied()
            .and_then(parse_face)
            .is_some_and(|f| face == f);
    }
    if name == "snow" {
        return props.get("layers").copied() == Some("8");
    }
    if matches!(name, "soul_sand" | "mud") {
        return true;
    }
    if name == "composter" {
        return face != Face::Up;
    }
    if matches!(
        name,
        "hopper" | "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron"
    ) {
        return false;
    }
    if name == "scaffolding" {
        return face == Face::Up;
    }

    is_full_block(state_key, tags)
}

/// Whether `state_key` supports a narrow centred attachment on `face`
/// (`torch`, `lantern`, `candle`, `ceiling_hanging_sign`, `bell` ceiling).
pub(super) fn supports_center(state_key: &str, face: Face, tags: &BlockTags) -> bool {
    if supports_full_face(state_key, face, tags) {
        return true;
    }
    let (block, props) = parse_state_key(state_key);
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    match face {
        Face::Up => {
            tags.contains("minecraft:fences", block)
                || tags.contains("minecraft:walls", block)
                || tags.contains("minecraft:bars", block)
                || block.ends_with("glass_pane")
                || (name.ends_with("chain") && props.get("axis").copied() == Some("y"))
                || name == "end_rod"
                || name.ends_with("lightning_rod")
        }
        Face::Down => {
            tags.contains("minecraft:fences", block)
                || tags.contains("minecraft:walls", block)
                || tags.contains("minecraft:bars", block)
                || block.ends_with("glass_pane")
                || (name.ends_with("chain") && props.get("axis").copied() == Some("y"))
                || name == "end_rod"
                || name.ends_with("lightning_rod")
                || name == "hopper"
                || matches!(
                    block,
                    "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:ender_chest"
                )
                || tags.contains("minecraft:copper_chests", block)
        }
        _ => false,
    }
}

/// Whether `state_key` provides a rigid rim/top support on `face`
/// (`rail`, `pressure_plate`, `repeater`, `comparator`).
pub(super) fn supports_rigid(state_key: &str, face: Face, tags: &BlockTags) -> bool {
    if supports_full_face(state_key, face, tags) {
        return true;
    }
    if face != Face::Up {
        return false;
    }
    let (block, _) = parse_state_key(state_key);
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    matches!(name, "hopper" | "composter") || tags.contains("minecraft:cauldrons", block)
}

/// Whether `state_key` counts as a solid block for signs, banners, and cake
/// (anything non-air, non-replaceable, non-decoration).
pub(super) fn is_solid_legacy(state_key: &str, tags: &BlockTags) -> bool {
    let (block, _) = parse_state_key(state_key);
    if is_air(block) || is_replaceable(state_key, tags) {
        return false;
    }
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    if tags.contains("minecraft:buttons", block)
        || tags.contains("minecraft:rails", block)
        || tags.contains("minecraft:wool_carpets", block)
        || tags.contains("minecraft:small_flowers", block)
        || tags.contains("minecraft:saplings", block)
        || tags.contains("minecraft:crops", block)
        || tags.contains("minecraft:candles", block)
        || matches!(
            name,
            "torch"
                | "wall_torch"
                | "soul_torch"
                | "soul_wall_torch"
                | "redstone_torch"
                | "redstone_wall_torch"
                | "copper_torch"
                | "copper_wall_torch"
                | "lever"
                | "redstone_wire"
                | "tripwire"
                | "tripwire_hook"
                | "ladder"
                | "moss_carpet"
                | "pale_moss_carpet"
                | "pink_petals"
                | "wildflowers"
                | "sea_pickle"
                | "flower_pot"
                | "sugar_cane"
                | "bamboo_sapling"
                | "sweet_berry_bush"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
                | "pitcher_plant"
                | "snow"
        )
    {
        return false;
    }
    true
}

fn is_standing_torch(block: &str) -> bool {
    matches!(
        block,
        "minecraft:torch"
            | "minecraft:soul_torch"
            | "minecraft:redstone_torch"
            | "minecraft:copper_torch"
    )
}

fn is_wall_torch(block: &str) -> bool {
    matches!(
        block,
        "minecraft:wall_torch"
            | "minecraft:soul_wall_torch"
            | "minecraft:redstone_wall_torch"
            | "minecraft:copper_wall_torch"
    )
}

fn is_standing_banner(block: &str) -> bool {
    block.ends_with("_banner") && !block.ends_with("_wall_banner")
}

fn is_wall_banner(block: &str) -> bool {
    block.ends_with("_wall_banner")
}

fn is_carpet(block: &str, tags: &BlockTags) -> bool {
    tags.contains("minecraft:wool_carpets", block)
        || matches!(
            block,
            "minecraft:moss_carpet" | "minecraft:pale_moss_carpet"
        )
}

fn is_lantern(block: &str, tags: &BlockTags) -> bool {
    tags.contains("minecraft:lanterns", block) || block.ends_with("lantern")
}

fn is_amethyst(block: &str) -> bool {
    block == "minecraft:amethyst_cluster" || block.ends_with("_amethyst_bud")
}

fn is_vegetation_plant(block: &str, tags: &BlockTags) -> bool {
    tags.contains("minecraft:small_flowers", block)
        || tags.contains("minecraft:saplings", block)
        || matches!(
            block,
            "minecraft:short_grass"
                | "minecraft:fern"
                | "minecraft:bush"
                | "minecraft:sweet_berry_bush"
                | "minecraft:pink_petals"
                | "minecraft:wildflowers"
                | "minecraft:sunflower"
                | "minecraft:lilac"
                | "minecraft:rose_bush"
                | "minecraft:peony"
                | "minecraft:tall_grass"
                | "minecraft:large_fern"
                | "minecraft:pitcher_plant"
        )
}

fn is_crop(block: &str) -> bool {
    matches!(
        block,
        "minecraft:wheat"
            | "minecraft:beetroots"
            | "minecraft:carrots"
            | "minecraft:potatoes"
            | "minecraft:torchflower_crop"
            | "minecraft:pitcher_crop"
    )
}

fn is_stem_crop(block: &str) -> bool {
    matches!(block, "minecraft:melon_stem" | "minecraft:pumpkin_stem")
}

fn has_adjacent_water(
    pos: BlockPos,
    tables: &RegistryTables,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> bool {
    HORIZONTAL.iter().any(|&dir| {
        block_at(dir.step(pos))
            .and_then(|id| tables.state_name(id))
            .is_some_and(|key| {
                let (name, props) = parse_state_key(key);
                name == "minecraft:water"
                    || name == "minecraft:frosted_ice"
                    || props.get("waterlogged").copied() == Some("true")
            })
    })
}

/// Whether `block` placed at `pos` with `props` can exist at placement time
/// (includes blocks like `candle` that check support on placement even though
/// they remain floating if support is later broken).
pub(super) fn can_place_at(
    pos: BlockPos,
    block: &str,
    props: &BTreeMap<String, String>,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> bool {
    let key_at = |at: BlockPos| block_at(at).and_then(|id| tables.state_name(id));
    if tags.contains("minecraft:candles", block)
        || block == "minecraft:candle"
        || block.ends_with("_candle")
    {
        return key_at(Face::Down.step(pos)).is_some_and(|below| {
            let below_block = parse_state_key(below).0;
            !matches!(below_block, "minecraft:packed_ice" | "minecraft:barrier")
                && supports_center(below, Face::Up, tags)
        });
    }
    if tags.contains("minecraft:wall_hanging_signs", block) || block.ends_with("_wall_hanging_sign")
    {
        let Some(facing) = props.get("facing").and_then(|v| parse_horizontal(v)) else {
            return false;
        };
        let left = facing.counter_clockwise();
        let right = facing.clockwise();
        return key_at(left.step(pos))
            .is_some_and(|k| supports_full_face(k, left.opposite(), tags))
            || key_at(right.step(pos))
                .is_some_and(|k| supports_full_face(k, right.opposite(), tags));
    }
    let borrowed: BTreeMap<&str, &str> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    can_survive_parts(pos, block, &borrowed, tables, tags, block_at)
}

/// Whether the existing block `(state_id)` at `pos` still has valid support
/// after a neighbouring block changed.
pub fn can_survive(
    pos: BlockPos,
    state_id: u32,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> bool {
    let Some(key) = tables.state_name(state_id) else {
        return true;
    };
    let (block, props) = parse_state_key(key);
    can_survive_parts(pos, block, &props, tables, tags, block_at)
}

fn can_survive_parts(
    pos: BlockPos,
    block: &str,
    props: &BTreeMap<&str, &str>,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> bool {
    let key_at = |at: BlockPos| block_at(at).and_then(|id| tables.state_name(id));
    let below_pos = Face::Down.step(pos);
    let above_pos = Face::Up.step(pos);
    let below_key = key_at(below_pos);
    let above_key = key_at(above_pos);
    let below_block = below_key.map(|k| parse_state_key(k).0);

    // 1. Torches
    if is_standing_torch(block) {
        return below_key.is_some_and(|k| supports_center(k, Face::Up, tags));
    }
    if is_wall_torch(block) {
        let Some(facing) = props.get("facing").copied().and_then(parse_horizontal) else {
            return false;
        };
        return key_at(facing.opposite().step(pos))
            .is_some_and(|k| supports_full_face(k, facing, tags));
    }

    // 2. Buttons and levers (`face` = floor / ceiling / wall)
    if tags.contains("minecraft:buttons", block) || block == "minecraft:lever" {
        return match props.get("face").copied() {
            Some("floor") => below_key.is_some_and(|k| supports_full_face(k, Face::Up, tags)),
            Some("ceiling") => above_key.is_some_and(|k| supports_full_face(k, Face::Down, tags)),
            Some("wall") => props
                .get("facing")
                .copied()
                .and_then(parse_horizontal)
                .is_some_and(|f| {
                    key_at(f.opposite().step(pos)).is_some_and(|k| supports_full_face(k, f, tags))
                }),
            _ => true,
        };
    }

    // 3. Signs and banners
    if tags.contains("minecraft:standing_signs", block) || is_standing_banner(block) {
        return below_key.is_some_and(|k| is_solid_legacy(k, tags));
    }
    if tags.contains("minecraft:wall_signs", block) || is_wall_banner(block) {
        return props
            .get("facing")
            .copied()
            .and_then(parse_horizontal)
            .is_some_and(|f| {
                key_at(f.opposite().step(pos)).is_some_and(|k| is_solid_legacy(k, tags))
            });
    }
    if tags.contains("minecraft:ceiling_hanging_signs", block)
        || (block.ends_with("_hanging_sign") && !block.ends_with("_wall_hanging_sign"))
    {
        return above_key.is_some_and(|k| supports_center(k, Face::Down, tags));
    }

    // 4. Rails, carpets, pressure plates, lanterns
    if tags.contains("minecraft:rails", block) {
        return below_key.is_some_and(|k| supports_rigid(k, Face::Up, tags));
    }
    if is_carpet(block, tags) {
        return below_block.is_some_and(|b| !is_air(b));
    }
    if tags.contains("minecraft:pressure_plates", block) {
        return below_key.is_some_and(|k| {
            supports_rigid(k, Face::Up, tags) || supports_center(k, Face::Up, tags)
        });
    }
    if is_lantern(block, tags) {
        return if props.get("hanging").copied() == Some("true") {
            above_key.is_some_and(|k| supports_center(k, Face::Down, tags))
        } else {
            below_key.is_some_and(|k| supports_center(k, Face::Up, tags))
        };
    }

    // 5. Doors (lower half needs full top face below; upper half needs lower half below)
    if tags.contains("minecraft:doors", block) {
        return match props.get("half").copied() {
            Some("upper") => below_key.is_some_and(|k| {
                let (nb, np) = parse_state_key(k);
                nb == block && np.get("half").copied() == Some("lower")
            }),
            _ => below_key.is_some_and(|k| supports_full_face(k, Face::Up, tags)),
        };
    }

    // 6. Snow layers
    if block == "minecraft:snow" {
        let Some(bk) = below_key else {
            return false;
        };
        let (bb, bp) = parse_state_key(bk);
        if tags.contains("minecraft:cannot_support_snow_layer", bb)
            || matches!(
                bb,
                "minecraft:ice" | "minecraft:packed_ice" | "minecraft:barrier"
            )
        {
            return false;
        }
        if tags.contains("minecraft:support_override_snow_layer", bb)
            || matches!(
                bb,
                "minecraft:honey_block" | "minecraft:soul_sand" | "minecraft:mud"
            )
            || tags.contains("minecraft:leaves", bb)
        {
            return true;
        }
        if bb == "minecraft:snow" {
            return bp.get("layers").copied() == Some("8");
        }
        return supports_full_face(bk, Face::Up, tags);
    }

    // 7. Sea pickle, leaf litter, redstone components, cake, ladder, tripwire hook, amethyst, bell
    if block == "minecraft:sea_pickle" {
        let Some(bk) = below_key else {
            return false;
        };
        let (bb, bp) = parse_state_key(bk);
        return supports_rigid(bk, Face::Up, tags)
            || supports_center(bk, Face::Up, tags)
            || tags.contains("minecraft:leaves", bb)
            || (tags.contains("minecraft:stairs", bb)
                && bp.get("half").copied() == Some("bottom"))
            || (tags.contains("minecraft:fence_gates", bb)
                && bp.get("open").copied() != Some("true"));
    }
    if block == "minecraft:leaf_litter" {
        return below_key.is_some_and(|k| supports_full_face(k, Face::Up, tags));
    }
    if block == "minecraft:redstone_wire" {
        return below_key.is_some_and(|k| {
            supports_full_face(k, Face::Up, tags) || parse_state_key(k).0 == "minecraft:hopper"
        });
    }
    if matches!(block, "minecraft:repeater" | "minecraft:comparator") {
        return below_key.is_some_and(|k| supports_rigid(k, Face::Up, tags));
    }
    if block == "minecraft:cake" {
        return below_key.is_some_and(|k| is_solid_legacy(k, tags));
    }
    if matches!(block, "minecraft:ladder" | "minecraft:tripwire_hook") {
        return props
            .get("facing")
            .copied()
            .and_then(parse_horizontal)
            .is_some_and(|f| {
                key_at(f.opposite().step(pos)).is_some_and(|k| supports_full_face(k, f, tags))
            });
    }
    if block == "minecraft:cocoa" {
        return props
            .get("facing")
            .copied()
            .and_then(parse_horizontal)
            .is_some_and(|f| {
                key_at(f.step(pos)).is_some_and(|k| {
                    let b = parse_state_key(k).0;
                    tags.contains("minecraft:supports_cocoa", b)
                        || tags.contains("minecraft:jungle_logs", b)
                        || b == "minecraft:jungle_log"
                })
            });
    }
    if is_amethyst(block) {
        return props
            .get("facing")
            .copied()
            .and_then(parse_face)
            .is_some_and(|f| {
                key_at(f.opposite().step(pos)).is_some_and(|k| supports_full_face(k, f, tags))
            });
    }
    if block == "minecraft:bell" {
        return match props.get("attachment").copied() {
            Some("floor") => below_key.is_some_and(|k| supports_full_face(k, Face::Up, tags)),
            Some("ceiling") => above_key.is_some_and(|k| supports_center(k, Face::Down, tags)),
            Some("single_wall" | "double_wall") => props
                .get("facing")
                .copied()
                .and_then(parse_horizontal)
                .is_some_and(|f| {
                    key_at(f.step(pos)).is_some_and(|k| supports_full_face(k, f.opposite(), tags))
                }),
            _ => true,
        };
    }

    // 8. Two-high plant upper half requires its lower half below.
    if props.get("half").copied() == Some("upper") && block != "minecraft:pitcher_crop" {
        return below_key.is_some_and(|k| {
            let (nb, np) = parse_state_key(k);
            nb == block && np.get("half").copied() == Some("lower")
        });
    }

    // 9. Crops, flowers, saplings, grasses, cactus, sugar cane, bamboo, fungi, dripleaves
    if is_crop(block) {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_crops", b) || b == "minecraft:farmland"
        });
    }
    if is_stem_crop(block) {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_stem_crops", b) || b == "minecraft:farmland"
        });
    }
    if block == "minecraft:wither_rose" {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_wither_rose", b)
                || tags.contains("minecraft:supports_vegetation", b)
                || is_soil(b, tags)
        });
    }
    if is_vegetation_plant(block, tags) {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_vegetation", b) || is_soil(b, tags)
        });
    }
    if matches!(
        block,
        "minecraft:dead_bush" | "minecraft:short_dry_grass" | "minecraft:tall_dry_grass"
    ) {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_dry_vegetation", b)
                || tags.contains("minecraft:sand", b)
                || is_soil(b, tags)
        });
    }
    if matches!(block, "minecraft:azalea" | "minecraft:flowering_azalea") {
        return below_block
            .is_some_and(|b| tags.contains("minecraft:supports_azalea", b) || is_soil(b, tags));
    }
    if matches!(block, "minecraft:bamboo" | "minecraft:bamboo_sapling") {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_bamboo", b)
                || matches!(
                    b,
                    "minecraft:bamboo"
                        | "minecraft:bamboo_sapling"
                        | "minecraft:grass_block"
                        | "minecraft:dirt"
                )
        });
    }
    if block == "minecraft:cactus" {
        let base_ok = below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_cactus", b)
                || matches!(
                    b,
                    "minecraft:cactus" | "minecraft:sand" | "minecraft:red_sand"
                )
        });
        if !base_ok {
            return false;
        }
        let blocked_side = HORIZONTAL.iter().any(|&dir| {
            key_at(dir.step(pos)).is_some_and(|k| {
                let b = parse_state_key(k).0;
                b == "minecraft:lava" || b == "minecraft:cactus" || is_solid_legacy(k, tags)
            })
        });
        return !blocked_side;
    }
    if block == "minecraft:sugar_cane" {
        if below_block == Some("minecraft:sugar_cane") {
            return true;
        }
        let base_ok = below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_sugar_cane", b)
                || tags.contains("minecraft:sand", b)
                || is_soil(b, tags)
        });
        return base_ok && has_adjacent_water(below_pos, tables, block_at);
    }
    if block == "minecraft:nether_wart" {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_nether_wart", b) || b == "minecraft:soul_sand"
        });
    }
    if matches!(
        block,
        "minecraft:crimson_fungus"
            | "minecraft:warped_fungus"
            | "minecraft:crimson_roots"
            | "minecraft:warped_roots"
            | "minecraft:nether_sprouts"
    ) {
        let tag = match block {
            "minecraft:crimson_fungus" => "minecraft:supports_crimson_fungus",
            "minecraft:warped_fungus" => "minecraft:supports_warped_fungus",
            "minecraft:crimson_roots" => "minecraft:supports_crimson_roots",
            "minecraft:warped_roots" => "minecraft:supports_warped_roots",
            _ => "minecraft:supports_nether_sprouts",
        };
        return below_block.is_some_and(|b| tags.contains(tag, b) || is_soil(b, tags));
    }
    if block == "minecraft:small_dripleaf" {
        let self_is_water = key_at(pos).is_some_and(is_water_source);
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_small_dripleaf", b)
                || matches!(b, "minecraft:clay" | "minecraft:moss_block")
                || (self_is_water && is_soil(b, tags))
        });
    }
    if block == "minecraft:big_dripleaf" {
        return below_block.is_some_and(|b| {
            tags.contains("minecraft:supports_big_dripleaf", b)
                || matches!(
                    b,
                    "minecraft:clay" | "minecraft:moss_block" | "minecraft:grass_block"
                )
        });
    }
    if block == "minecraft:cave_vines" {
        return above_key.is_some_and(|k| {
            let b = parse_state_key(k).0;
            matches!(b, "minecraft:cave_vines" | "minecraft:cave_vines_plant")
                || supports_full_face(k, Face::Down, tags)
        });
    }

    true
}

/// Information about a single block popped off because its support disappeared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoppedBlock {
    /// Position cleared.
    pub pos: BlockPos,
    /// Original state ID before clearing.
    pub old_state: u32,
    /// Replacement state ID (`air` or `water[level=0]` when waterlogged).
    pub clear_state: u32,
    /// Whether this entry should roll Survival block loot (false for the
    /// non-loot half of a popped two-part block).
    pub drop_loot: bool,
}

/// Finds all blocks that lose support as a consequence of `changed` (already
/// written to the world store), cascading in BFS order up to `MAX_POP_CASCADE`.
pub fn pop_unsupported(
    changed: &[BlockPos],
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: impl Fn(BlockPos) -> Option<u32>,
) -> Vec<PoppedBlock> {
    let mut overlay: BTreeMap<BlockPos, u32> = BTreeMap::new();
    let mut queue: VecDeque<BlockPos> = VecDeque::new();
    let mut queued: HashSet<BlockPos> = HashSet::new();
    let mut popped: Vec<PoppedBlock> = Vec::new();
    let air = tables.air_state();

    let enqueue_around =
        |origin: BlockPos, q: &mut VecDeque<BlockPos>, seen: &mut HashSet<BlockPos>| {
            for face in ALL_FACES {
                let n = face.step(origin);
                if seen.insert(n) {
                    q.push_back(n);
                }
            }
            // Sugar cane sits one block above the soil whose horizontal water neighbour changed.
            for dir in HORIZONTAL {
                let cane = Face::Up.step(dir.step(origin));
                if seen.insert(cane) {
                    q.push_back(cane);
                }
            }
        };

    for &origin in changed {
        enqueue_around(origin, &mut queue, &mut queued);
    }

    while let Some(pos) = queue.pop_front() {
        queued.remove(&pos);
        if popped.len() >= MAX_POP_CASCADE {
            break;
        }
        let read = |p: BlockPos| overlay.get(&p).copied().or_else(|| block_at(p));
        let Some(state) = read(pos) else {
            continue;
        };
        if state == air {
            continue;
        }
        if can_survive(pos, state, tables, tags, &read) {
            continue;
        }

        // Check if this is a two-part block so both halves clear cleanly with one drop.
        let partner = break_partner(pos, state, tables, read);
        let clear = super::double::clear_state_for(pos, tables, read);
        overlay.insert(pos, clear);
        let drop_self = match partner {
            None => true,
            Some((partner_pos, partner_state)) => {
                let (loot_pos, _) = super::double::loot_source(
                    pos,
                    state,
                    Some((partner_pos, partner_state)),
                    tables,
                );
                loot_pos == pos
            }
        };
        popped.push(PoppedBlock {
            pos,
            old_state: state,
            clear_state: clear,
            drop_loot: drop_self,
        });
        enqueue_around(pos, &mut queue, &mut queued);

        if let Some((partner_pos, partner_state)) = partner {
            let partner_clear = super::double::clear_state_for(partner_pos, tables, |p| {
                overlay.get(&p).copied().or_else(|| block_at(p))
            });
            overlay.insert(partner_pos, partner_clear);
            popped.push(PoppedBlock {
                pos: partner_pos,
                old_state: partner_state,
                clear_state: partner_clear,
                drop_loot: !drop_self,
            });
            enqueue_around(partner_pos, &mut queue, &mut queued);
        }
    }

    popped
}
