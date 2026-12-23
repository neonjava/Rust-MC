//! One chunk column of the shared world, stored as 26.3 block-state ids.
//!
//! Why: players build with any block, so the world stores protocol state ids
//! rather than a fixed block enum. Sections that hold a single state (open
//! air, solid rock) keep one value instead of 4,096.
//! Done: reads, writes with section promotion, conversion to the chunk
//! adapter's column for encoding; the text of its signs and
//! what its saved block entities show.
//! TODO: palette compression of mixed sections in memory (a full section costs
//! 8 KiB).

use crate::chunk_adapter::{
    CHUNK_BIOMES, CHUNK_SIDE, EncodeError, OVERWORLD_HEIGHT, OVERWORLD_MIN_Y, SECTION_CELLS,
    SECTION_HEIGHT, SECTIONS, VanillaChunk,
};

use crate::storage::shown::Shown;
use crate::storage::signs::{Sign, Signs};

/// Highest buildable Y (exclusive) in the overworld.
pub const MAX_Y: i32 = OVERWORLD_MIN_Y + OVERWORLD_HEIGHT as i32;

/// A read view of one section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionCells<'a> {
    Uniform(u32),
    Mixed(&'a [u16]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Section {
    Uniform(u32),
    Mixed(Box<[u16]>),
}

/// One scheduled block or fluid tick stored in a chunk (`block_ticks` /
/// `fluid_ticks`), matching the Java 26.3 Anvil NBT layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedTick {
    /// Block or fluid registry identifier (NBT field `i`).
    pub target: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Relative ticks until execution from chunk `LastUpdate` (NBT field `t`).
    pub delay: i32,
    /// Vanilla tick priority, lower runs earlier (NBT field `p`, 0 = normal).
    pub priority: i32,
}

/// One 16x384x16 column.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub x: i32,
    pub z: i32,
    sections: Vec<Section>,
    biomes: Vec<u32>,
    block_ticks: Vec<SavedTick>,
    fluid_ticks: Vec<SavedTick>,
    signs: Signs,
    shown: Shown,
}

fn cell(x: usize, local_y: usize, z: usize) -> usize {
    x + z * CHUNK_SIDE + local_y * CHUNK_SIDE * CHUNK_SIDE
}

impl Column {
    /// A column of one state and one biome.
    pub fn filled(x: i32, z: i32, state: u32, biome: u32) -> Self {
        Self {
            x,
            z,
            sections: vec![Section::Uniform(state); SECTIONS],
            biomes: vec![biome; CHUNK_BIOMES],
            block_ticks: Vec::new(),
            fluid_ticks: Vec::new(),
            signs: Signs::new(),
            shown: Shown::default(),
        }
    }

    /// A column from all its states, bottom to top in section order, and its
    /// biome cells.
    pub fn from_cells(x: i32, z: i32, cells: &[u16], biomes: &[u16]) -> Self {
        let mut column = Self::filled(x, z, 0, 0);
        for (section, cells) in cells.chunks(SECTION_CELLS).enumerate() {
            column.set_cells(section, cells);
        }
        column.set_biomes(biomes.iter().copied().map(u32::from).collect());
        column
    }

    /// Every state, bottom to top in section order.
    pub fn cells(&self) -> Vec<u16> {
        let mut states = Vec::with_capacity(SECTIONS * SECTION_CELLS);
        for section in &self.sections {
            match section {
                // Uniform sections hold ids that came from 16-bit cells or
                // from the registry table, which is smaller than that.
                Section::Uniform(state) => {
                    states.extend(std::iter::repeat_n(
                        u16::try_from(*state).unwrap_or(0),
                        SECTION_CELLS,
                    ));
                }
                Section::Mixed(cells) => states.extend_from_slice(cells),
            }
        }
        states
    }

    /// Splits an absolute Y into section and local row, if in range.
    fn locate(y: i32) -> Option<(usize, usize)> {
        if !(OVERWORLD_MIN_Y..MAX_Y).contains(&y) {
            return None;
        }
        let row = (y - OVERWORLD_MIN_Y) as usize;
        Some((row / SECTION_HEIGHT, row % SECTION_HEIGHT))
    }

    /// The state at local `x`, `z` (0..16) and absolute `y`.
    pub fn get(&self, x: usize, y: i32, z: usize) -> Option<u32> {
        let (section, row) = Self::locate(y)?;
        if x >= CHUNK_SIDE || z >= CHUNK_SIDE {
            return None;
        }
        Some(match &self.sections[section] {
            Section::Uniform(state) => *state,
            Section::Mixed(cells) => u32::from(cells[cell(x, row, z)]),
        })
    }

    /// The state of all blocks in the section at the height `y`, if they are known
    /// to be the same.
    pub fn uniform_at(&self, y: i32) -> Option<u32> {
        match self.sections[Self::locate(y)?.0] {
            Section::Uniform(state) => Some(state),
            Section::Mixed(_) => None,
        }
    }

