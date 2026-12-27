//! Shapes that plants, dripstone and scaffolding take from more of their kind beside them.
//!
//! Why: a stack of dripstone is thick below and thin at its tip, chorus plants join each
//! other, and a dripleaf that carries another becomes a stem, as on the official server.
//! Done: pointed dripstone and sulfur spikes with their merged tips, chorus plants, mushroom
//! blocks, big dripleaves, hanging moss, bamboo shoots, note blocks, and the distance that
//! scaffolding counts from where it stands.
//! TODO: the upper part of pale moss carpets, which grows by chance.
//! Sources: clicks compared on the official Java 26.3 server (docs/provenance/blocks.md).

use std::collections::BTreeMap;

use super::growths::{Around, short};
use super::notes::instrument;
use super::surfaces::{Grip, holds};
use super::{BlockPos, Face, lookup_state, parse_state_key};

type Props<'a> = BTreeMap<&'a str, &'a str>;

/// The distance of scaffolding that stands on nothing. It falls.
pub(super) const TOO_FAR: u8 = 7;

/// The six sides of a block by the name of their property.
const SIDES: [(&str, Face); 6] = [
    ("down", Face::Down),
    ("up", Face::Up),
    ("north", Face::North),
    ("south", Face::South),
    ("west", Face::West),
    ("east", Face::East),
];

/// Whether `name` is a stone that grows in tips, up or down.
pub(super) fn is_spike(name: &str) -> bool {
    matches!(name, "pointed_dripstone" | "sulfur_spike")
}

/// The state of `key` that fits the blocks around it; `None` for blocks without such a shape.
pub(super) fn joined<F: Fn(BlockPos) -> Option<u32>>(
    key: &str,
    around: &Around<'_, F>,
) -> Option<u32> {
    let (block, props) = parse_state_key(key);
    let name = short(key);
    let is_beside =
        |side: Face, name: &str| around.next(side).is_some_and(|key| short(key) == name);
    let changes: Vec<(&str, String)> = match name {
        _ if is_spike(name) => {
            let is_merged = props.get("thickness") == Some(&"tip_merge");
            vec![(
                "thickness",
                thickness(name, &props, around, is_merged).to_owned(),
            )]
        }
        "chorus_plant" => {
            let joins = |side| {
                is_beside(side, "chorus_plant")
                    || is_beside(side, "chorus_flower")
                    || side == Face::Down && is_beside(side, "end_stone")
            };
            SIDES
                .map(|(name, side)| (name, joins(side).to_string()))
                .into()
        }
        "brown_mushroom_block" | "red_mushroom_block" | "mushroom_stem" => {
            // A side that was covered once stays open for good.
            let touching = SIDES.iter().filter(|(_, side)| is_beside(*side, name));
            touching
                .map(|(side, _)| (*side, false.to_string()))
                .collect()
        }
        "pale_hanging_moss" => vec![("tip", (!is_beside(Face::Down, name)).to_string())],
        "scaffolding" => {
            let distance = scaffold_distance(around);
            let hangs = distance > 0 && !is_beside(Face::Down, name);
            vec![
                ("distance", distance.to_string()),
                ("bottom", hangs.to_string()),
            ]
        }
        "note_block" => {
            let named = |side| around.next(side).map_or("air", short);
            let instrument = instrument(named(Face::Up), named(Face::Down));
            vec![("instrument", instrument.to_owned())]
        }
        "big_dripleaf" if is_beside(Face::Up, name) => {
            let kept = props.iter().filter(|(name, _)| **name != "tilt");
            let kept = kept.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
            return lookup_state(
                around.tables,
                "minecraft:big_dripleaf_stem",
                &kept.collect(),
            );
        }
        "bamboo_sapling" if is_beside(Face::Up, "bamboo") => {
            return around
                .tables
                .state("minecraft:bamboo")
                .ok()
                .map(|state| state.id);
        }
        _ => return None,
    };
    let mut wanted = owned(&props);
    for (name, value) in changes {
        wanted.insert(name.to_owned(), value);
    }
    lookup_state(around.tables, block, &wanted)
}

/// The properties of a state as they are looked up.
pub(super) fn owned(props: &Props) -> BTreeMap<String, String> {
    let pairs = props.iter();
    pairs
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

/// How thick the spike `name` is, by what stands before its tip and behind it. Two tips that
/// meet merge if `merges`, or if the other one did already.
pub(super) fn thickness<F: Fn(BlockPos) -> Option<u32>>(
    name: &str,
    props: &Props,
    around: &Around<'_, F>,
    merges: bool,
) -> &'static str {
    let direction = props.get("vertical_direction").copied().unwrap_or("up");
    let ahead = if direction == "up" {
        Face::Up
    } else {
        Face::Down
    };
    // The direction and thickness of more of its kind.
    let more = |side: Face| {
        let next = around.next(side).filter(|key| short(key) == name)?;
        let next = parse_state_key(next).1;
        Some((
            next.get("vertical_direction").copied()?,
            next.get("thickness").copied()?,
        ))
    };
    match more(ahead) {
        Some((other, thickness)) if other != direction => {
            if merges || thickness == "tip_merge" {
                "tip_merge"
            } else {
                "tip"
            }
        }
        None => "tip",
        Some((_, "tip" | "tip_merge")) => "frustum",
        Some(_) => match more(ahead.opposite()) {
            Some((other, _)) if other == direction => "middle",
            _ => "base",
        },
    }
}

/// How far the scaffolding at `around` reaches out from where it stands.
fn scaffold_distance<F: Fn(BlockPos) -> Option<u32>>(around: &Around<'_, F>) -> u8 {
    let distance = |key: &str| {
        let far = parse_state_key(key).1.get("distance")?.parse::<u8>().ok()?;
        (short(key) == "scaffolding").then_some(far)
    };
    let below = around.next(Face::Down);
    let own = match below.and_then(distance) {
        Some(far) => far,
        None if below.is_some_and(|key| holds(key, Face::Up, Grip::Whole, around.tags)) => 0,
        None => TOO_FAR,
    };
    let beside = super::support::SIDES.iter();
    let beside = beside.filter_map(|side| around.next(*side).and_then(distance));
    beside.map(|far| far + 1).fold(own, u8::min)
}
