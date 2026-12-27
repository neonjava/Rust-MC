//! How rails join when one is placed.
//!
//! Why: a rail turns towards the rails beside it, climbs a block with a rail on it, and turns
//! those towards itself, as on the official server.
//! Done: straight rails, curves, slopes, and the choice where three or four rails meet;
//! powered, detector and activator rails, which make no curves.
//! TODO: a rail does not change its curve on a redstone signal, nor when a detector rail beside
//! it turns, as there is no redstone yet.
//! Sources: rails placed one after the other on the official Java 26.3 server
//! (docs/provenance/blocks.md).

use std::collections::BTreeMap;

use super::growths::short;
use super::joined::owned;
use super::support::SIDES;
use super::{BlockPos, Face, lookup_state, parse_state_key};
use crate::chunk_adapter::RegistryTables;
use crate::vanilla::feature::BlockTags;

/// Which sides of a rail are joined, in the order of [`SIDES`].
type Joined = [bool; 4];

/// The curves by the two sides they join, the one that wins where more meet first.
const CURVES: [(&str, Face, Face); 4] = [
    ("south_east", Face::South, Face::East),
    ("south_west", Face::South, Face::West),
    ("north_east", Face::North, Face::East),
    ("north_west", Face::North, Face::West),
];

/// Whether `key` is a rail of any kind.
pub(super) fn is_rail(key: &str, tags: &BlockTags) -> bool {
    tags.contains("minecraft:rails", parse_state_key(key).0)
}

/// Whether the rail `key` has an end on that side.
fn leads(key: &str, side: Face) -> bool {
    let props = parse_state_key(key).1;
    let shape = props.get("shape").copied().unwrap_or_default();
    match shape.strip_prefix("ascending_") {
        Some("east" | "west") => matches!(side, Face::East | Face::West),
        Some(_) => matches!(side, Face::North | Face::South),
        None => shape.contains(side.as_str()),
    }
}

/// The rails of the world, with those that were just turned.
struct Rails<'a, F> {
    tables: &'a RegistryTables,
    tags: &'a BlockTags,
    block_at: &'a F,
    turned: Vec<(BlockPos, u32)>,
}

impl<F: Fn(BlockPos) -> Option<u32>> Rails<'_, F> {
    fn rail_at(&self, pos: BlockPos) -> Option<&str> {
        let turned = self.turned.iter().rev().find(|(at, _)| *at == pos);
        let state = turned
            .map(|(_, state)| *state)
            .or_else(|| (self.block_at)(pos))?;
        self.tables
            .state_name(state)
            .filter(|key| is_rail(key, self.tags))
    }

    /// The rail beside `pos` on that side: at its height, one above or one below.
    fn beside(&self, pos: BlockPos, side: Face) -> Option<BlockPos> {
        let next = side.step(pos);
        let heights = [next, Face::Up.step(next), Face::Down.step(next)];
        heights.into_iter().find(|at| self.rail_at(*at).is_some())
    }

    /// The sides on which the rail at `pos` and its neighbour lead to each other.
    fn links(&self, pos: BlockPos) -> Joined {
        let Some(key) = self.rail_at(pos) else {
            return Joined::default();
        };
        SIDES.map(|side| {
            let other = self.beside(pos, side).and_then(|at| self.rail_at(at));
            leads(key, side) && other.is_some_and(|other| leads(other, side.opposite()))
        })
    }

    /// Whether the rail at `pos` can join one on its side `side`: it has two ends.
    fn accepts(&self, pos: BlockPos, side: Face) -> bool {
        let links = self.links(pos);
        links[index(side)] || links.iter().filter(|joined| **joined).count() < 2
    }

    /// Turns the rail at `pos` so that it joins these sides. Where a rail that makes no
    /// curve would have to, a new one keeps its way and an old one runs east and west.
    fn turn(&mut self, pos: BlockPos, joined: Joined, is_new: bool) {
        let Some(key) = self.rail_at(pos) else { return };
        let (block, props) = parse_state_key(key);
        let shape = self.shape(
            pos,
            short(key) == "rail",
            props.get("shape").copied().filter(|_| is_new),
            joined,
        );
        let mut props: BTreeMap<String, String> = owned(&props);
        props.insert("shape".to_owned(), shape);
        if let Some(state) = lookup_state(self.tables, block, &props) {
            self.turned.push((pos, state));
        }
    }

    /// The shape of the rail at `pos` that joins these sides. `new` is the shape it was put
    /// down in, if it was just put down.
    fn shape(&self, pos: BlockPos, bends: bool, new: Option<&str>, joined: Joined) -> String {
        let has = |side: Face| joined[index(side)];
        let along_z = has(Face::North) || has(Face::South);
        let along_x = has(Face::East) || has(Face::West);
        let is_crossing = along_x && along_z;
        if is_crossing && bends {
            let curve = CURVES.iter().find(|(_, one, two)| has(*one) && has(*two));
            if let Some((shape, ..)) = curve {
                return (*shape).to_owned();
            }
        }
        let runs_along_x = if along_x == along_z {
            new.map_or(along_x, |shape| shape == "east_west")
        } else {
            along_x
        };
        // It climbs only if it joins something, but then to any rail. Where both ends could,
        // the last one does.
        let ends = if runs_along_x {
            [Face::West, Face::East]
        } else {
            [Face::South, Face::North]
        };
        let is_above = |side: Face| self.rail_at(Face::Up.step(side.step(pos))).is_some();
        let climbs = |side: &&Face| (along_x || along_z) && is_above(**side);
        match ends.iter().find(climbs) {
            Some(side) => format!("ascending_{}", side.as_str()),
            None if runs_along_x => "east_west".to_owned(),
            None => "north_south".to_owned(),
        }
    }
}

fn index(side: Face) -> usize {
    SIDES
        .iter()
        .position(|known| *known == side)
        .unwrap_or_default()
}

/// The rail `state` as it lies at `pos`, first, and then the rails beside it that turn to it.
pub(super) fn join_rails(
    pos: BlockPos,
    state: u32,
    tables: &RegistryTables,
    tags: &BlockTags,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> Vec<(BlockPos, u32)> {
    let mut rails = Rails {
        tables,
        tags,
        block_at,
        turned: vec![(pos, state)],
    };
    let near = SIDES.map(|side| {
        let other = rails.beside(pos, side);
        other.filter(|at| rails.accepts(*at, side.opposite()))
    });
    rails.turn(pos, near.map(|other| other.is_some()), true);
    for side in SIDES {
        let leads_there = rails.rail_at(pos).is_some_and(|key| leads(key, side));
        let other = rails.beside(pos, side).filter(|_| leads_there);
        if let Some(other) = other.filter(|at| rails.accepts(*at, side.opposite())) {
            let mut joined = rails.links(other);
            joined[index(side.opposite())] = true;
            rails.turn(other, joined, false);
        }
    }
    let mut last: Vec<(BlockPos, u32)> = Vec::new();
    for (at, state) in rails.turned {
        match last.iter_mut().find(|(known, _)| *known == at) {
            Some(known) => known.1 = state,
            None => last.push((at, state)),
        }
    }
    last
}
