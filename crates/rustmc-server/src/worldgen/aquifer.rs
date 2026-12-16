//! Underground water and lava: which empty blocks hold fluid, and the stone
//! walls between neighbouring water levels.
//!
//! Why: caves are not all dry. The game scatters one point per 16x12x16 cell,
//! gives each a fluid level from noise, and lets every empty block follow
//! its nearest points.
//! Done: the full lookup for one chunk with every cell's point and level
//! worked out at most once, and a direct answer for open air.
//! Not done: marking fluids that should start to flow.
//!
//! Sources: minecraft.wiki `Aquifer`; behaviour checked against
//! `crate::vanilla::aquifer`.

use super::blocks::{AIR, State};
use super::chunk::{HEIGHT, MIN_Y};
use super::climate::{Climate, GRID};
use super::noise::Rows;
use super::program::{Column, Id};
use crate::vanilla::random::PositionalRandomFactory;

/// Cell size of the scattered points.
const CELL_XZ: i32 = 16;
const CELL_Y: i32 = 12;
/// How far into its cell a point may lie.
const SPREAD_XZ: u32 = 10;
const SPREAD_Y: u32 = 9;
/// Cells along x and z that can affect one chunk.
const SIDE: usize = 3;
const LOWEST: i32 = (MIN_Y + 1).div_euclid(CELL_Y) - 1;
const LEVELS: usize = HEIGHT / CELL_Y as usize + 4;
const CELLS: usize = SIDE * SIDE * LEVELS;
/// Blocks above the estimated surface that still count as ground.
const SURFACE_MARGIN: i32 = 8;
/// Below this height everything empty is lava.
pub const LAVA_LEVEL: i32 = -54;
/// Fluid level of a dry cell.
const DRY: i32 = -32_512;
/// Chunks around the centre whose surface estimate can matter.
pub const REACH: i32 = 4;
/// Chunks along one side of [`Neighbourhood`].
pub const WIDTH: usize = 2 * REACH as usize + 1;

/// Surface estimates of the chunks around the one being generated.
pub struct Neighbourhood<'a> {
    pub x: i32,
    pub z: i32,
    pub climates: [Option<&'a Climate>; WIDTH * WIDTH],
}

impl Neighbourhood<'_> {
    /// The estimated surface height of the 4x4 column holding a block.
    #[inline]
    fn surface(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x + REACH;
        let dz = (z >> 4) - self.z + REACH;
        let at = dz as usize * WIDTH + dx as usize;
        let (gx, gz) = ((x >> 2 & 3) as usize, (z >> 2 & 3) as usize);
        self.climates
            .get(at)
            .copied()
            .flatten()
            .map_or(MIN_Y, |climate| climate.surface[gz * GRID + gx])
    }
}

/// The formulas of the fluid system.
#[derive(Debug, Clone, Copy)]
pub struct FluidIds {
    pub barrier: Id,
    pub floodedness: Id,
    pub spread: Id,
    pub lava: Id,
    /// `erosion` and `depth` parts of the region without aquifers.
    pub exclusion: Id,
}

/// Fixed facts of the dimension.
#[derive(Debug, Clone, Copy)]
pub struct Fluids {
    pub ids: FluidIds,
    pub points: PositionalRandomFactory,
    pub sea_level: i32,
    pub water: State,
    pub lava: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pool {
    level: i32,
    fluid: State,
}

impl Pool {
    #[inline]
    fn at(self, y: i32) -> State {
        if y < self.level { self.fluid } else { AIR }
    }
}

/// The fluid lookup of one chunk.
pub struct Aquifer {
    origin_x: i32,
    origin_z: i32,
    /// Empty blocks above this height simply follow the sea level.
    pub open_above: i32,
    points: [[i32; 3]; CELLS],
    known: [bool; CELLS],
    pools: [Option<Pool>; CELLS],
    /// The twelve points around the cell corner last asked for.
    corner: Option<[i32; 3]>,
    near: Near,
    /// The pool all twelve points share, if they do.
    shared: Option<Pool>,
}

/// Points that can be nearest to a block, in the order they are compared.
#[derive(Debug, Clone, Copy, Default)]
struct Near {
    x: [i32; NEAR],
    y: [i32; NEAR],
    z: [i32; NEAR],
    slot: [usize; NEAR],
}

const NEAR: usize = 12;

impl Fluids {
    #[inline]
    fn sea(&self, y: i32) -> Pool {
        if y < LAVA_LEVEL.min(self.sea_level) {
            Pool {
                level: LAVA_LEVEL,
                fluid: self.lava,
            }
        } else {
            Pool {
                level: self.sea_level,
                fluid: self.water,
            }
        }
    }

