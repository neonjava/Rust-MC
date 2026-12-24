//! Whether a plant gets enough light.
//!
//! Why: the server lights whole chunks only when it sends them, and a plant
//! asks far too often for that. It needs just one answer, whether the light
//! reaches a certain level, and light of level 9 comes from at most six blocks
//! away, so a short search around the plant finds it.
//!
//! The search goes backwards along the ways light takes, with the same losses
//! per block and the same closed faces of slabs, stairs and farmland as the
//! light that players get. The time of day does not matter for plants. Snow and
//! ice ask the same about the light of blocks alone, and monsters, which come only
//! where no torch reaches, about both apart.
//!
//! Done: light from the sky and from blocks.
//! Sources: `worldgen::light`; measurements on the official Java 26.3 server
//! with plants in dark rooms (docs/provenance/growing.md).

use super::Pos;
use crate::server::game::Game;
use crate::worldgen::BlockTable;
use crate::worldgen::light::occlusion::Dir;

/// The light under the open sky.
const FULL: u8 = 15;
/// Upwards first: most light comes from there.
const STEPS: [(Dir, Pos); 6] = [
    (Dir::Up, (0, 1, 0)),
    (Dir::North, (0, 0, -1)),
    (Dir::South, (0, 0, 1)),
    (Dir::West, (-1, 0, 0)),
    (Dir::East, (1, 0, 0)),
    (Dir::Down, (0, -1, 0)),
];
/// A block not reached yet.
const UNKNOWN: u8 = u8::MAX;

/// Which light counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Lamp {
    Sky,
    /// Torches, lava and the like.
    Block,
    Any,
}

/// A cube of blocks around the one that is asked about, as large as light of the
/// wanted level can come from.
struct Cube {
    middle: Pos,
    reach: i32,
    width: usize,
}

impl Cube {
    fn new(middle: Pos, level: u8) -> Self {
        let reach = i32::from(FULL.saturating_sub(level));
        Self {
            middle,
            reach,
            width: 2 * reach as usize + 1,
        }
    }

    /// The place of `at` in the cube, if it is near enough.
    fn place(&self, at: Pos) -> Option<usize> {
        let axis = |at: i32, middle: i32| {
            let offset = usize::try_from(at - middle + self.reach).ok()?;
            (offset < self.width).then_some(offset)
        };
        let (x, y) = (axis(at.0, self.middle.0)?, axis(at.1, self.middle.1)?);
        Some((x * self.width + y) * self.width + axis(at.2, self.middle.2)?)
    }
}

impl Game {
    /// Whether the light at `pos` is at least `level`. A block that is not
    /// loaded gives none.
    pub(in crate::server::game) fn is_lit(&self, pos: Pos, level: u8) -> bool {
        // Only the flat world of the tests has no light.
        self.store.light_blocks().is_none_or(|blocks| {
            self.is_lit_from_above(blocks, pos, level)
                || self.finds_light(blocks, pos, level, Lamp::Any)
        })
    }

    /// Whether torches and other blocks alone light `pos` to at least `level`.
    pub(in crate::server::game) fn is_lit_by_blocks(&self, pos: Pos, level: u8) -> bool {
        let furthest = i32::from(FULL.saturating_sub(level));
        self.store.light_blocks().is_some_and(|blocks| {
            // Most snow lies far from any torch.
            self.store.may_glow_near(pos, furthest)
                && self.finds_light(blocks, pos, level, Lamp::Block)
        })
    }

    /// Whether light of one kind reaches `pos` with at least `level`. Where nothing
    /// is known about light, there is only the sky.
    pub(in crate::server::game) fn is_reached(&self, pos: Pos, level: u8, lamp: Lamp) -> bool {
        let Some(blocks) = self.store.light_blocks() else {
            return lamp != Lamp::Block;
        };
        match lamp {
            Lamp::Block => self.is_lit_by_blocks(pos, level),
            Lamp::Sky | Lamp::Any => {
                self.is_lit_from_above(blocks, pos, level)
                    || self.finds_light(blocks, pos, level, lamp)
            }
        }
    }

    /// Whether nothing at all is between `pos` and the sky.
    pub(in crate::server::game) fn is_under_sky(&self, pos: Pos) -> bool {
        let blocks = self.store.light_blocks();
        blocks.is_none_or(|blocks| self.sees_sky(blocks, pos))
    }

    /// Searches around `pos` for light that reaches it with `level`.
    fn finds_light(&self, blocks: &BlockTable, pos: Pos, level: u8, lamp: Lamp) -> bool {
        let state = |(x, y, z): Pos| {
            let state = self.store.block(x, y, z)?;
            u16::try_from(state).ok()
        };
        // How strong the light in each block near by must be.
        let cube = Cube::new(pos, level);
        let mut needed = vec![UNKNOWN; cube.width.pow(3)];
        let mut waiting: Vec<(Pos, u8)> = vec![(pos, level)];
        // The least first, so that each block is worked through once.
        for now in level..=FULL {
            let mut next = 0;
            while let Some(&(at, wanted)) = waiting.get(next) {
                next += 1;
                if wanted != now {
                    continue;
                }
                let Some(here) = state(at) else { continue };
                if (lamp != Lamp::Sky && blocks.emission(here) >= now)
                    || (lamp != Lamp::Block && self.sees_sky(blocks, at))
                {
                    return true;
                }
                let wanted = now + blocks.opacity(here).max(1);
                if wanted > FULL {
                    continue;
                }
                for (dir, (dx, dy, dz)) in STEPS {
                    let from = (at.0 + dx, at.1 + dy, at.2 + dz);
                    let Some(known) = cube.place(from).map(|place| &mut needed[place]) else {
                        continue;
                    };
                    if *known <= wanted {
                        continue;
                    }
                    let Some(there) = state(from) else { continue };
                    // Light comes from `there` to `here`.
                    if !blocks
                        .occlusion(there)
                        .blocks_step(blocks.occlusion(here), dir.opposite())
                    {
                        *known = wanted;
                        waiting.push((from, wanted));
                    }
                }
            }
        }
        false
    }

    /// Whether light from straight above `pos` is enough, under the open sky or
    /// a tree. This answers for most plants without a search.
    fn is_lit_from_above(&self, blocks: &BlockTable, (x, y, z): Pos, level: u8) -> bool {
        let mut wanted = level;
        for y in y.. {
            if self.sees_sky(blocks, (x, y, z)) {
                return true;
            }
            let here = self.store.block(x, y, z);
            let Some(here) = here.and_then(|state| u16::try_from(state).ok()) else {
                return false;
            };
            // Blocks with a shape may close a face: the search knows which.
            wanted += blocks.opacity(here).max(1);
            if wanted > FULL || blocks.occlusion(here).is_shaped() {
                return false;
            }
        }
        false
    }

    /// Whether nothing at all is between the block at `pos` and the sky.
    fn sees_sky(&self, blocks: &BlockTable, (x, y, z): Pos) -> bool {
        self.store.is_open_above(x, y, z, |state| {
            u16::try_from(state).is_ok_and(|state| {
                blocks.opacity(state) == 0 && !blocks.occlusion(state).is_shaped()
            })
        })
    }
}
