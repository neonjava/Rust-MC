//! What blocks mean to a mob that looks for its way.
//!
//! Why: the search asks for the same few blocks thousands of times, so each
//! block state is judged once and then only looked up.
//! Done: water, lava, fire, campfires, magma, honey, powder snow and what
//! stings, with the costs of the official server.
//! TODO: rails, cocoa and dripstone; doors by who can open them.
//!
//! Source: minecraft.wiki `Mob AI`, revision 3929102 (`Pathfinding penalties`).

use std::collections::HashMap;

use super::super::Game;
use super::super::explosion::shapes::Cuboid;
use super::super::falling::split_state;
use super::super::fluids::{FluidKind, fluid_state_of_name};
use super::super::movement::WorldBlocks;
use super::super::movement::room::Blocks;
use super::{Cell, Dares, Terrain};
use crate::vanilla::feature::BlockTags;

/// How a mob sees a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Ground {
    /// Nothing to think of. Walls are a matter of shapes.
    Plain,
    Water,
    Lava,
    /// Burns who is in it.
    Fire,
    /// Burns who stands on it.
    Hot,
    /// Stings who touches it.
    Sharp,
    PowderSnow,
    Honey,
    /// Not loaded.
    Unknown,
}

impl Ground {
    /// The cost of a place beside something feared.
    pub(super) const BESIDE: f64 = 8.0;
    const WATER: f64 = 8.0;
    const HONEY: f64 = 8.0;
    const FIRE: f64 = 16.0;

    pub(super) fn of(state: &str, tags: &BlockTags) -> Self {
        let (base, properties) = split_state(state);
        match base.strip_prefix("minecraft:").unwrap_or(base) {
            "fire" | "soul_fire" | "lava_cauldron" => Self::Fire,
            "magma_block" => Self::Hot,
            "cactus" | "sweet_berry_bush" | "wither_rose" => Self::Sharp,
            "powder_snow" => Self::PowderSnow,
            "honey_block" => Self::Honey,
            _ if tags.contains("minecraft:campfires", base)
                && !properties.split(',').any(|pair| pair == "lit=false") =>
            {
                Self::Fire
            }
            _ => match fluid_state_of_name(state).map(|fluid| fluid.kind) {
                Some(FluidKind::Lava) => Self::Lava,
                Some(FluidKind::Water) => Self::Water,
                None => Self::Plain,
            },
        }
    }

    fn fire(dares: Dares) -> Option<f64> {
        dares.fire.then_some(Self::FIRE)
    }

    /// What it costs to be in it, or `None` if nobody goes there.
    pub(super) fn inside(self, dares: Dares) -> Option<f64> {
        match self {
            Self::Plain | Self::Hot | Self::Honey => Some(0.0),
            Self::Water => Some(if dares.water { 0.0 } else { Self::WATER }),
            Self::Fire => Self::fire(dares),
            Self::Lava | Self::Sharp | Self::PowderSnow | Self::Unknown => None,
        }
    }

    /// What it costs to stand on it, or `None` if nobody does.
    pub(super) fn below(self, dares: Dares) -> Option<f64> {
        match self {
            Self::Hot => Self::fire(dares),
            Self::Honey => Some(Self::HONEY),
            Self::Sharp | Self::Unknown => None,
            _ => Some(0.0),
        }
    }

    /// Whether mobs keep a block away from it if they can.
    pub(super) fn is_feared_beside(self, dares: Dares) -> bool {
        match self {
            Self::Lava | Self::Fire | Self::Hot | Self::Sharp => true,
            Self::Water => !dares.water,
            _ => false,
        }
    }
}

/// How mobs see each block state, by its id, as far as it was asked for. That
/// cannot change while the server runs.
#[derive(Debug, Default)]
pub(in crate::server::game) struct Grounds(HashMap<u32, Ground>);

/// The world as those see it who look for a way.
pub(super) struct WorldTerrain<'a> {
    blocks: WorldBlocks<'a>,
    grounds: &'a mut Grounds,
}

impl Blocks for WorldTerrain<'_> {
    fn each_box(&mut self, cell: Cell, take: &mut dyn FnMut(&Cuboid)) {
        self.blocks.each_box(cell, take);
    }
}

impl Terrain for WorldTerrain<'_> {
    fn ground(&mut self, [x, y, z]: Cell) -> Ground {
        let WorldBlocks {
            store,
            tables,
            tags,
            ..
        } = &self.blocks;
        let Some(id) = store.block(x, y, z) else {
            // Above and below the world is nothing, but it is no wall.
            return if store.is_loaded((x.div_euclid(16), z.div_euclid(16))) {
                Ground::Plain
            } else {
                Ground::Unknown
            };
        };
        *self.grounds.0.entry(id).or_insert_with(|| {
            tables
                .state_name(id)
                .map_or(Ground::Unknown, |state| Ground::of(state, tags))
        })
    }
}

impl Game {
    /// Whether a place is in water.
    pub(in crate::server::game) fn is_water_at(&mut self, position: [f64; 3]) -> bool {
        let cell = position.map(|part| part.floor() as i32);
        self.terrain().ground(cell) == Ground::Water
    }

    pub(super) fn terrain(&mut self) -> WorldTerrain<'_> {
        WorldTerrain {
            blocks: WorldBlocks {
                store: &self.store,
                tables: &self.source.tables,
                tags: &self.block_tags,
                shapes: &mut self.mob_walls,
            },
            grounds: &mut self.grounds,
        }
    }
}
