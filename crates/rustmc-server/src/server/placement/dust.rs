//! The lines that redstone dust draws to what is beside it.
//!
//! Why: dust joins other dust, also over one step up or down, and turns to the parts it
//! powers, as on the official server; alone it is a cross, or a dot after a click.
//! Done: the four sides of dust beside every state of every block.
//! TODO: power. There is no redstone signal yet, so dust stays dark.
//! Sources: 24,000 pairs of blocks measured on the official Java 26.3 server
//! (docs/provenance/blocks.md).

use super::growths::{Around, short};
use super::joined::owned;
use super::support::SIDES;
use super::surfaces::{Grip, holds};
use super::{BlockPos, Face, lookup_state, parse_state_key};
use crate::vanilla::feature::BlockTags;

/// Whole blocks that let dust past without letting light through; lamps of copper as well.
const NOT_CONDUCTING: [&str; 9] = [
    "flowering_azalea",
    "snow",
    "glowstone",
    "sea_lantern",
    "redstone_block",
    "observer",
    "piston",
    "sticky_piston",
    "tnt",
];

/// Whole blocks that light passes and dust does not; shulker boxes as well.
const CONDUCTING: [&str; 7] = [
    "barrier",
    "mangrove_roots",
    "slime_block",
    "spawner",
    "test_instance_block",
    "trial_spawner",
    "vault",
];

/// Whether `key` is dust.
pub(super) fn is_dust(key: &str) -> bool {
    short(key) == "redstone_wire"
}

/// Whether `key` is a whole block that cuts dust climbing past it, and carries power.
pub(super) fn conducts(key: &str, tags: &BlockTags) -> bool {
    let name = short(key);
    if CONDUCTING.contains(&name) || name.ends_with("shulker_box") {
        return true;
    }
    super::growths::is_opaque(key, tags)
        && !NOT_CONDUCTING.contains(&name)
        && !name.ends_with("copper_bulb")
}

/// Whether dust turns to `key`, which stands on that side of it.
fn draws(key: &str, side: Face, tags: &BlockTags) -> bool {
    let (block, props) = parse_state_key(key);
    let facing = || super::support::facing(&props);
    match short(key) {
        "repeater" => facing().is_some_and(|face| face == side || face == side.opposite()),
        "observer" => facing() == Some(side),
        "redstone_wire"
        | "comparator"
        | "daylight_detector"
        | "detector_rail"
        | "jukebox"
        | "lectern"
        | "lever"
        | "redstone_block"
        | "redstone_torch"
        | "redstone_wall_torch"
        | "sculk_sensor"
        | "calibrated_sculk_sensor"
        | "target"
        | "trapped_chest"
        | "tripwire_hook" => true,
        name => {
            tags.contains("minecraft:buttons", block)
                || tags.contains("minecraft:pressure_plates", block)
                || name.ends_with("lightning_rod")
        }
    }
}

/// How the dust at `around` leaves its cell on that side.
fn leaves<F: Fn(BlockPos) -> Option<u32>>(around: &Around<'_, F>, side: Face) -> &'static str {
    let tags = around.tags;
    let Some(next) = around.next(side) else {
        return "none";
    };
    let beside = side.step(around.pos);
    let is_dust_at = |at| around.state(at).is_some_and(is_dust);
    let is_covered = around.next(Face::Up).is_some_and(|key| conducts(key, tags));
    if !is_covered && is_dust_at(Face::Up.step(beside)) {
        let is_trapdoor = tags.contains("minecraft:trapdoors", parse_state_key(next).0);
        if is_trapdoor || holds(next, Face::Up, Grip::Whole, tags) || short(next) == "hopper" {
            let has_wall = holds(next, side.opposite(), Grip::Whole, tags);
            return if has_wall { "up" } else { "side" };
        }
    }
    let steps_down = || !conducts(next, tags) && is_dust_at(Face::Down.step(beside));
    if draws(next, side, tags) || steps_down() {
        "side"
    } else {
        "none"
    }
}

/// The state of the dust `key` beside its neighbours. A dot stays one until something joins it;
/// a line without a second end runs on to the other side.
pub(super) fn dust<F: Fn(BlockPos) -> Option<u32>>(
    key: &str,
    around: &Around<'_, F>,
) -> Option<u32> {
    let (block, props) = parse_state_key(key);
    let mut sides = SIDES.map(|side| leaves(around, side));
    let is_open = |side: usize, sides: &[&str; 4]| sides[side] == "none";
    let was_dot = SIDES
        .iter()
        .all(|side| props.get(side.as_str()) == Some(&"none"));
    let is_alone = sides.iter().all(|end| *end == "none");
    if !(was_dot && is_alone) {
        let [north, south, west, east] = [0, 1, 2, 3].map(|side| is_open(side, &sides));
        // In the order north, south, west, east, as in `SIDES`.
        let runs_on = [
            north && west && east,
            south && west && east,
            west && north && south,
            east && north && south,
        ];
        for (end, runs_on) in sides.iter_mut().zip(runs_on) {
            if runs_on {
                *end = "side";
            }
        }
    }
    let mut props = owned(&props);
    for (side, end) in SIDES.iter().zip(sides) {
        props.insert(side.as_str().to_owned(), end.to_owned());
    }
    lookup_state(around.tables, block, &props)
}
