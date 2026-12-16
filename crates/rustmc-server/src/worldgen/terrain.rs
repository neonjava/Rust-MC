//! The terrain stage: stone, caves, water, ore veins, surface and carving of
//! one chunk as a pure function of the seed and its position.
//!
//! Why: this is the bulk of generation. Terrain formulas are evaluated at the
//! corners of 4x8x4 cells, a bound over the corners settles most cells as
//! solid or empty at once, and only cells the surface or a cave runs through
//! are worked out block by block.
//! Done: the Overworld before decoration. Not done: structures adapting the
//! terrain; the extra shapes listed in `surface`.
//!
//! Sources: the official world generation data; behaviour checked against
//! `crate::vanilla::generator` and worlds made by the official server.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use super::aquifer::{self, Aquifer, FluidIds, Fluids, Neighbourhood};
use super::biomes::{BiomeTable, Blur, Corners, Hints, nearest, offsets};
use super::blocks::{AIR, BlockTable, State, StateSet};
use super::carve::{self, Carved, Walks};
use super::chunk::{COLUMNS, HEIGHT, MAX_Y, MIN_Y, TerrainChunk, biome_cell, cell, column};
use super::climate::{CORNER_ROWS, Climate, ClimateIds, Corners as CornerColumn};
use super::noise::Rows;
use super::program::{CELL_HEIGHT, CELL_WIDTH, Column, Compiler, Id, Op, Program};
use super::surface::{BiomeSet, Deep, Surface};
use crate::vanilla::aquifer::Fluid;
use crate::vanilla::biome::BiomePlacement;
use crate::vanilla::cache::ShardedBoundedCache;
use crate::vanilla::carver::{Carver, CarverContext, CarverData};
use crate::vanilla::density::{BinaryKind, UnaryKind};
use crate::vanilla::feature::HeightmapKind;
use crate::vanilla::random::PositionalRandomFactory;
use crate::vanilla::surface::{Rule, SurfaceRules};
use crate::vanilla::worldgen::WorldgenData;

/// Cells along each axis of a chunk.
const CELLS_HIGH: usize = HEIGHT / CELL_HEIGHT as usize;
const CELLS_WIDE: usize = 16 / CELL_WIDTH as usize;
const CORNERS_WIDE: usize = CELLS_WIDE + 1;
/// Blocks in one cell.
const CELL_BLOCKS: usize = (CELL_WIDTH * CELL_WIDTH * CELL_HEIGHT) as usize;
/// Blocks the lowest surface row can lie under the estimated surface.
const LAYER_MARGIN: i32 = 14;
/// Rows at the bottom where bedrock replaces everything, veins included.
const BEDROCK_ROWS: usize = 5;

/// Large ore veins: stone replaced along winding bands.
#[derive(Debug)]
struct Vein {
    density: Id,
    richness: Id,
    gap: Id,
    ore: State,
    raw: State,
    filler: State,
    raw_chance: f32,
}

/// Everything fixed about one world's terrain, shared by all workers.
pub struct Terrain {
    pub blocks: Arc<BlockTable>,
    pub biomes: BiomeTable,
    pub blur: Blur,
    program: Program,
    climate: ClimateIds,
    density: Id,
    fluids: Fluids,
    surface: Surface,
    veins: Vec<Vein>,
    vein_random: PositionalRandomFactory,
    carvers: Vec<Option<Carver>>,
    carver_context: CarverContext,
    uncarvable: StateSet,
    world_seed: i64,
    stone: State,
    cave_air: State,
    climates: ShardedBoundedCache<(i32, i32), Arc<Climate>>,
    walks: ShardedBoundedCache<(i32, i32), Arc<Walks>>,
}

/// Chunks whose climate and cave walks stay shared between workers.
const SHARED_CHUNKS: usize = 4_096;

