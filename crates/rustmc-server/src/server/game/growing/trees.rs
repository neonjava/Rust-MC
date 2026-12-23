//! Saplings that become trees.
//!
//! Why: wood runs out unless what is felled grows again.
//!
//! Measured on the official Java 26.3 server (docs/provenance/growing.md):
//! - One random tick in seven, with light of level 9 above it, brings a
//!   sapling to its second stage and then to a tree.
//! - Each sapling grows into certain trees of the official data. Four in a
//!   square give the big spruce, jungle, dark oak and pale oak trees; the last
//!   two grow in no other way.
//! - A tree without room does not grow, and the sapling stays.
//!
//! Done: every sapling, and mangrove propagules on the tree and in the ground.

use super::crops::GROWTH_LIGHT;
use super::{Pos, up};
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::worldgen::Region;
use crate::worldgen::blocks::AIR;
use crate::worldgen::chunk::TerrainChunk;
use crate::worldgen::region::Decoration;

const SAPLING_CHANCE: u32 = 7;
/// A propagule on its tree gets older with every random tick.
pub(super) const HANGING_CHANCE: u32 = 1;
/// How far flowers count for a tree with bees, to the sides and up or down.
const FLOWER_REACH: (i32, i32) = (2, 1);
/// The four squares that a sapling can be part of, by their north-west corner.
const CORNERS: [(i32, i32); 4] = [(0, 0), (-1, 0), (0, -1), (-1, -1)];
const SQUARE: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];

/// Trees to choose from, each with its weight.
type Trees = &'static [(&'static str, u32)];

/// What a sapling grows into.
struct Kind {
    sapling: &'static str,
    alone: Trees,
    /// The same with a flower near by.
    by_flowers: Trees,
    in_a_square: Trees,
}

const NONE: Trees = &[];

const KINDS: [Kind; 11] = [
    Kind {
        sapling: "minecraft:oak_sapling",
        alone: &[("oak", 9), ("fancy_oak", 1)],
        by_flowers: &[("oak_bees_005", 9), ("fancy_oak_bees_005", 1)],
        in_a_square: NONE,
    },
    Kind {
        sapling: "minecraft:birch_sapling",
        alone: &[("birch", 1)],
        by_flowers: &[("birch_bees_005", 1)],
        in_a_square: NONE,
    },
    Kind {
        sapling: "minecraft:spruce_sapling",
        alone: &[("spruce", 1)],
        by_flowers: NONE,
        in_a_square: &[("mega_spruce", 1), ("mega_pine", 1)],
    },
    Kind {
        sapling: "minecraft:jungle_sapling",
        alone: &[("jungle_tree_no_vine", 1)],
        by_flowers: NONE,
        in_a_square: &[("mega_jungle_tree", 1)],
    },
    Kind {
        sapling: "minecraft:acacia_sapling",
        alone: &[("acacia", 1)],
        by_flowers: NONE,
        in_a_square: NONE,
    },
    Kind {
        sapling: "minecraft:cherry_sapling",
        alone: &[("cherry", 1)],
        by_flowers: &[("cherry_bees_005", 1)],
        in_a_square: NONE,
    },
    Kind {
        sapling: "minecraft:poplar_sapling",
        alone: &[
            ("orange_poplar", 1),
            ("red_poplar", 1),
            ("yellow_poplar", 1),
        ],
        by_flowers: NONE,
        in_a_square: NONE,
    },
    Kind {
        sapling: "minecraft:mangrove_propagule",
        alone: &[("tall_mangrove", 17), ("mangrove", 3)],
        by_flowers: NONE,
        in_a_square: NONE,
    },
    Kind {
        sapling: "minecraft:dark_oak_sapling",
        alone: NONE,
        by_flowers: NONE,
        in_a_square: &[("dark_oak", 1)],
    },
    Kind {
        sapling: "minecraft:pale_oak_sapling",
        alone: NONE,
        by_flowers: NONE,
        in_a_square: &[("pale_oak_bonemeal", 1)],
    },
    Kind {
        sapling: "minecraft:azalea",
        alone: &[("azalea_tree", 1)],
        by_flowers: NONE,
        in_a_square: NONE,
    },
];

/// What bone meal grows that no sapling does.
const MEAL_FEATURES: [&str; 4] = [
    "huge_brown_mushroom",
    "huge_red_mushroom",
    "moss_patch_bonemeal",
    "pale_moss_patch_bonemeal",
];

/// The features that saplings and bone meal need.
pub(in crate::server) fn tree_names() -> Vec<&'static str> {
    KINDS
        .iter()
        .flat_map(|kind| [kind.alone, kind.by_flowers, kind.in_a_square])
        .flatten()
        .map(|(name, _)| *name)
        .chain(MEAL_FEATURES)
        .collect()
}

impl Game {
    pub(super) fn grow_sapling(&mut self, pos: Pos, key: &str) {
        if self.once_in(SAPLING_CHANCE) && self.is_lit(up(pos), GROWTH_LIGHT) {
            self.ripen_sapling(pos, key);
        }
    }

    /// Brings the sapling `key` one stage further: the second, then a tree.
    pub(super) fn ripen_sapling(&mut self, pos: Pos, key: &str) {
        if super::value(key, "stage") == Some("0") {
            self.put(pos, &super::changed(key, &[("stage", "1")]));
        } else {
            self.grow_tree(pos, split_state(key).0);
        }
    }