    /// What an empty block in the open holds.
    #[inline]
    pub fn open(&self, y: i32) -> State {
        self.sea(y).at(y)
    }
}

impl Default for Aquifer {
    fn default() -> Self {
        Self {
            origin_x: 0,
            origin_z: 0,
            open_above: 0,
            points: [[0; 3]; CELLS],
            known: [false; CELLS],
            pools: [None; CELLS],
            corner: None,
            near: Near::default(),
            shared: None,
        }
    }
}

impl Aquifer {
    /// Prepares the lookup for another chunk.
    pub fn enter(&mut self, around: &Neighbourhood<'_>) {
        let cell = |block: i32| (block - 5) >> 4;
        self.origin_x = cell(around.x * 16);
        self.origin_z = cell(around.z * 16);
        self.known.fill(false);
        self.pools.fill(None);
        self.corner = None;
        // The highest estimate anywhere a point of this chunk can lie.
        let span = |origin: i32| {
            let first = origin * CELL_XZ;
            let last = (origin + SIDE as i32 - 1) * CELL_XZ + SPREAD_XZ as i32 - 1;
            (first >> 2)..=(last >> 2)
        };
        let mut highest = i32::MIN;
        for z in span(self.origin_z) {
            for x in span(self.origin_x) {
                highest = highest.max(around.surface(x << 2, z << 2));
            }
        }
        let top_cell = (highest + SURFACE_MARGIN + CELL_Y).div_euclid(CELL_Y) + 1;
        self.open_above = top_cell * CELL_Y + CELL_Y - 2;
    }

    /// What an empty block holds: air, a fluid, or `stone` where a wall
    /// separates two pools. `density` is the block's terrain value, not
    /// positive.
    pub fn fill(
        &mut self,
        fluids: &Fluids,
        around: &Neighbourhood<'_>,
        formulas: &mut Column<'_>,
        (x, y, z): (i32, i32, i32),
        density: f32,
        stone: State,
    ) -> State {
        let sea = fluids.sea(y);
        if y > self.open_above {
            return sea.at(y);
        }
        if sea.at(y) == fluids.lava {
            return fluids.lava;
        }
        let first = [
            ((x - 5) >> 4) - self.origin_x,
            (y + 1).div_euclid(CELL_Y) - 1 - LOWEST,
            ((z - 5) >> 4) - self.origin_z,
        ];
        if self.corner != Some(first) {
            self.gather(fluids, first);
            let slots = self.near.slot;
            let pool = self.pool(fluids, around, formulas, slots[0]);
            let same = slots[1..]
                .iter()
                .all(|at| self.pool(fluids, around, formulas, *at) == pool);
            self.shared = same.then_some(pool);
        }
        // Between equal pools there is never a wall.
        if let Some(pool) = self.shared {
            return pool.at(y);
        }
        let points = &self.near;
        let mut distances = [0i32; NEAR];
        for (i, distance) in distances.iter_mut().enumerate() {
            let (ox, oy, oz) = (points.x[i] - x, points.y[i] - y, points.z[i] - z);
            *distance = ox * ox + oy * oy + oz * oz;
        }
        // The three nearest points; a later point wins a tie.
        let mut near = [(i32::MAX, 0usize); 3];
        for (distance, at) in distances.into_iter().zip(points.slot) {
            if distance > near[2].0 {
                continue;
            }
            if distance <= near[0].0 {
                near = [(distance, at), near[0], near[1]];
            } else if distance <= near[1].0 {
                near = [near[0], (distance, at), near[1]];
            } else {
                near[2] = (distance, at);
            }
        }
        let [(d1, p1), (d2, p2), (d3, p3)] = near;
        let pool1 = self.pool(fluids, around, formulas, p1);
        let held = pool1.at(y);
        let closeness = |near: i32, far: i32| 1.0 - f64::from(far - near) / 25.0;
        let c12 = closeness(d1, d2);
        if c12 <= 0.0 || held == fluids.water && fluids.open(y - 1) == fluids.lava {
            return held;
        }
        let density = f64::from(density);
        let mut barrier = None;
        let pool2 = self.pool(fluids, around, formulas, p2);
        let mut walls = |weight: f64, a: Pool, b: Pool| {
            density + weight * pressure(fluids, formulas, &mut barrier, (x, y, z), a, b) > 0.0
        };
        if walls(c12, pool1, pool2) {
            return stone;
        }
        let (c13, c23) = (closeness(d1, d3), closeness(d2, d3));
        if c13 > 0.0 || c23 > 0.0 {
            let pool3 = self.pool(fluids, around, formulas, p3);
            let mut walls = |weight: f64, a: Pool, b: Pool| {
                density + weight * pressure(fluids, formulas, &mut barrier, (x, y, z), a, b) > 0.0
            };
            if c13 > 0.0 && walls(c12 * c13, pool1, pool3)
                || c23 > 0.0 && walls(c12 * c23, pool2, pool3)
            {
                return stone;
            }
        }
        held
    }