impl Terrain {
    /// Loads the Overworld from a data root for one world seed.
    pub fn load(root: &Path, blocks: Arc<BlockTable>, world_seed: i64) -> Result<Self, String> {
        const SETTINGS: &str = "minecraft:overworld";
        let text = |error: crate::vanilla::worldgen::WorldgenError| error.to_string();
        let data = WorldgenData::load(root).map_err(text)?;
        let engine = data.engine(world_seed);
        let registry = data.registry(&engine);
        let router = data.router(&registry, SETTINGS).map_err(text)?;
        if (router.min_y, router.height) != (MIN_Y, HEIGHT as i32) {
            return Err(format!(
                "a world of {} blocks from y {}",
                router.height, router.min_y
            ));
        }
        let state = |name: &str| {
            blocks
                .default_state(name)
                .ok_or_else(|| format!("unknown block {name}"))
        };
        let stone = state(&router.default_block)?;
        let placement =
            BiomePlacement::load(root, "overworld").ok_or("no biome placement table")?;
        let biomes = BiomeTable::new(placement.entries())?;
        let rule_root = router.material_rule.as_deref().ok_or("no material rule")?;
        let rules =
            SurfaceRules::compile(&data, &engine, &registry, &router, rule_root).map_err(text)?;
        let surface = Surface::compile(&rules, &blocks, &biomes, stone)?;
        let aquifers = router.aquifers.as_ref().ok_or("no aquifers")?;
        if router.default_fluid != Fluid::Water {
            return Err("seas of something other than water".to_owned());
        }

        let mut compiler = Compiler::default();
        let density = compiler.add(&router.final_density)?;
        let climate = ClimateIds {
            temperature: compiler.add(&router.temperature)?,
            vegetation: compiler.add(&router.vegetation)?,
            continents: compiler.add(&router.continents)?,
            erosion: compiler.add(&router.erosion)?,
            ridges: compiler.add(&router.ridges)?,
            depth: compiler.add(&router.depth)?,
            surface: compiler.add(&aquifers.surface_level)?,
        };
        let ids = FluidIds {
            barrier: compiler.add(&aquifers.barrier)?,
            floodedness: compiler.add(&aquifers.fluid_level_floodedness)?,
            spread: compiler.add(&aquifers.fluid_level_spread)?,
            lava: compiler.add(&aquifers.lava)?,
            exclusion: compiler.add(&aquifers.exclusion)?,
        };
        let mut veins = Vec::new();
        collect_veins(&rules.root, &mut compiler, &blocks, &mut veins)?;

        let carver_data = CarverData::load(root).map_err(text)?;
        let mut carvers: Option<Vec<Option<Carver>>> = None;
        for name in &biomes.names {
            let list = carver_data.carvers_for_biome(name).unwrap_or_default();
            let list: Vec<Option<Carver>> = list.iter().map(|c| c.as_deref().cloned()).collect();
            match &carvers {
                None => carvers = Some(list),
                Some(first) if format!("{first:?}") == format!("{list:?}") => {}
                Some(_) => return Err(format!("{name} has caves of its own")),
            }
        }
        Ok(Self {
            blur: Blur::new(world_seed),
            program: compiler.finish()?,
            climate,
            density,
            fluids: Fluids {
                ids,
                points: engine
                    .positional()
                    .from_hash_of("minecraft:aquifer")
                    .fork_positional(),
                sea_level: router.sea_level,
                water: state("minecraft:water")?,
                lava: state("minecraft:lava")?,
            },
            surface,
            veins,
            vein_random: engine
                .positional()
                .from_hash_of("minecraft:ore")
                .fork_positional(),
            carvers: carvers.unwrap_or_default(),
            carver_context: CarverContext {
                min_y: router.min_y,
                gen_depth: router.height,
                sea_level: router.sea_level,
            },
            uncarvable: blocks.tag("minecraft:uncarvable"),
            world_seed,
            stone,
            cave_air: state("minecraft:cave_air")?,
            climates: ShardedBoundedCache::new(SHARED_CHUNKS),
            walks: ShardedBoundedCache::new(SHARED_CHUNKS),
            biomes,
            blocks,
        })
    }
}

fn collect_veins(
    rule: &Rule,
    compiler: &mut Compiler,
    blocks: &BlockTable,
    veins: &mut Vec<Vein>,
) -> Result<(), String> {
    match rule {
        Rule::Sequence(rules) => {
            for rule in rules {
                collect_veins(rule, compiler, blocks, veins)?;
            }
        }
        Rule::Condition { then_run, .. } => {
            let before = veins.len();
            collect_veins(then_run, compiler, blocks, veins)?;
            if veins.len() != before {
                return Err("an ore vein under a surface condition".to_owned());
            }
        }
        Rule::OreVein {
            ore_block,
            raw_ore_block,
            filler_block,
            raw_ore_chance,
            density,
            richness,
            filler_gap,
        } => {
            let state = |name: &String| {
                blocks
                    .default_state(name)
                    .ok_or_else(|| format!("unknown block {name}"))
            };
            veins.push(Vein {
                density: compiler.add(density)?,
                richness: compiler.add(richness)?,
                gap: compiler.add(filler_gap)?,
                ore: state(ore_block)?,
                raw: state(raw_ore_block)?,
                filler: state(filler_block)?,
                raw_chance: *raw_ore_chance,
            });
        }
        Rule::Block(_) | Rule::Bandlands => {}
    }
    Ok(())
}

/// Corner values of one interpolated formula over a chunk.
struct Lattice {
    values: [[f32; CORNER_ROWS]; CORNERS_WIDE * CORNERS_WIDE],
    /// First row whose value only carries the right sign, per corner column.
    signs_from: [usize; CORNERS_WIDE * CORNERS_WIDE],
    ready: u32,
}

/// Evaluates block values of formulas inside one chunk.
struct Cells<'a> {
    program: &'a Program,
    column: Column<'a>,
    lattices: Vec<Lattice>,
    /// Corner rows from here up belong to open air only.
    sky_row: usize,
}

/// Cell position: x, y and z in cells.
type Cell = (usize, usize, usize);
type Block128 = [f32; CELL_BLOCKS];

/// The climates of the chunk and its eastern, southern and diagonal
/// neighbours, indexed `dz * 2 + dx`.
type Quad<'c> = [&'c Climate; 4];