    /// The first height above all sections that are not only `air`. `None` if there
    /// are only such.
    pub fn top_of_sections(&self, air: impl Fn(u32) -> bool) -> Option<i32> {
        let is_empty =
            |section: &Section| matches!(section, Section::Uniform(state) if air(*state));
        let highest = self
            .sections
            .iter()
            .rposition(|section| !is_empty(section))?;
        Some(OVERWORLD_MIN_Y + ((highest + 1) * SECTION_HEIGHT) as i32)
    }

    /// The section that holds the height `y`, if it is in the world.
    pub fn section_of(y: i32) -> Option<usize> {
        Self::locate(y).map(|(section, _)| section)
    }

    /// One bit for each section that holds a state for which `wanted` holds.
    pub fn sections_with(&self, wanted: impl Fn(u32) -> bool) -> u32 {
        self.sections
            .iter()
            .enumerate()
            .filter(|(_, section)| match section {
                Section::Uniform(state) => wanted(*state),
                Section::Mixed(cells) => cells.iter().any(|state| wanted(u32::from(*state))),
            })
            .fold(0, |bits, (section, _)| bits | 1 << section)
    }

    /// Where the blocks for which `wanted` holds are, in these sections (one bit
    /// for each).
    pub fn positions_of(
        &self,
        sections: u32,
        wanted: impl Fn(u32) -> bool,
    ) -> impl Iterator<Item = (i32, i32, i32)> {
        (0..self.sections.len())
            .filter(move |section| sections >> section & 1 == 1)
            .flat_map(|section| (0..SECTION_CELLS).map(move |number| (section, number)))
            .map(|(section, number)| self.cell_at(section, number))
            .filter(move |(_, state)| wanted(*state))
            .map(|(at, _)| at)
    }

    /// The block with this number in a section, which must exist, and where in
    /// the world it is. Numbers past the last block start again.
    pub fn cell_at(&self, section: usize, number: usize) -> ((i32, i32, i32), u32) {
        let number = number % SECTION_CELLS;
        let layer = CHUNK_SIDE * CHUNK_SIDE;
        let at = (
            self.x * CHUNK_SIDE as i32 + (number % CHUNK_SIDE) as i32,
            OVERWORLD_MIN_Y + (section * SECTION_HEIGHT + number / layer) as i32,
            self.z * CHUNK_SIDE as i32 + (number % layer / CHUNK_SIDE) as i32,
        );
        let state = match &self.sections[section] {
            Section::Uniform(state) => *state,
            Section::Mixed(cells) => u32::from(cells[number]),
        };
        (at, state)
    }

    /// Whether every block from local `x`, `z` and absolute `y` up is `open`.
    pub fn is_open_above(&self, x: usize, y: i32, z: usize, open: impl Fn(u32) -> bool) -> bool {
        let Some((first, row)) = Self::locate(y) else {
            return y >= MAX_Y;
        };
        if x >= CHUNK_SIDE || z >= CHUNK_SIDE {
            return false;
        }
        self.sections[first..]
            .iter()
            .enumerate()
            .all(|(n, section)| {
                let row = if n == 0 { row } else { 0 };
                match section {
                    Section::Uniform(state) => open(*state),
                    Section::Mixed(cells) => {
                        (row..SECTION_HEIGHT).all(|row| open(u32::from(cells[cell(x, row, z)])))
                    }
                }
            })
    }

    /// The height of the highest block at local `x`, `z` that `is_wanted`.
    pub fn highest(&self, x: usize, z: usize, is_wanted: impl Fn(u32) -> bool) -> Option<i32> {
        if x >= CHUNK_SIDE || z >= CHUNK_SIDE {
            return None;
        }
        self.sections
            .iter()
            .enumerate()
            .rev()
            .find_map(|(section, blocks)| {
                let row = match blocks {
                    Section::Uniform(state) => is_wanted(*state).then_some(SECTION_HEIGHT - 1),
                    Section::Mixed(cells) => (0..SECTION_HEIGHT)
                        .rev()
                        .find(|row| is_wanted(u32::from(cells[cell(x, *row, z)]))),
                }?;
                Some(OVERWORLD_MIN_Y + (section * SECTION_HEIGHT + row) as i32)
            })
    }

    /// Sets one block and returns the previous state, or `None` when the
    /// position is outside the column.
    pub fn set(&mut self, x: usize, y: i32, z: usize, state: u32) -> Option<u32> {
        let (section, row) = Self::locate(y)?;
        if x >= CHUNK_SIDE || z >= CHUNK_SIDE {
            return None;
        }
        let narrow = u16::try_from(state).ok()?;
        let slot = &mut self.sections[section];
        if let Section::Uniform(current) = *slot {
            if current == state {
                return Some(current);
            }
            let current = u16::try_from(current).ok()?;
            *slot = Section::Mixed(vec![current; SECTION_CELLS].into_boxed_slice());
        }
        match slot {
            Section::Mixed(cells) => {
                let previous = std::mem::replace(&mut cells[cell(x, row, z)], narrow);
                Some(u32::from(previous))
            }
            Section::Uniform(_) => None,
        }
    }