    fn gather(&mut self, fluids: &Fluids, first: [i32; 3]) {
        let mut near = Near::default();
        for i in 0..NEAR {
            let (dx, dy, dz) = ((i / 6) as i32, (i / 2 % 3) as i32, (i % 2) as i32);
            let at = self.slot(first[0] + dx, first[1] + dy, first[2] + dz);
            [near.x[i], near.y[i], near.z[i]] = self.point(fluids, at);
            near.slot[i] = at;
        }
        self.near = near;
        self.corner = Some(first);
    }

    #[inline]
    fn slot(&self, x: i32, y: i32, z: i32) -> usize {
        (x as usize * SIDE + z as usize) * LEVELS + y as usize
    }

    #[inline]
    fn point(&mut self, fluids: &Fluids, at: usize) -> [i32; 3] {
        if !self.known[at] {
            let (column, level) = (at / LEVELS, (at % LEVELS) as i32);
            let cell = [
                self.origin_x + (column / SIDE) as i32,
                LOWEST + level,
                self.origin_z + (column % SIDE) as i32,
            ];
            let mut random = fluids.points.at(cell[0], cell[1], cell[2]);
            self.points[at] = [
                cell[0] * CELL_XZ + random.next_int_bounded(SPREAD_XZ) as i32,
                cell[1] * CELL_Y + random.next_int_bounded(SPREAD_Y) as i32,
                cell[2] * CELL_XZ + random.next_int_bounded(SPREAD_XZ) as i32,
            ];
            self.known[at] = true;
        }
        self.points[at]
    }