impl<'a> Cells<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            column: Column::new(program),
            lattices: program
                .interpolated
                .iter()
                .map(|_| Lattice {
                    values: [[0.0; CORNER_ROWS]; CORNERS_WIDE * CORNERS_WIDE],
                    signs_from: [usize::MAX; CORNERS_WIDE * CORNERS_WIDE],
                    ready: 0,
                })
                .collect(),
            sky_row: CORNER_ROWS,
        }
    }

    fn enter(&mut self, sky_row: usize) {
        self.sky_row = sky_row;
        for lattice in &mut self.lattices {
            lattice.ready = 0;
        }
    }

    fn fill_corner(&mut self, quad: &Quad<'_>, slot: usize, at: usize, sky: usize) {
        let (x, z) = (at % CORNERS_WIDE, at / CORNERS_WIDE);
        let climate = quad[z / CELLS_WIDE * 2 + x / CELLS_WIDE];
        let (gx, gz) = (x % CELLS_WIDE, z % CELLS_WIDE);
        let shared = climate.border(slot, gx, gz);
        let lattice = &mut self.lattices[slot];
        if let Some(known) = shared.and_then(OnceLock::get)
            && known.signs_from >= sky
        {
            lattice.values[at] = known.values;
            lattice.signs_from[at] = known.signs_from;
            lattice.ready |= 1 << at;
            return;
        }
        let rows = Rows {
            start: f64::from(MIN_Y),
            step: f64::from(CELL_HEIGHT),
        };
        climate.enter(self.program, &mut self.column, gx, gz, rows);
        self.column.sky = sky;
        let values = self
            .column
            .rows(self.program.interpolated[slot], 0..CORNER_ROWS);
        lattice.values[at].copy_from_slice(&values[..CORNER_ROWS]);
        lattice.signs_from[at] = self.column.signs_from;
        if let Some(shared) = shared {
            shared.get_or_init(|| {
                Box::new(CornerColumn {
                    values: lattice.values[at],
                    signs_from: lattice.signs_from[at],
                })
            });
        }
        self.lattices[slot].ready |= 1 << at;
    }

    /// The eight corners of a cell: for z, for x, for y.
    fn corners(&mut self, quad: &Quad<'_>, slot: usize, (x, y, z): Cell) -> [f32; 8] {
        let first = z * CORNERS_WIDE + x;
        let columns = [
            first,
            first + 1,
            first + CORNERS_WIDE,
            first + CORNERS_WIDE + 1,
        ];
        for at in columns {
            if self.lattices[slot].ready >> at & 1 == 0 {
                self.fill_corner(quad, slot, at, self.sky_row);
            }
        }
        let read = |lattice: &Lattice| {
            let mut out = [0.0; 8];
            for (i, at) in columns.into_iter().enumerate() {
                out[i * 2] = lattice.values[at][y];
                out[i * 2 + 1] = lattice.values[at][y + 1];
            }
            out
        };
        let corners = read(&self.lattices[slot]);
        let shortened = columns
            .into_iter()
            .any(|at| self.lattices[slot].signs_from[at] <= y + 1);
        if !shortened || corners.iter().all(|v| *v <= 0.0) {
            return corners;
        }
        // Solid ground reaches into rows worked out only by sign.
        for at in columns {
            if self.lattices[slot].signs_from[at] <= y + 1 {
                self.fill_corner(quad, slot, at, usize::MAX);
            }
        }
        read(&self.lattices[slot])
    }

    /// Bounds of a formula over a cell. When the upper bound is not positive
    /// the lower one may be missing.
    fn bounds(&mut self, quad: &Quad<'_>, id: Id, at: Cell) -> (f32, f32) {
        const ANY: (f32, f32) = (f32::NEG_INFINITY, f32::INFINITY);
        let program = self.program;
        let order = |values: &[f32]| {
            values
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
                    (lo.min(*v), hi.max(*v))
                })
        };
        match &program.ops[usize::from(id)] {
            Op::Constant(value) => (*value, *value),
            Op::Interpolated { slot, .. } => order(&self.corners(quad, usize::from(*slot), at)),
            Op::Ramp {
                from,
                to,
                start,
                slope,
            } => {
                let bottom = MIN_Y + at.1 as i32 * CELL_HEIGHT;
                let value = |y: i32| start + (y.clamp(*from, *to) - from) as f32 * slope;
                order(&[value(bottom), value(bottom + CELL_HEIGHT - 1)])
            }
            Op::Unary(kind, input) => {
                let (lo, hi) = self.bounds(quad, *input, at);
                match kind {
                    UnaryKind::Abs => {
                        let top = lo.abs().max(hi.abs());
                        (
                            if lo <= 0.0 && hi >= 0.0 {
                                0.0
                            } else {
                                lo.abs().min(hi.abs())
                            },
                            top,
                        )
                    }
                    UnaryKind::Negate => (-hi, -lo),
                    UnaryKind::Squeeze
                    | UnaryKind::Cube
                    | UnaryKind::HalfNegative
                    | UnaryKind::QuarterNegative => (kind.apply(lo), kind.apply(hi)),
                    _ => ANY,
                }
            }
            Op::Binary(kind, left, right) => {
                let (a, b) = self.bounds(quad, *left, at);
                if *kind == BinaryKind::Min && b <= 0.0 {
                    return (f32::NEG_INFINITY, b);
                }
                let (c, d) = self.bounds(quad, *right, at);
                match kind {
                    BinaryKind::Add => (a + c, b + d),
                    BinaryKind::Sub => (a - d, b - c),
                    BinaryKind::Min => (a.min(c), b.min(d)),
                    BinaryKind::Max => (a.max(c), b.max(d)),
                    BinaryKind::Mul if [a, b, c, d].iter().all(|v| v.is_finite()) => {
                        order(&[a * c, a * d, b * c, b * d])
                    }
                    _ => ANY,
                }
            }
            Op::Clamp { input, min, max } => {
                let (lo, hi) = self.bounds(quad, *input, at);
                (lo.clamp(*min, *max), hi.clamp(*min, *max))
            }
            Op::Choose {
                input,
                min,
                max,
                inside,
                outside,
            } => {
                let (lo, hi) = self.bounds(quad, *input, at);
                if lo >= *min && hi < *max {
                    self.bounds(quad, *inside, at)
                } else if hi < *min || lo >= *max {
                    self.bounds(quad, *outside, at)
                } else {
                    let (a, b) = self.bounds(quad, *inside, at);
                    let (c, d) = self.bounds(quad, *outside, at);
                    (a.min(c), b.max(d))
                }
            }
            _ => ANY,
        }
    }

    /// Block values of a formula inside a cell, ordered y, z, x.
    fn values(&mut self, quad: &Quad<'_>, id: Id, at: Cell, out: &mut Block128) {
        let program = self.program;
        match &program.ops[usize::from(id)] {
            Op::Constant(value) => out.fill(*value),
            Op::Interpolated { slot, .. } => {
                interpolate(&self.corners(quad, usize::from(*slot), at), out)
            }
            Op::Ramp {
                from,
                to,
                start,
                slope,
            } => {
                let bottom = MIN_Y + at.1 as i32 * CELL_HEIGHT;
                for (dy, layer) in out
                    .chunks_exact_mut(CELL_BLOCKS / CELL_HEIGHT as usize)
                    .enumerate()
                {
                    let y = bottom + dy as i32;
                    layer.fill(start + (y.clamp(*from, *to) - from) as f32 * slope);
                }
            }
            Op::Unary(kind, input) => {
                self.values(quad, *input, at, out);
                for value in out.iter_mut() {
                    *value = kind.apply(*value);
                }
            }
            Op::Binary(kind, left, right) => {
                let mut other = [0.0; CELL_BLOCKS];
                self.values(quad, *left, at, out);
                self.values(quad, *right, at, &mut other);
                let pairs = out.iter_mut().zip(&other);
                match kind {
                    BinaryKind::Add => pairs.for_each(|(a, b)| *a += b),
                    BinaryKind::Sub => pairs.for_each(|(a, b)| *a -= b),
                    BinaryKind::Mul => pairs.for_each(|(a, b)| *a *= b),
                    BinaryKind::Min => pairs.for_each(|(a, b)| *a = if *a < *b { *a } else { *b }),
                    BinaryKind::Max => pairs.for_each(|(a, b)| *a = if *a > *b { *a } else { *b }),
                    BinaryKind::Div => {
                        pairs.for_each(|(a, b)| *a = if *a == 0.0 { 0.0 } else { *a / b })
                    }
                }
            }
            Op::Clamp { input, min, max } => {
                self.values(quad, *input, at, out);
                for value in out.iter_mut() {
                    *value = value.clamp(*min, *max);
                }
            }
            Op::Choose {
                input,
                min,
                max,
                inside,
                outside,
            } => {
                let mut chooser = [0.0; CELL_BLOCKS];
                self.values(quad, *input, at, &mut chooser);
                let count = chooser.iter().filter(|v| **v >= *min && **v < *max).count();
                if count == CELL_BLOCKS {
                    return self.values(quad, *inside, at, out);
                }
                self.values(quad, *outside, at, out);
                if count > 0 {
                    let mut chosen = [0.0; CELL_BLOCKS];
                    self.values(quad, *inside, at, &mut chosen);
                    for i in 0..CELL_BLOCKS {
                        if chooser[i] >= *min && chooser[i] < *max {
                            out[i] = chosen[i];
                        }
                    }
                }
            }
            // Formulas that are not built from interpolated parts.
            _ => {
                let climate = quad[0];
                let (x, z) = (
                    climate.x * 16 + at.0 as i32 * CELL_WIDTH,
                    climate.z * 16 + at.2 as i32 * CELL_WIDTH,
                );
                let bottom = MIN_Y + at.1 as i32 * CELL_HEIGHT;
                for (i, value) in out.iter_mut().enumerate() {
                    let (dx, dz, dy) = (i as i32 & 3, i as i32 >> 2 & 3, i as i32 >> 4);
                    self.column.move_to(
                        x + dx,
                        z + dz,
                        Rows {
                            start: 0.0,
                            step: 1.0,
                        },
                    );
                    *value = self.column.at(id, bottom + dy);
                }
            }
        }
    }
}