    /// Puts a tree where `sapling` stands, if there is room for one.
    pub(super) fn grow_tree(&mut self, pos: Pos, sapling: &str) -> bool {
        let Some(kind) = KINDS.iter().find(|kind| kind.sapling == sapling) else {
            return false;
        };
        let square = (!kind.in_a_square.is_empty())
            .then(|| self.square_of(pos, sapling))
            .flatten();
        let (trees, at, taken): (_, _, &[(i32, i32)]) = match square {
            Some(corner) => (kind.in_a_square, corner, &SQUARE),
            None if !kind.by_flowers.is_empty() && self.has_flower_near(pos) => {
                (kind.by_flowers, pos, &SQUARE[..1])
            }
            None => (kind.alone, pos, &SQUARE[..1]),
        };
        let Some(tree) = self.choose(trees) else {
            return false;
        };
        let taken: Vec<Pos> = taken
            .iter()
            .map(|(dx, dz)| (at.0 + dx, at.1, at.2 + dz))
            .collect();
        self.plant(tree, at, &taken)
    }

    fn choose(&mut self, trees: Trees) -> Option<&'static str> {
        let total: u32 = trees.iter().map(|(_, weight)| weight).sum();
        let mut rolled = if total > 0 {
            self.random.next_int_bounded(total)
        } else {
            return None;
        };
        trees.iter().find_map(|(name, weight)| {
            let chosen = rolled < *weight;
            rolled = rolled.saturating_sub(*weight);
            chosen.then_some(*name)
        })
    }

    /// The north-west corner of a square of four of these saplings.
    fn square_of(&self, (x, y, z): Pos, sapling: &str) -> Option<Pos> {
        CORNERS
            .iter()
            .map(|(dx, dz)| (x + dx, y, z + dz))
            .find(|corner| {
                SQUARE
                    .iter()
                    .all(|(dx, dz)| self.name_at((corner.0 + dx, y, corner.2 + dz)) == sapling)
            })
    }

    fn has_flower_near(&self, (x, y, z): Pos) -> bool {
        let (side, height) = FLOWER_REACH;
        (-height..=height).any(|dy| {
            (-side..=side).any(|dx| {
                (-side..=side).any(|dz| {
                    let near = self.name_at((x + dx, y + dy, z + dz));
                    self.block_tags.contains("minecraft:bee_attractive", near)
                })
            })
        })
    }

    /// Draws the feature `name` at `at` into the world. The blocks at `taken`
    /// make way for it; without room for it everything stays as it is.
    pub(super) fn plant(&mut self, name: &str, at: Pos, taken: &[Pos]) -> bool {
        let Some(drawn) = self.draw(name, at, taken) else {
            return false;
        };
        for pos in taken {
            let left = self.cleared(*pos);
            self.put(*pos, left);
        }
        for (pos, state) in drawn {
            if self.store.block(pos.0, pos.1, pos.2) != Some(state) {
                self.set_block(pos, state);
            }
        }
        true
    }

    /// The blocks that the feature `name` changes when it is drawn at `at`,
    /// each with its last state. All chunks around must be loaded.
    fn draw(&mut self, name: &str, at: Pos, taken: &[Pos]) -> Option<Vec<(Pos, u32)>> {
        let seed = self.random.next_long() as i64;
        let blocks = self.store.light_blocks()?;
        let (chunk_x, chunk_z) = (at.0.div_euclid(16), at.2.div_euclid(16));
        let mut chunks = Vec::with_capacity(9);
        for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
            let (x, z) = (chunk_x + dx, chunk_z + dz);
            let column = self.store.column((x, z))?;
            let mut chunk = TerrainChunk::empty_in(Vec::new(), x, z);
            chunk.blocks = column.cells();
            for pos in taken {
                let left = if self.has_water(*pos) {
                    blocks.default_state("minecraft:water")?
                } else {
                    AIR
                };
                if (pos.0.div_euclid(16), pos.2.div_euclid(16)) == (x, z) {
                    let (x, z) = (pos.0.rem_euclid(16) as usize, pos.2.rem_euclid(16) as usize);
                    chunk.set(x, pos.1, z, left);
                }
            }
            chunks.push(chunk);
        }
        let around: [&TerrainChunk; 9] = chunks.iter().collect::<Vec<_>>().try_into().ok()?;
        let region = Region::new(blocks, around);
        let decoration = self.store.planted()?.place(name, region, at, seed)?;
        Some(last_writes(&decoration, (chunk_x, chunk_z)))
    }
}

/// The blocks a decoration around the chunk `(x, z)` leaves, in the order they
/// were first written.
fn last_writes(decoration: &Decoration, (x, z): (i32, i32)) -> Vec<(Pos, u32)> {
    let mut left: Vec<(Pos, u32)> = Vec::new();
    for (slot, writes) in decoration.writes.iter().enumerate() {
        let origin = (
            (x + slot as i32 % 3 - 1) * 16,
            (z + slot as i32 / 3 - 1) * 16,
        );
        let mut places = std::collections::HashMap::new();
        for (index, state) in writes {
            let place = *places.entry(*index).or_insert_with(|| {
                left.push((position(origin, *index as usize), 0));
                left.len() - 1
            });
            left[place].1 = u32::from(*state);
        }
    }
    left
}

/// Where the cell `index` of the chunk that starts at `origin` is.
fn position((x, z): (i32, i32), index: usize) -> Pos {
    let (row, layer) = (index / 256, index % 256);
    (
        x + (layer % 16) as i32,
        crate::worldgen::MIN_Y + row as i32,
        z + (layer / 16) as i32,
    )
}
