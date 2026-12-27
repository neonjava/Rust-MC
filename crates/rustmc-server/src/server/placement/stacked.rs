//! Placing more of a block into the cell that holds some of it already.
//!
//! Why: candles, petals, eggs and snow pile up, and vines and lichen cover one side of their
//! cell after the other, as on the official server.
//! Done: the piles with their limits; the sides of vines, lichen, sculk veins and resin, taken
//! in the order the player looks; which way a dripstone points; scaffolding that is put on top
//! or in front of the one that was clicked.
//! TODO: scaffolding put seven blocks away from what it stands on, which falls down there as a
//! block; it is refused.
//! Sources: 700 clicks compared on the official Java 26.3 server (docs/provenance/blocks.md).

use std::collections::BTreeMap;

use super::growths::{Around, COVERED, is_cover, short};
use super::joined::{owned, thickness};
use super::single::{faces_to_try, horizontal_from_yaw};
use super::{BlockPos, Face, PlacementRequest, is_water_source, lookup_state, parse_state_key};
use crate::chunk_adapter::RegistryTables;
use crate::vanilla::feature::BlockTags;

/// How far scaffolding is carried forwards by clicks on its top.
const SCAFFOLD_REACH: u8 = 7;

/// The property that counts a pile of `block`, and the most there can be.
fn pile(block: &str, tags: &BlockTags) -> Option<(&'static str, u8)> {
    Some(match block {
        "minecraft:sea_pickle" => ("pickles", 4),
        "minecraft:pink_petals" | "minecraft:wildflowers" => ("flower_amount", 4),
        "minecraft:leaf_litter" => ("segment_amount", 4),
        "minecraft:turtle_egg" => ("eggs", 4),
        "minecraft:snow" => ("layers", 8),
        _ if tags.contains("minecraft:candles", block) => ("candles", 4),
        _ => return None,
    })
}

/// The state with one more of `block` in the cell that holds `key`, if there is room. Who
/// sneaks places beside it instead, but not snow.
pub(super) fn one_more(
    key: &str,
    block: &str,
    sneaking: bool,
    tables: &RegistryTables,
    tags: &BlockTags,
) -> Option<u32> {
    let (here, props) = parse_state_key(key);
    if here != block || sneaking && block != "minecraft:snow" {
        return None;
    }
    let (counted, most) = pile(block, tags)?;
    let amount: u8 = props.get(counted)?.parse().ok()?;
    if amount >= most {
        return None;
    }
    let mut more = owned(&props);
    more.insert(counted.to_owned(), (amount + 1).to_string());
    lookup_state(tables, block, &more)
}

/// Whether the growth `key` has a side left for more of itself.
pub(super) fn has_free_side(key: &str) -> bool {
    let props = parse_state_key(key).1;
    is_cover(short(key))
        && COVERED
            .iter()
            .any(|(side, _)| props.get(side) == Some(&"false"))
}

/// The growth `block` in the cell of `around`, which holds `key`, with one more side covered.
pub(super) fn cover_side<F: Fn(BlockPos) -> Option<u32>>(
    block: &str,
    key: &str,
    replaces_clicked: bool,
    request: &PlacementRequest<'_>,
    around: &Around<'_, F>,
) -> Option<u32> {
    let (here, props) = parse_state_key(key);
    let mut props: BTreeMap<String, String> = if here == block {
        owned(&props)
    } else {
        let mut bare = super::default_properties(around.tables, block)?;
        if bare.contains_key("waterlogged") {
            bare.insert("waterlogged".to_owned(), is_water_source(key).to_string());
        }
        bare
    };
    let name = short(block);
    let side = faces_to_try(request, replaces_clicked, false)
        .into_iter()
        .filter_map(|face| COVERED.iter().find(|(_, side)| *side == face.opposite()))
        .find(|(side, face)| {
            props.get(*side).is_some_and(|covered| covered == "false")
                && around.keeps(name, side, *face)
        })?;
    props.insert(side.0.to_owned(), "true".to_owned());
    lookup_state(around.tables, block, &props)
}

/// The states of a spike to try in a cell, the one the player looks for first: it hangs for who
/// looks up. Who sneaks does not merge it with the tip before it.
pub(super) fn spikes<F: Fn(BlockPos) -> Option<u32>>(
    block: &str,
    key: &str,
    request: &PlacementRequest<'_>,
    around: &Around<'_, F>,
) -> [Option<u32>; 2] {
    let first = if request.pitch < 0.0 { "down" } else { "up" };
    let second = if request.pitch < 0.0 { "up" } else { "down" };
    let is_in_water = is_water_source(key).to_string();
    [first, second].map(|direction| {
        let mut props = BTreeMap::from([("vertical_direction", direction)]);
        let thickness = thickness(short(block), &props, around, !request.sneaking);
        props.insert("thickness", thickness);
        props.insert("waterlogged", &is_in_water);
        lookup_state(around.tables, block, &owned(&props))
    })
}

/// Where scaffolding goes that is put on scaffolding: on top of it, or for a click on its top
/// in front of it. It is told as a click on the last one that is there.
pub(super) fn carry_scaffolding<'a>(
    request: &PlacementRequest<'a>,
    is_scaffolding: impl Fn(BlockPos) -> bool,
) -> Option<PlacementRequest<'a>> {
    if request.sneaking || !is_scaffolding(request.clicked_pos) {
        return None;
    }
    let face = match request.face {
        Face::Up => horizontal_from_yaw(request.yaw),
        _ => Face::Up,
    };
    let mut last = request.clicked_pos;
    let mut steps = 0;
    while is_scaffolding(face.step(last)) {
        last = face.step(last);
        steps += u8::from(face.is_horizontal());
        if steps >= SCAFFOLD_REACH {
            return None;
        }
    }
    Some(PlacementRequest {
        clicked_pos: last,
        face,
        ..*request
    })
}