/// Trilinear interpolation of cell corners (for z, for x, for y).
fn interpolate(corners: &[f32; 8], out: &mut Block128) {
    let mix = |a: f32, b: f32, t: f32| a + t * (b - a);
    for (dy, layer) in out.chunks_exact_mut(16).enumerate() {
        let t = dy as f32 / CELL_HEIGHT as f32;
        let edges: [f32; 4] = std::array::from_fn(|i| mix(corners[i * 2], corners[i * 2 + 1], t));
        for (dz, row) in layer.chunks_exact_mut(4).enumerate() {
            let t = dz as f32 / CELL_WIDTH as f32;
            let (west, east) = (mix(edges[0], edges[2], t), mix(edges[1], edges[3], t));
            for (dx, value) in row.iter_mut().enumerate() {
                *value = west + dx as f32 / CELL_WIDTH as f32 * (east - west);
            }
        }
    }
}

/// Per-thread slots for recently used shared values, by chunk position.
struct Recent<T> {
    slots: Vec<Option<((i32, i32), Arc<T>)>>,
}

/// Slots along each axis of [`Recent`].
const RECENT_WIDTH: i32 = 32;

impl<T> Recent<T> {
    fn new() -> Self {
        Self {
            slots: (0..RECENT_WIDTH * RECENT_WIDTH).map(|_| None).collect(),
        }
    }

