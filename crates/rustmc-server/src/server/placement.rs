//! Pure block-placement and two-part breaking rules: turning a player's click,
//! view direction and held item into the block states to place, matching
//! official Java 26.3.
//!
//! Why: every placed block used to receive its default state (upright logs,
//! north-facing stairs, un-replaceable grass, half-doors). Keeping placement
//! rules pure lets them be tested directly and compared cell-by-cell against
//! the official server.
//! Done:
//! - Part 1: single-block direction and shape (`axis`, 4/5/6-way `facing`,
//!   `orientation`, stair/trapdoor `half`, slabs and double-slab merges,
//!   button/lever/grindstone `face`, bell `attachment`, lantern `hanging`,
//!   16-way `rotation`, `waterlogged`, wall and alternate-name items, and
//!   replacing `#minecraft:replaceable` blocks with snow only at layer 1).
//! - Part 2: two-part blocks — doors (lower/upper halves, hinge side and
//!   double-door rule), beds (foot/head), two-high plants (tall flowers, tall
//!   grass, large fern, pitcher plant, small dripleaf), refusing placement
//!   when the second part has no room, removing the partner half when breaking
//!   either half, and dropping once in Survival.
//!
//! - Part 3 (connections, stacking & support): neighbour connections for
//!   fences, walls (`low`/`tall`/`up`), glass panes, iron/copper bars, fence
//!   gates (`in_wall`), stair corner shapes (`inner_*`/`outer_*`), double
//!   chests (`chest`, `trapped_chest`, `#minecraft:copper_chests`), snowy
//!   ground (`snowy=true/false`), and leaf `distance` (`1..=7`), updated on
//!   place, break, and toggle across chunk borders; in-block stacking for snow
//!   layers (`1..=8`), candles (`1..=4`), sea pickles (`1..=4`), turtle eggs
//!   (`1..=4`), pink petals, wildflowers, and leaf litter (`1..=4`); support
//!   checks, look-ordered face fallback for attachable blocks, and cascading
//!   pop-off with Survival loot drops when support breaks.
//!
//! Not done: hanging-sign `attached` under narrow supports, rail curves/slopes,
//! and redstone wire neighbour shapes.
//!
//! Sources: measured against the official 26.3 server (docs/PROVENANCE.md,
//! block placement); official 26.3 `reports/blocks.json`, block tags and loot
//! tables (loaded at runtime, never committed); minecraft.wiki
//! `Java Edition protocol/Packets` (Use Item On face order).

mod connect;
mod double;
mod single;
mod support;

use std::collections::BTreeMap;

use crate::chunk_adapter::RegistryTables;
use crate::vanilla::feature::BlockTags;

pub use connect::neighbour_updates;
pub use double::{break_partner, clear_state_for, loot_source};
pub use single::{horizontal_from_yaw, nearest_looking_direction, rotation16};
pub use support::{PoppedBlock, can_survive, pop_unsupported};

/// A world block coordinate `(x, y, z)`.
pub type BlockPos = (i32, i32, i32);

/// Protocol face indices sent in `Use Item On`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Face {
    /// Decodes a protocol face number (0 down, 1 up, 2 north, 3 south, 4 west, 5 east).
    pub fn from_protocol(value: u32) -> Option<Self> {
        Some(match value {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::North,
            3 => Self::South,
            4 => Self::West,
            5 => Self::East,
            _ => return None,
        })
    }

    /// The unit offset to the neighbouring block across this face.
    pub const fn offset(self) -> BlockPos {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }

    /// Shifts `pos` by one block in this face's direction.
    pub const fn step(self, (x, y, z): BlockPos) -> BlockPos {
        let (dx, dy, dz) = self.offset();
        (x + dx, y + dy, z + dz)
    }

    /// The opposite face.
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    /// Whether this face is one of the four horizontal compass directions.
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::North | Self::South | Self::West | Self::East)
    }

    /// The axis name (`"x"`, `"y"`, or `"z"`) aligned with this face.
    pub const fn axis(self) -> &'static str {
        match self {
            Self::Down | Self::Up => "y",
            Self::North | Self::South => "z",
            Self::West | Self::East => "x",
        }
    }

    /// The Minecraft block-state property value for this face.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    /// Rotates a horizontal face 90 degrees clockwise around Y (as viewed from above).
    pub const fn clockwise(self) -> Self {
        match self {
            Self::North => Self::East,
            Self::East => Self::South,
            Self::South => Self::West,
            Self::West => Self::North,
            other => other,
        }
    }

    /// Rotates a horizontal face 90 degrees counter-clockwise around Y.
    pub const fn counter_clockwise(self) -> Self {
        match self {
            Self::North => Self::West,
            Self::West => Self::South,
            Self::South => Self::East,
            Self::East => Self::North,
            other => other,
        }
    }
}