    /// One section's cells, if `section` is in range.
    pub fn section(&self, section: usize) -> Option<SectionCells<'_>> {
        Some(match self.sections.get(section)? {
            Section::Uniform(state) => SectionCells::Uniform(*state),
            Section::Mixed(cells) => SectionCells::Mixed(cells),
        })
    }

    /// Replaces one section; `cells` must hold 4,096 states in section order.
    /// A section of one repeated state is stored as a single value.
    pub fn set_section(&mut self, section: usize, cells: Vec<u32>) -> bool {
        let narrow: Result<Vec<u16>, _> = cells.into_iter().map(u16::try_from).collect();
        narrow.is_ok_and(|cells| self.set_cells(section, &cells))
    }

    fn set_cells(&mut self, section: usize, cells: &[u16]) -> bool {
        if cells.len() != SECTION_CELLS || section >= self.sections.len() {
            return false;
        }
        self.sections[section] = match cells.first() {
            Some(first) if cells.iter().all(|state| state == first) => {
                Section::Uniform(u32::from(*first))
            }
            _ => Section::Mixed(cells.into()),
        };
        true
    }

    /// The biome at a block, by its network id.
    pub fn biome_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let layer = usize::try_from(y.checked_sub(crate::worldgen::MIN_Y)?).ok()? / 4;
        let (x, z) = (x.rem_euclid(16) as usize / 4, z.rem_euclid(16) as usize / 4);
        self.biomes
            .get(crate::worldgen::chunk::biome_cell(x, layer, z))
            .copied()
    }

    /// Every biome cell, in the chunk adapter's order.
    pub fn biomes(&self) -> &[u32] {
        &self.biomes
    }

    /// Replaces the biome cells; `biomes` must cover the whole column.
    pub fn set_biomes(&mut self, biomes: Vec<u32>) -> bool {
        if biomes.len() != CHUNK_BIOMES {
            return false;
        }
        self.biomes = biomes;
        true
    }

    /// Fills a whole section with one state.
    pub fn fill_section(&mut self, section: usize, state: u32) {
        if let Some(slot) = self.sections.get_mut(section) {
            *slot = Section::Uniform(state);
        }
    }

    /// Sets every biome cell of the 4x4 column at biome cell `bx`, `bz`.
    pub fn set_biome_column(&mut self, bx: usize, bz: usize, biome: u32) {
        let side = crate::chunk_adapter::SECTION_BIOME_SIDE;
        for layer in 0..CHUNK_BIOMES / (side * side) {
            self.biomes[bx + bz * side + layer * side * side] = biome;
        }
    }

    /// Bytes this column holds in memory, for budgeting.
    pub fn memory_bytes(&self) -> usize {
        let mixed = self
            .sections
            .iter()
            .filter(|s| matches!(s, Section::Mixed(_)))
            .count();
        mixed * SECTION_CELLS * size_of::<u16>() + self.biomes.len() * 4
    }

    /// Scheduled block ticks saved with this column.
    pub fn block_ticks(&self) -> &[SavedTick] {
        &self.block_ticks
    }

    /// Scheduled fluid ticks saved with this column.
    pub fn fluid_ticks(&self) -> &[SavedTick] {
        &self.fluid_ticks
    }

    /// Replaces the scheduled block and fluid ticks saved with this column.
    pub fn set_ticks(&mut self, block_ticks: Vec<SavedTick>, fluid_ticks: Vec<SavedTick>) {
        self.block_ticks = block_ticks;
        self.fluid_ticks = fluid_ticks;
    }

    /// What is written on the signs in this column. A sign without an entry is
    /// blank.
    pub fn signs(&self) -> &Signs {
        &self.signs
    }

    /// Replaces what is written on the signs in this column.
    pub fn set_signs(&mut self, signs: Signs) {
        self.signs = signs;
    }

    /// Replaces or removes what is known about the sign at `pos`.
    pub fn set_sign(&mut self, pos: (i32, i32, i32), sign: Option<Sign>) {
        match sign {
            Some(sign) => self.signs.insert(pos, sign),
            None => self.signs.remove(&pos),
        };
    }

    /// The block entities of the saved column that show data.
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Replaces them.
    pub fn set_shown(&mut self, shown: Shown) {
        self.shown = shown;
    }

    /// Forgets the one at `pos`, where another block now stands.
    pub fn forget_shown(&mut self, pos: (i32, i32, i32)) {
        self.shown.forget(pos);
    }

    /// The full column in the chunk adapter's layout, for encoding.
    pub fn to_adapter(&self) -> Result<VanillaChunk, EncodeError> {
        let mut states = Vec::with_capacity(SECTIONS * SECTION_CELLS);
        for section in &self.sections {
            match section {
                Section::Uniform(state) => {
                    states.extend(std::iter::repeat_n(*state, SECTION_CELLS))
                }
                Section::Mixed(cells) => states.extend(cells.iter().copied().map(u32::from)),
            }
        }
        VanillaChunk::new(self.x, self.z, states, self.biomes.clone())
    }
}

#[cfg(test)]
mod tests;