    fn get(
        &mut self,
        shared: &ShardedBoundedCache<(i32, i32), Arc<T>>,
        x: i32,
        z: i32,
        make: impl FnOnce() -> T,
    ) -> &Arc<T> {
        let mask = RECENT_WIDTH - 1;
        let slot = &mut self.slots[((z & mask) * RECENT_WIDTH + (x & mask)) as usize];
        if slot.as_ref().is_none_or(|(at, _)| *at != (x, z)) {
            *slot = None;
        }
        let (_, value) = slot.get_or_insert_with(|| {
            let value = shared.get(&(x, z)).unwrap_or_else(|| {
                let made = Arc::new(make());
                shared.insert((x, z), Arc::clone(&made));
                made
            });
            ((x, z), value)
        });
        value
    }
}

/// Generates terrain on one thread.
pub struct TerrainWorker<'a> {
    terrain: &'a Terrain,
    cells: Cells<'a>,
    point: Column<'a>,
    aquifer: Box<Aquifer>,
    carved: Box<Carved>,
    hints: Hints,
    climates: Recent<Climate>,
    walks: Recent<Walks>,
}

impl<'a> TerrainWorker<'a> {
    pub fn new(terrain: &'a Terrain) -> Self {
        Self {
            terrain,
            cells: Cells::new(&terrain.program),
            point: Column::new(&terrain.program),
            aquifer: Box::default(),
            carved: Box::default(),
            hints: Hints::default(),
            climates: Recent::new(),
            walks: Recent::new(),
        }
    }

    fn climate(&mut self, x: i32, z: i32) -> Arc<Climate> {
        let (terrain, point) = (self.terrain, &mut self.point);
        Arc::clone(self.climates.get(&terrain.climates, x, z, || {
            Climate::new(&terrain.program, &terrain.climate, point, x, z)
        }))
    }

    /// The chunk's terrain before decoration.
    pub fn generate(&mut self, x: i32, z: i32) -> TerrainChunk {
        let terrain = self.terrain;
        // Pools look three chunks west, two east and two north and south of
        // points that may lie one chunk further out.
        let mut held: Vec<Arc<Climate>> = Vec::with_capacity(aquifer::WIDTH * aquifer::WIDTH);
        for dz in -aquifer::REACH..=aquifer::REACH {
            for dx in -aquifer::REACH..=aquifer::REACH {
                held.push(self.climate(x + dx, z + dz));
            }
        }
        let around = Neighbourhood {
            x,
            z,
            climates: std::array::from_fn(|i| held.get(i).map(Arc::as_ref)),
        };
        let near = |dx: i32, dz: i32| -> &Climate {
            &held
                [((dz + aquifer::REACH) as usize) * aquifer::WIDTH + (dx + aquifer::REACH) as usize]
        };
        let quad: Quad<'_> = [near(0, 0), near(1, 0), near(0, 1), near(1, 1)];
        self.aquifer.enter(&around);

        let mut chunk = TerrainChunk::filled(x, z, AIR);
        self.fill(&mut chunk, &around, &quad);
        self.lay_veins(&mut chunk, &quad);
        let mut near_biomes: BiomeSet = 0;
        for dz in -1..=1 {
            for dx in -1..=1 {
                let biomes = near(dx, dz).biomes(
                    &terrain.program,
                    &terrain.climate,
                    &terrain.biomes,
                    &mut self.point,
                    &mut self.hints,
                );
                near_biomes |= biomes.set;
                if (dx, dz) == (0, 0) {
                    chunk.biomes.copy_from_slice(&biomes.cells);
                }
            }
        }
        // The chunk's biome cells with one cell of margin on every side.
        let mut nearby = Nearby::new(x, z);
        for qz in -1..=CELLS_WIDE as i32 {
            for qx in -1..=CELLS_WIDE as i32 {
                if let Some(biomes) = near(qx >> 2, qz >> 2).known_biomes() {
                    nearby.copy_column(qx, qz, biomes);
                }
            }
        }
        let estimates =
            [near(0, 0), near(1, 0), near(0, 1), near(1, 1)].map(|climate| climate.surface[0]);
        self.surface(&mut chunk, estimates, near_biomes, &nearby);
        self.carve(&mut chunk, &around);
        measure(&terrain.blocks, &mut chunk);
        chunk
    }