/// Everything a pure placement decision needs from the player's click.
#[derive(Debug, Clone, Copy)]
pub struct PlacementRequest<'a> {
    /// Namespaced item identifier held in the active hand.
    pub item: &'a str,
    /// Coordinates of the clicked block.
    pub clicked_pos: BlockPos,
    /// Clicked face of `clicked_pos`.
    pub face: Face,
    /// Cursor position inside the clicked block, each component in `0.0..=1.0`.
    pub cursor: [f32; 3],
    /// Player yaw in degrees (0 = south, 90 = west, 180/-180 = north, -90 = east).
    pub yaw: f32,
    /// Player pitch in degrees (-90 = straight up, 0 = level, +90 = straight down).
    pub pitch: f32,
    /// Whether the player is currently sneaking.
    pub sneaking: bool,
}

/// Splits `minecraft:name[k=v,...]` into the block name and a sorted map of properties.
pub fn parse_state_key(key: &str) -> (&str, BTreeMap<&str, &str>) {
    let Some((name, rest)) = key.split_once('[') else {
        return (key, BTreeMap::new());
    };
    let props = rest
        .strip_suffix(']')
        .unwrap_or(rest)
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    (name, props)
}

/// Formats a block name and property map into a canonical state key and looks up its protocol ID.
pub fn lookup_state(
    tables: &RegistryTables,
    block: &str,
    props: &BTreeMap<String, String>,
) -> Option<u32> {
    if props.is_empty() {
        return tables.state(block).ok().map(|entry| entry.id);
    }
    let mut key = String::with_capacity(block.len() + props.len() * 16 + 2);
    key.push_str(block);
    key.push('[');
    for (index, (name, value)) in props.iter().enumerate() {
        if index > 0 {
            key.push(',');
        }
        key.push_str(name);
        key.push('=');
        key.push_str(value);
    }
    key.push(']');
    tables.state(&key).ok().map(|entry| entry.id)
}

/// Returns the default state properties for `block`, or `None` if `block` is not in `tables`.
pub(super) fn default_properties(
    tables: &RegistryTables,
    block: &str,
) -> Option<BTreeMap<String, String>> {
    let default_id = tables.state(block).ok()?.id;
    let key = tables.state_name(default_id)?;
    let (_, borrowed) = parse_state_key(key);
    Some(
        borrowed
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
    )
}

/// Checks whether setting `prop = value` on `block` yields a valid state in `tables`.
pub(super) fn accepts_property_value(
    tables: &RegistryTables,
    block: &str,
    base: &BTreeMap<String, String>,
    prop: &str,
    value: &str,
) -> bool {
    if !base.contains_key(prop) {
        return false;
    }
    let mut trial = base.clone();
    trial.insert(prop.to_owned(), value.to_owned());
    lookup_state(tables, block, &trial).is_some()
}

/// Whether `state_key` can be overwritten by placing a block into its cell.
///
/// Uses the official `#minecraft:replaceable` tag, with the measured vanilla
/// rule that snow is only replaceable when `layers=1`.
pub fn is_replaceable(state_key: &str, tags: &BlockTags) -> bool {
    let (block, props) = parse_state_key(state_key);
    if block == "minecraft:snow" {
        return props.get("layers").copied() == Some("1");
    }
    if matches!(
        block,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    ) {
        return true;
    }
    tags.contains("minecraft:replaceable", block)
}