    fn pool(
        &mut self,
        fluids: &Fluids,
        around: &Neighbourhood<'_>,
        formulas: &mut Column<'_>,
        at: usize,
    ) -> Pool {
        if let Some(pool) = self.pools[at] {
            return pool;
        }
        let [x, y, z] = self.point(fluids, at);
        let pool = make_pool(fluids, around, formulas, x, y, z);
        self.pools[at] = Some(pool);
        pool
    }
}

/// Chunk offsets at which a pool looks for low ground, itself first.
const PROBES: [(i32, i32); 13] = [
    (0, 0),
    (-2, -1),
    (-1, -1),
    (0, -1),
    (1, -1),
    (-3, 0),
    (-2, 0),
    (-1, 0),
    (1, 0),
    (-2, 1),
    (-1, 1),
    (0, 1),
    (1, 1),
];

fn make_pool(
    fluids: &Fluids,
    around: &Neighbourhood<'_>,
    formulas: &mut Column<'_>,
    x: i32,
    y: i32,
    z: i32,
) -> Pool {
    let sea = fluids.sea(y);
    let mut lowest = i32::MAX;
    let mut under_water = false;
    for (i, (dx, dz)) in PROBES.into_iter().enumerate() {
        let estimate = around.surface(x + dx * CELL_XZ, z + dz * CELL_XZ);
        let ground = estimate + SURFACE_MARGIN;
        let here = i == 0;
        if here && y - CELL_Y > ground {
            return sea;
        }
        let reaches = y + CELL_Y > ground;
        if (reaches || here) && fluids.open(ground) != AIR {
            if reaches {
                return fluids.sea(ground);
            }
            under_water = true;
        }
        lowest = lowest.min(estimate);
    }
    formulas.move_to(
        x,
        z,
        Rows {
            start: 0.0,
            step: 1.0,
        },
    );
    let level = pool_level(fluids, formulas, (x, y, z), sea.level, lowest, under_water);
    let mut fluid = sea.fluid;
    if level <= -10 && level != DRY && fluid != fluids.lava {
        // One decision per 64x40x64 blocks.
        formulas.move_to(
            x.div_euclid(64),
            z.div_euclid(64),
            Rows {
                start: 0.0,
                step: 1.0,
            },
        );
        if formulas.at(fluids.ids.lava, y.div_euclid(40)).abs() > 0.3 {
            fluid = fluids.lava;
        }
    }
    Pool { level, fluid }
}

fn pool_level(
    fluids: &Fluids,
    formulas: &mut Column<'_>,
    (x, y, z): (i32, i32, i32),
    sea_level: i32,
    lowest: i32,
    under_water: bool,
) -> i32 {
    if formulas.at(fluids.ids.exclusion, y) > 0.0 {
        return DRY;
    }
    // 1 at the surface of a sea, falling to 0 at 64 blocks below it.
    let openness = if under_water {
        (1.0 - f64::from(lowest + SURFACE_MARGIN - y) / 64.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let wetness = f64::from(formulas.at(fluids.ids.floodedness, y)).clamp(-1.0, 1.0);
    let between = |dry: f64, open: f64| dry + (open - dry) * openness;
    if wetness > between(0.8, -0.3) {
        return sea_level;
    }
    if wetness <= between(0.4, -0.8) {
        return DRY;
    }
    // A level of its own, in steps of three, per 16x40x16 blocks.
    let cell = y.div_euclid(40);
    formulas.move_to(
        x.div_euclid(16),
        z.div_euclid(16),
        Rows {
            start: 0.0,
            step: 1.0,
        },
    );
    let spread = f64::from(formulas.at(fluids.ids.spread, cell) * 10.0);
    lowest.min(cell * 40 + 20 + (spread / 3.0).floor() as i32 * 3)
}

/// How strongly two pools push stone between them at a block.
fn pressure(
    fluids: &Fluids,
    formulas: &mut Column<'_>,
    barrier: &mut Option<f64>,
    (x, y, z): (i32, i32, i32),
    a: Pool,
    b: Pool,
) -> f64 {
    let (held_a, held_b) = (a.at(y), b.at(y));
    if held_a != AIR && held_b != AIR && held_a != held_b {
        return 2.0;
    }
    let difference = (a.level - b.level).abs();
    if difference == 0 {
        return 0.0;
    }
    let above_middle = f64::from(y) + 0.5 - 0.5 * f64::from(a.level + b.level);
    let inside = f64::from(difference) / 2.0 - above_middle.abs();
    let slope = if above_middle > 0.0 {
        if inside > 0.0 {
            inside / 1.5
        } else {
            inside / 2.5
        }
    } else {
        let inside = inside + 3.0;
        if inside > 0.0 {
            inside / 3.0
        } else {
            inside / 10.0
        }
    };
    let noise = if (-2.0..=2.0).contains(&slope) {
        *barrier.get_or_insert_with(|| {
            formulas.move_to(
                x,
                z,
                Rows {
                    start: 0.0,
                    step: 1.0,
                },
            );
            f64::from(formulas.at(fluids.ids.barrier, y))
        })
    } else {
        0.0
    };
    2.0 * (noise + slope)
}