    /// Stone, open air and fluids.
    fn fill(&mut self, chunk: &mut TerrainChunk, around: &Neighbourhood<'_>, quad: &Quad<'_>) {
        let terrain = self.terrain;
        let open_above = self.aquifer.open_above;
        // The lowest corner row whose cells, above and below it, are open.
        let sky_row = ((open_above - MIN_Y).div_euclid(CELL_HEIGHT) + 2)
            .clamp(0, CORNER_ROWS as i32) as usize;
        self.cells.enter(sky_row);
        let mut values = [0.0; CELL_BLOCKS];
        for cz in 0..CELLS_WIDE {
            for cx in 0..CELLS_WIDE {
                for cy in 0..CELLS_HIGH {
                    let at = (cx, cy, cz);
                    let bottom = MIN_Y + cy as i32 * CELL_HEIGHT;
                    let (low, high) = self.cells.bounds(quad, terrain.density, at);
                    if low > 0.0 {
                        fill_cell(chunk, at, |_| terrain.stone);
                        continue;
                    }
                    if high <= 0.0 && bottom > open_above {
                        if bottom < terrain.fluids.sea_level {
                            fill_cell(chunk, at, |dy| terrain.fluids.open(bottom + dy));
                        }
                        continue;
                    }
                    self.cells.values(quad, terrain.density, at, &mut values);
                    let (x, z) = (
                        chunk.x * 16 + cx as i32 * CELL_WIDTH,
                        chunk.z * 16 + cz as i32 * CELL_WIDTH,
                    );
                    for (i, density) in values.iter().enumerate() {
                        let (dx, dz, dy) = (i & 3, i >> 2 & 3, i >> 4);
                        let state = if *density > 0.0 {
                            terrain.stone
                        } else {
                            self.aquifer.fill(
                                &terrain.fluids,
                                around,
                                &mut self.point,
                                (x + dx as i32, bottom + dy as i32, z + dz as i32),
                                *density,
                                terrain.stone,
                            )
                        };
                        if state != AIR {
                            let row = cy * CELL_HEIGHT as usize + dy;
                            chunk.blocks[cell(cx * 4 + dx, row, cz * 4 + dz)] = state;
                        }
                    }
                }
            }
        }
    }

    fn lay_veins(&mut self, chunk: &mut TerrainChunk, quad: &Quad<'_>) {
        let terrain = self.terrain;
        let mut density = [0.0; CELL_BLOCKS];
        let mut richness = [0.0; CELL_BLOCKS];
        for vein in &terrain.veins {
            for cy in 0..CELLS_HIGH {
                for cz in 0..CELLS_WIDE {
                    for cx in 0..CELLS_WIDE {
                        let at = (cx, cy, cz);
                        if self.cells.bounds(quad, vein.density, at).1 <= 0.0 {
                            continue;
                        }
                        self.cells.values(quad, vein.density, at, &mut density);
                        if density.iter().all(|v| *v <= 0.0) {
                            continue;
                        }
                        self.cells.values(quad, vein.richness, at, &mut richness);
                        for i in 0..CELL_BLOCKS {
                            if density[i] <= 0.0 {
                                continue;
                            }
                            let (lx, lz) = (cx * 4 + (i & 3), cz * 4 + (i >> 2 & 3));
                            let row = cy * CELL_HEIGHT as usize + (i >> 4);
                            let block = &mut chunk.blocks[cell(lx, row, lz)];
                            if *block != terrain.stone {
                                continue;
                            }
                            let position = (
                                chunk.x * 16 + lx as i32,
                                MIN_Y + row as i32,
                                chunk.z * 16 + lz as i32,
                            );
                            let mut random =
                                terrain.vein_random.at(position.0, position.1, position.2);
                            if random.next_float() > density[i] {
                                continue;
                            }
                            let rich = random.next_float() < richness[i] && {
                                self.point.move_to(
                                    position.0,
                                    position.2,
                                    Rows {
                                        start: 0.0,
                                        step: 1.0,
                                    },
                                );
                                self.point.at(vein.gap, position.1) < 0.0
                            };
                            *block = if !rich {
                                vein.filler
                            } else if random.next_float() < vein.raw_chance {
                                vein.raw
                            } else {
                                vein.ore
                            };
                        }
                    }
                }
            }
        }
    }