/// Whether `state_key` contains a full water source that waterlogs a newly
/// placed waterloggable block.
pub(super) fn is_water_source(state_key: &str) -> bool {
    let (block, props) = parse_state_key(state_key);
    match block {
        "minecraft:water" => props.get("level").copied() == Some("0"),
        "minecraft:seagrass"
        | "minecraft:tall_seagrass"
        | "minecraft:kelp"
        | "minecraft:kelp_plant"
        | "minecraft:bubble_column" => true,
        _ => false,
    }
}

/// Whether `block` is a slab (has `type` accepting `top`, `bottom`, `double`).
pub(super) fn is_slab(
    block: &str,
    props: &BTreeMap<String, String>,
    tables: &RegistryTables,
    tags: &BlockTags,
) -> bool {
    tags.contains("minecraft:slabs", block)
        || (props.contains_key("type")
            && accepts_property_value(tables, block, props, "type", "double"))
}

/// Maps an item identifier to the standing/default block it places, before
/// switching to any wall variant. Returns `None` for non-placeable items.
fn item_to_base_block(
    item: &str,
    below_block: Option<&str>,
    tables: &RegistryTables,
) -> Option<String> {
    let mapped = match item {
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air" | "minecraft:wheat" => {
            return None;
        }
        "minecraft:redstone" => "minecraft:redstone_wire",
        "minecraft:string" => "minecraft:tripwire",
        "minecraft:wheat_seeds" => "minecraft:wheat",
        "minecraft:beetroot_seeds" => "minecraft:beetroots",
        "minecraft:melon_seeds" => "minecraft:melon_stem",
        "minecraft:pumpkin_seeds" => "minecraft:pumpkin_stem",
        "minecraft:torchflower_seeds" => "minecraft:torchflower_crop",
        "minecraft:pitcher_pod" => "minecraft:pitcher_crop",
        "minecraft:carrot" => "minecraft:carrots",
        "minecraft:potato" => "minecraft:potatoes",
        "minecraft:sweet_berries" => "minecraft:sweet_berry_bush",
        "minecraft:glow_berries" => "minecraft:cave_vines",
        "minecraft:cocoa_beans" => "minecraft:cocoa",
        "minecraft:bamboo" => {
            if matches!(
                below_block,
                Some("minecraft:bamboo" | "minecraft:bamboo_sapling")
            ) {
                "minecraft:bamboo"
            } else {
                "minecraft:bamboo_sapling"
            }
        }
        other => other,
    };
    tables.state(mapped).ok()?;
    Some(mapped.to_owned())
}

/// Stacking specification for blocks that accumulate inside a single cell:
/// `(property_name, max_count, is_snow)`.
fn stackable_spec(block: &str, tags: &BlockTags) -> Option<(&'static str, u8, bool)> {
    if block == "minecraft:snow" {
        return Some(("layers", 8, true));
    }
    if tags.contains("minecraft:candles", block)
        || block == "minecraft:candle"
        || block.ends_with("_candle")
    {
        return Some(("candles", 4, false));
    }
    match block {
        "minecraft:sea_pickle" => Some(("pickles", 4, false)),
        "minecraft:turtle_egg" => Some(("eggs", 4, false)),
        "minecraft:pink_petals" | "minecraft:wildflowers" => Some(("flower_amount", 4, false)),
        "minecraft:leaf_litter" => Some(("segment_amount", 4, false)),
        _ => None,
    }
}

/// Increments a stackable block's count property in place, preserving all
/// existing properties (`lit`, `waterlogged`, `hatch`, `facing`).
fn increment_stack_state(
    block: &str,
    existing_props: &BTreeMap<&str, &str>,
    prop: &str,
    max: u8,
    tables: &RegistryTables,
) -> Option<u32> {
    let cur: u8 = existing_props.get(prop)?.parse().ok()?;
    if cur >= max {
        return None;
    }
    let mut next_props: BTreeMap<String, String> = existing_props
        .iter()
        .map(|(&k, &v)| (k.to_owned(), v.to_owned()))
        .collect();
    next_props.insert(prop.to_owned(), (cur + 1).to_string());
    lookup_state(tables, block, &next_props)
}