    /// Replaces bare stone by the surface rules, column by column.
    fn surface(
        &self,
        chunk: &mut TerrainChunk,
        estimates: [i32; 4],
        near_biomes: BiomeSet,
        nearby: &Nearby,
    ) {
        let (terrain, rules) = (self.terrain, &self.terrain.surface);
        let blocks = &terrain.blocks;
        let ask_deep = near_biomes & rules.deep_biomes != 0;
        let mut tops = [0i32; COLUMNS];
        for (at, top) in tops.iter_mut().enumerate() {
            let mut row = HEIGHT;
            while row > 0 && chunk.blocks[(row - 1) * COLUMNS + at] == AIR {
                row -= 1;
            }
            *top = row as i32;
        }
        let estimate_at = |lx: usize, lz: usize| {
            let mix = |a: f32, b: f32, t: usize| a + t as f32 / 16.0 * (b - a);
            let [nw, ne, sw, se] = estimates.map(|v| v as f32);
            mix(mix(nw, ne, lx), mix(sw, se, lx), lz).floor() as i32
        };
        // Below this row every column is beneath its surface rows.
        let lowest = estimates.into_iter().min().unwrap_or(MIN_Y) - LAYER_MARGIN;
        let layered = if ask_deep {
            0
        } else {
            (lowest - MIN_Y).clamp(0, HEIGHT as i32) as usize
        };
        // Rows in the layered part that still differ from block to block.
        let mut unsettled = Vec::new();
        for row in (0..layered).rev() {
            match rules.deep[row] {
                Deep::State(new) if row >= BEDROCK_ROWS => {
                    if new != terrain.stone {
                        for state in &mut chunk.blocks[row * COLUMNS..(row + 1) * COLUMNS] {
                            *state = if *state == terrain.stone { new } else { *state };
                        }
                    }
                }
                _ => unsettled.push(row),
            }
        }
        for lz in 0..16usize {
            for lx in 0..16usize {
                let at = column(lx, lz);
                let (x, z) = (chunk.x * 16 + lx as i32, chunk.z * 16 + lz as i32);
                let estimate = estimate_at(lx, lz);
                let slope = (
                    tops[column((lx + 1).min(15), lz)] - tops[column(lx.saturating_sub(1), lz)],
                    tops[column(lx, (lz + 1).min(15))] - tops[column(lx, lz.saturating_sub(1))],
                );
                let mut last = Between::default();
                let mut biome = |y: i32| nearby.biome(&terrain.blur, (x, y, z), &mut last);
                let mut spot = rules.spot(x, z, estimate, slope, &mut biome);
                let floor_row = (spot.floor() - MIN_Y).clamp(0, HEIGHT as i32) as usize;
                let full_to = if ask_deep { 0 } else { floor_row };
                let mut run_bottom = usize::MAX;
                for row in (full_to..tops[at] as usize).rev() {
                    let index = row * COLUMNS + at;
                    let state = chunk.blocks[index];
                    if state == AIR {
                        spot.stone_above = 0;
                        spot.water = None;
                        run_bottom = usize::MAX;
                        continue;
                    }
                    if blocks.is_liquid(state) {
                        spot.water.get_or_insert(MIN_Y + row as i32 + 1);
                        run_bottom = usize::MAX;
                        continue;
                    }
                    if run_bottom == usize::MAX {
                        run_bottom = row;
                        while run_bottom > 0 {
                            let below = chunk.blocks[(run_bottom - 1) * COLUMNS + at];
                            if below == AIR || blocks.is_liquid(below) {
                                break;
                            }
                            run_bottom -= 1;
                        }
                    }
                    spot.stone_above += 1;
                    if state != terrain.stone && row >= BEDROCK_ROWS {
                        continue;
                    }
                    spot.y = MIN_Y + row as i32;
                    // A run reaching the world's floor has no ceiling.
                    spot.stone_below = if run_bottom == 0 {
                        i32::MAX / 2
                    } else {
                        (row - run_bottom) as i32 + 1
                    };
                    let new = match rules.settled(&mut spot) {
                        // Veins keep their blocks unless bedrock claims them.
                        Some(new) if state != terrain.stone => {
                            if blocks.name(new) == "minecraft:bedrock" {
                                new
                            } else {
                                state
                            }
                        }
                        Some(new) => new,
                        None => rules.block(&mut spot),
                    };
                    if new != terrain.stone {
                        chunk.blocks[index] = new;
                    }
                }
                let single = (layered..full_to.min(tops[at] as usize))
                    .rev()
                    .chain(unsettled.iter().copied());
                for row in single {
                    let index = row * COLUMNS + at;
                    let state = chunk.blocks[index];
                    let bare = state == terrain.stone
                        || row < BEDROCK_ROWS && state != AIR && !blocks.is_liquid(state);
                    if !bare {
                        continue;
                    }
                    let new = match rules.deep[row] {
                        Deep::State(new) => new,
                        Deep::Ask => {
                            spot.y = MIN_Y + row as i32;
                            rules.block(&mut spot)
                        }
                    };
                    // Veins keep their blocks unless bedrock claims them.
                    if state == terrain.stone
                        || row < BEDROCK_ROWS && blocks.name(new) == "minecraft:bedrock"
                    {
                        chunk.blocks[index] = new;
                    }
                }
            }
        }
    }

    /// Cuts the carver walks out of the surfaced chunk.
    fn carve(&mut self, chunk: &mut TerrainChunk, around: &Neighbourhood<'_>) {
        let terrain = self.terrain;
        self.carved.clear();
        for dz in -carve::REACH..=carve::REACH {
            for dx in -carve::REACH..=carve::REACH {
                let (sx, sz) = (chunk.x + dx, chunk.z + dz);
                self.walks
                    .get(&terrain.walks, sx, sz, || {
                        Walks::record(
                            &terrain.carvers,
                            &terrain.carver_context,
                            terrain.world_seed,
                            sx,
                            sz,
                        )
                    })
                    .stamp_into(&mut self.carved, chunk.x, chunk.z);
            }
        }
        if !self.carved.any {
            return;
        }
        let blocks = &terrain.blocks;
        let (grass, mycelium, dirt) = (
            blocks.default_state("minecraft:grass_block").unwrap_or(AIR),
            blocks.default_state("minecraft:mycelium").unwrap_or(AIR),
            blocks.default_state("minecraft:dirt").unwrap_or(AIR),
        );
        for at in 0..COLUMNS {
            let words = self.carved.columns[at];
            let (x, z) = (
                chunk.x * 16 + (at & 15) as i32,
                chunk.z * 16 + (at >> 4) as i32,
            );
            let mut turf = None;
            for (word, bits) in words.into_iter().enumerate().rev() {
                let mut bits = bits;
                while bits != 0 {
                    let bit = 63 - bits.leading_zeros() as usize;
                    bits &= !(1 << bit);
                    let row = word * 64 + bit;
                    let index = row * COLUMNS + at;
                    let state = chunk.blocks[index];
                    if state == grass || state == mycelium {
                        turf = Some(state);
                    }
                    if state == AIR || terrain.uncarvable.contains(state) {
                        continue;
                    }
                    let y = MIN_Y + row as i32;
                    let new = self.aquifer.fill(
                        &terrain.fluids,
                        around,
                        &mut self.point,
                        (x, y, z),
                        0.0,
                        terrain.stone,
                    );
                    if new == terrain.stone {
                        continue;
                    }
                    chunk.blocks[index] = if new == AIR { terrain.cave_air } else { new };
                    // Dirt laid bare under carved turf grows over again.
                    if let (Some(turf), true) = (turf, row > 0)
                        && chunk.blocks[index - COLUMNS] == dirt
                    {
                        chunk.blocks[index - COLUMNS] = turf;
                    }
                }
            }
        }
    }
}

/// Biome cells of one chunk and one cell around it.
struct Nearby {
    west: i32,
    north: i32,
    cells: Vec<u16>,
}

/// Cells along one side of [`Nearby`] and its layers.
const NEARBY_SIDE: usize = CELLS_WIDE + 2;
const NEARBY_LAYERS: usize = HEIGHT / 4;

impl Nearby {
    fn new(x: i32, z: i32) -> Self {
        Self {
            west: x * CELLS_WIDE as i32 - 1,
            north: z * CELLS_WIDE as i32 - 1,
            cells: vec![0; NEARBY_SIDE * NEARBY_SIDE * NEARBY_LAYERS],
        }
    }

    fn copy_column(&mut self, qx: i32, qz: i32, biomes: &super::climate::ChunkBiomes) {
        let column = (qz + 1) as usize * NEARBY_SIDE + (qx + 1) as usize;
        let (lx, lz) = ((qx & 3) as usize, (qz & 3) as usize);
        for layer in 0..NEARBY_LAYERS {
            self.cells[column * NEARBY_LAYERS + layer] = biomes.cells[biome_cell(lx, layer, lz)];
        }
    }

    #[inline]
    fn get(&self, (qx, qy, qz): (i32, i32, i32)) -> u16 {
        let layer = (qy - (MIN_Y >> 2)).clamp(0, NEARBY_LAYERS as i32 - 1) as usize;
        let column = (qz - self.north) as usize * NEARBY_SIDE + (qx - self.west) as usize;
        self.cells
            .get(column * NEARBY_LAYERS + layer)
            .copied()
            .unwrap_or(0)
    }

    /// The biome of a block. `last` keeps what the blocks of one column
    /// between the same cell centres have in common.
    #[inline]
    fn biome(&self, blur: &Blur, (x, y, z): (i32, i32, i32), last: &mut Between) -> u16 {
        let layer = (y - 2) >> 2;
        if last.layer != layer {
            let (qx, qz) = ((x - 2) >> 2, (z - 2) >> 2);
            last.layer = layer;
            last.biomes = std::array::from_fn(|corner| {
                let (dx, dy, dz) = offsets(corner);
                self.get((qx + dx, layer + dy, qz + dz))
            });
            last.mixed = last.biomes.iter().any(|biome| *biome != last.biomes[0]);
            if last.mixed {
                last.corners = blur.corners(qx, layer, qz);
            }
        }
        if last.mixed {
            last.biomes[nearest(&last.corners, x, y, z)]
        } else {
            last.biomes[0]
        }
    }
}

/// The eight biome cells around the blocks looked at last.
struct Between {
    layer: i32,
    mixed: bool,
    biomes: [u16; 8],
    corners: Corners,
}

impl Default for Between {
    fn default() -> Self {
        Self {
            layer: i32::MIN,
            mixed: false,
            biomes: [0; 8],
            corners: [[0.0; 3]; 8],
        }
    }
}

fn fill_cell(chunk: &mut TerrainChunk, (cx, cy, cz): Cell, state_at: impl Fn(i32) -> State) {
    for dy in 0..CELL_HEIGHT as usize {
        let state = state_at(dy as i32);
        for dz in 0..CELL_WIDTH as usize {
            let start = cell(cx * 4, cy * CELL_HEIGHT as usize + dy, cz * 4 + dz);
            chunk.blocks[start..start + 4].fill(state);
        }
    }
}

/// Fills in the two heightmaps decoration starts from.
fn measure(blocks: &BlockTable, chunk: &mut TerrainChunk) {
    for at in 0..COLUMNS {
        let mut row = HEIGHT;
        while row > 0 && blocks.is_air(chunk.blocks[(row - 1) * COLUMNS + at]) {
            row -= 1;
        }
        chunk.surface[at] = (MIN_Y + row as i32) as i16;
        while row > 0
            && !blocks.in_heightmap(
                chunk.blocks[(row - 1) * COLUMNS + at],
                HeightmapKind::OceanFloorWg,
            )
        {
            row -= 1;
        }
        chunk.ocean_floor[at] = (MIN_Y + row as i32) as i16;
    }
    debug_assert!(chunk.surface.iter().all(|y| i32::from(*y) <= MAX_Y));
}

#[cfg(test)]
mod tests;