/// Whether `base_block` can try alternate attachment faces (floor/wall/ceiling)
/// when the clicked face does not support it.
fn allows_face_fallback(base_block: &str, tags: &BlockTags) -> bool {
    tags.contains("minecraft:buttons", base_block)
        || base_block == "minecraft:lever"
        || base_block == "minecraft:bell"
        || base_block == "minecraft:ladder"
        || base_block == "minecraft:tripwire_hook"
        || base_block == "minecraft:torch"
        || base_block.ends_with("_torch")
        || base_block.ends_with("_sign")
        || base_block.ends_with("_banner")
        || base_block.ends_with("lantern")
}

/// Builds candidate `(placed_block, props)` for `base_block` at `target_pos`,
/// trying the clicked face first and then look-ordered fallback faces for
/// attachable blocks whose clicked face does not support them.
#[allow(clippy::too_many_arguments)]
fn resolve_supported_state(
    base_block: &str,
    request: &PlacementRequest<'_>,
    target_pos: BlockPos,
    target_key: &str,
    below_key: Option<&str>,
    above_key: Option<&str>,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> Option<(String, BTreeMap<String, String>)> {
    let try_face = |face: Face| -> Option<(String, BTreeMap<String, String>)> {
        let (placed_block, is_wall_variant) =
            single::resolve_wall_variant(base_block, face, tables)?;
        let mut props = default_properties(tables, &placed_block)?;
        if !single::has_required_support(
            &placed_block,
            is_wall_variant,
            face,
            target_pos,
            below_key,
            above_key,
            target_key,
            tables,
            tags,
            block_at,
        ) {
            return None;
        }
        let mut req = *request;
        req.face = face;
        single::apply_single_block_properties(
            &placed_block,
            is_wall_variant,
            &mut props,
            &req,
            target_key,
            below_key,
            above_key,
            tables,
            tags,
        )?;
        if !support::can_place_at(target_pos, &placed_block, &props, tables, tags, block_at) {
            return None;
        }
        Some((placed_block, props))
    };

    if let Some(found) = try_face(request.face) {
        return Some(found);
    }
    if !allows_face_fallback(base_block, tags) {
        return None;
    }

    // Try alternate attachment faces in the player's looking order (pointing
    // towards the supporting block means the placed block faces `dir.opposite()`).
    for look_dir in single::nearest_looking_directions(request.yaw, request.pitch) {
        let candidate_face = look_dir.opposite();
        if candidate_face == request.face {
            continue;
        }
        if let Some(found) = try_face(candidate_face) {
            return Some(found);
        }
    }
    None
}
/// Resolves which cell the placement targets when a refusal must be undone on
/// the actor's client.
pub fn fallback_target(
    request: &PlacementRequest<'_>,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: impl Fn(BlockPos) -> Option<u32>,
) -> BlockPos {
    if let Some(state) = block_at(request.clicked_pos)
        && let Some(key) = tables.state_name(state)
        && is_replaceable(key, tags)
        && !(matches!(
            parse_state_key(key).0,
            "minecraft:snow" | "minecraft:leaf_litter"
        ) && request.item == parse_state_key(key).0)
    {
        return request.clicked_pos;
    }
    request.face.step(request.clicked_pos)
}

/// Pure placement planner: returns the ordered list of `(position, state_id)`
/// edits to apply, or `None` if the block cannot be placed.
pub fn plan(
    request: &PlacementRequest<'_>,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: impl Fn(BlockPos) -> Option<u32>,
) -> Option<Vec<(BlockPos, u32)>> {
    let clicked_state = block_at(request.clicked_pos)?;
    let clicked_key = tables.state_name(clicked_state)?;
    let (clicked_block, clicked_props) = parse_state_key(clicked_key);

    // Check same-slab double-slab merge or in-block stacking when clicking directly
    // on an existing matching block.
    if let Some(base_block) = item_to_base_block(request.item, None, tables)
        && let Some(base_props) = default_properties(tables, &base_block)
        && clicked_block == base_block
    {
        if is_slab(&base_block, &base_props, tables, tags)
            && let Some(existing_type) = clicked_props.get("type").copied()
        {
            let upper = request.cursor[1] > 0.5;
            let merges_clicked = match existing_type {
                "bottom" => request.face == Face::Up || (request.face.is_horizontal() && upper),
                "top" => request.face == Face::Down || (request.face.is_horizontal() && !upper),
                _ => false,
            };
            if merges_clicked {
                let mut double_props = base_props;
                double_props.insert("type".to_owned(), "double".to_owned());
                if double_props.contains_key("waterlogged") {
                    double_props.insert("waterlogged".to_owned(), "false".to_owned());
                }
                let id = lookup_state(tables, &base_block, &double_props)?;
                return Some(vec![(request.clicked_pos, id)]);
            }
        }
        if let Some((prop, max, is_snow)) = stackable_spec(&base_block, tags) {
            let can_stack = if is_snow {
                request.face == Face::Up
            } else {
                !request.sneaking
            };
            if can_stack
                && let Some(id) =
                    increment_stack_state(&base_block, &clicked_props, prop, max, tables)
            {
                return Some(vec![(request.clicked_pos, id)]);
            }
        }
    }

    let replacing_clicked = is_replaceable(clicked_key, tags)
        && !(matches!(clicked_block, "minecraft:snow" | "minecraft:leaf_litter")
            && request.item == clicked_block);
    let target_pos = if replacing_clicked {
        request.clicked_pos
    } else {
        request.face.step(request.clicked_pos)
    };
    let target_state = block_at(target_pos)?;
    let target_key = tables.state_name(target_state)?;
    let (target_block, target_props) = parse_state_key(target_key);

    let below_key = block_at(Face::Down.step(target_pos)).and_then(|id| tables.state_name(id));
    let below_block = below_key.map(|k| parse_state_key(k).0);
    let above_key = block_at(Face::Up.step(target_pos)).and_then(|id| tables.state_name(id));

    let base_block = item_to_base_block(request.item, below_block, tables)?;
    let base_props = default_properties(tables, &base_block)?;

    // Check same-slab merge or in-block stacking when clicking a neighbour block
    // into an existing matching block.
    if !replacing_clicked && target_block == base_block {
        if is_slab(&base_block, &base_props, tables, tags)
            && matches!(target_props.get("type").copied(), Some("bottom" | "top"))
        {
            let mut double_props = base_props;
            double_props.insert("type".to_owned(), "double".to_owned());
            if double_props.contains_key("waterlogged") {
                double_props.insert("waterlogged".to_owned(), "false".to_owned());
            }
            let id = lookup_state(tables, &base_block, &double_props)?;
            return Some(vec![(target_pos, id)]);
        }
        if let Some((prop, max, is_snow)) = stackable_spec(&base_block, tags)
            && (is_snow || !request.sneaking)
            && let Some(id) = increment_stack_state(&base_block, &target_props, prop, max, tables)
        {
            return Some(vec![(target_pos, id)]);
        }
    }

    if !is_replaceable(target_key, tags) {
        return None;
    }

    let (mut placed_block, mut props) = resolve_supported_state(
        &base_block,
        request,
        target_pos,
        target_key,
        below_key,
        above_key,
        tables,
        tags,
        &block_at,
    )?;

    connect::apply_chest_placement(
        &mut placed_block,
        &mut props,
        target_pos,
        request,
        tables,
        tags,
        &block_at,
    );

    let mut edits = if let Some(kind) = double::classify(&placed_block, &props, tags) {
        double::plan_two_part(
            kind,
            &placed_block,
            props,
            target_pos,
            request,
            tables,
            tags,
            &block_at,
        )?
    } else {
        let raw_id = lookup_state(tables, &placed_block, &props)?;
        let state_id = connect::recompute_placed(target_pos, raw_id, tables, tags, &block_at);
        vec![(target_pos, state_id)]
    };

    double::append_replaced_partners(&mut edits, tables, &block_at);
    Some(edits)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_connect;
#[cfg(test)]
mod tests_double;
#[cfg(test)]
mod tests_support;
