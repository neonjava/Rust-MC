//! Bodies in water and lava: how deep they are, how the stream takes them along
//! and how they swim.
//!
//! Why: farms wash mobs away with water, cows swim over a lake, and zombies
//! walk on its ground.
//!
//! Done: water and lava with their own speeds, streams, those that paddle to
//! stay up and those that sink, getting out over a low bank, and
//! waterfalls that press down beside a wall.
//! TODO: bubble columns, the faster lava of the Nether, zombies that become drowned.
//!
//! Sources: eight kinds of mobs followed tick by tick in pools, streams and
//! lava on the official Java 26.3 server (docs/provenance/mob-behaviour.md).

use super::Legs;
use crate::server::game::Game;
use crate::server::game::fluids::{FluidKind, FluidState};
use crate::server::game::ticks::NEIGHBORS;

type Pos = (i32, i32, i32);

/// The surface of a full fluid with none above, and of each lower amount.
const PARTS: f64 = 9.0;
/// Deeper than this mobs paddle to stay up, and do not jump.
pub(super) const DEEP: f64 = 0.4;
/// How much a mob rises more in a tick in which it paddles, and in how many of
/// a hundred ticks it does.
const PADDLE: f64 = 0.04;
const PADDLE_CHANCE: f32 = 0.8;
/// What a stream of water adds to the speed at once.
const WATER_STREAM: f64 = 0.014;
/// The same for lava, outside the Nether.
const LAVA_STREAM: f64 = 0.007 / 3.0;
/// How much stronger water that falls beside a wall runs down than to the side.
const PRESSES: f64 = 6.0;
/// The share of its speed that a mob keeps in a tick.
const WATER_KEEPS: f64 = 0.8;
const LAVA_KEEPS: f64 = 0.5;
/// How much faster a mob sinks in a tick.
pub(in crate::server::game) const WATER_SINKS: f64 = 0.005;
const LAVA_SINKS: f64 = 0.02;
/// A mob walks as fast as the square of its speed value times the first, and
/// adds its value times the second to its speed in a tick when it swims.
const WALK: f64 = 0.98 / 0.454;
const SWIM: f64 = 0.02 * 0.98;
/// The way, as on land, of a mob that adds `push` to its speed in a tick when it
/// swims.
pub(in crate::server::game) fn way_to_swim(push: f64) -> f64 {
    WALK * (push / SWIM).powi(2)
}

/// Bodies do not touch what is this near to their sides.
const TOUCH: f64 = 1.0e-3;

/// What a body has around it in water or lava.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Wet {
    pub kind: FluidKind,
    /// How high the fluid reaches above the feet.
    pub depth: f64,
    /// Where the stream goes, up to 1 along each axis.
    pub stream: [f64; 3],
    /// Whether it paddles in this tick.
    pub paddles: bool,
}

impl Wet {
    pub(super) fn is_deep(&self) -> bool {
        self.depth > DEEP
    }

    /// The share of its speed along x and z that a mob has after a tick.
    pub(super) fn keeps(&self) -> f64 {
        match self.kind {
            FluidKind::Water => WATER_KEEPS,
            FluidKind::Lava => LAVA_KEEPS,
        }
    }

    /// The speed along x and z after `velocity`, if it wants to go along `way`,
    /// given as it would walk on land.
    pub(super) fn pushed(&self, velocity: [f64; 3], way: [f64; 2], hurries: bool) -> [f64; 2] {
        let wanted = way[0].hypot(way[1]);
        let swims = if wanted == 0.0 {
            0.0
        } else if hurries {
            SWIM / wanted
        } else {
            (wanted / WALK).sqrt() * SWIM / wanted
        };
        let stream = self.current();
        std::array::from_fn(|side| {
            velocity[side * 2] + way[side] * swims + self.stream[side * 2] * stream
        })
    }

    /// What the stream adds to the speed of a mob.
    fn current(&self) -> f64 {
        self.pushes() * (self.depth / DEEP).min(1.0)
    }

    /// What the stream adds to the speed of an item at once.
    pub(in crate::server::game) fn pushes(&self) -> f64 {
        match self.kind {
            FluidKind::Water => WATER_STREAM,
            FluidKind::Lava => LAVA_STREAM,
        }
    }

    /// The speed up in this tick.
    pub(super) fn lifted(&self, speed: f64) -> f64 {
        let paddles = if self.paddles { PADDLE } else { 0.0 };
        speed + paddles + self.stream[1] * self.current()
    }

    /// The speed up or down for the next tick.
    pub(super) fn slowed(&self, speed: f64) -> f64 {
        match self.kind {
            FluidKind::Water => speed * WATER_KEEPS - WATER_SINKS,
            FluidKind::Lava if self.is_deep() => speed * LAVA_KEEPS - LAVA_SINKS,
            // Low lava holds a mob up like water.
            FluidKind::Lava => speed * WATER_KEEPS - WATER_SINKS - LAVA_SINKS,
        }
    }
}

/// How high the surface of `fluid` is in its cell.
fn surface(fluid: FluidState) -> f64 {
    f64::from(fluid.amount) / PARTS
}

impl Game {
    /// Where the fluid in the cell at `pos` runs, with a length of 1, or 0 if
    /// it stands still. What falls beside a wall presses down.
    fn stream_at(&self, pos: Pos, fluid: FluidState) -> [f64; 3] {
        let same = |pos| self.fluid_at(pos).filter(|other| other.kind == fluid.kind);
        let mut stream = [0.0; 2];
        for (dx, _, dz) in NEIGHBORS.into_iter().filter(|side| side.1 == 0) {
            let near = (pos.0 + dx, pos.1, pos.2 + dz);
            let lower = if let Some(other) = same(near) {
                surface(fluid) - surface(other)
            } else {
                // Over an edge it falls on the fluid below.
                let is_open = self
                    .store
                    .block(near.0, near.1, near.2)
                    .is_some_and(|state| !self.stops_rain(state));
                let below = same((near.0, near.1 - 1, near.2)).filter(|_| is_open);
                below.map_or(0.0, |other| {
                    surface(fluid) - surface(other) + 1.0 - 1.0 / PARTS
                })
            };
            stream[0] += f64::from(dx) * lower;
            stream[1] += f64::from(dz) * lower;
        }
        let length = stream[0].hypot(stream[1]);
        let [x, z] = if length > 0.0 {
            stream.map(|part| part / length)
        } else {
            stream
        };
        if !fluid.falling || !self.has_wall_beside(pos) {
            return [x, 0.0, z];
        }
        let length = x.hypot(z).hypot(PRESSES);
        [x / length, -PRESSES / length, z / length]
    }

    /// Whether a block that stops water is beside the cell at `pos` or the one above.
    fn has_wall_beside(&self, (x, y, z): Pos) -> bool {
        let is_wall = |x, y, z| {
            let state = self.store.block(x, y, z);
            state.is_some_and(|state| {
                self.fluid_states.of(state).is_none() && self.stops_rain(state)
            })
        };
        let mut sides = NEIGHBORS.into_iter().filter(|side| side.1 == 0);
        sides.any(|(dx, _, dz)| is_wall(x + dx, y, z + dz) || is_wall(x + dx, y + 1, z + dz))
    }

    /// Whether any part of a body with its feet at `position` is in water.
    pub(in crate::server::game) fn reaches_water(&self, position: [f64; 3], legs: Legs) -> bool {
        let [x, y, z] = position;
        let half = legs.half_width - TOUCH;
        let cells = |from: f64, to: f64| (from.floor() as i32)..=(to.floor() as i32);
        cells(y + TOUCH, y + legs.height - TOUCH).any(|cell_y| {
            cells(x - half, x + half).any(|cell_x| {
                cells(z - half, z + half).any(|cell_z| {
                    let is_water = |up: i32| {
                        self.fluid_at((cell_x, cell_y + up, cell_z))
                            .filter(|fluid| fluid.kind == FluidKind::Water)
                    };
                    is_water(0).is_some_and(|fluid| {
                        let is_full = is_water(1).is_some();
                        let height = if is_full { 1.0 } else { surface(fluid) };
                        f64::from(cell_y) + height - y >= TOUCH
                    })
                })
            })
        })
    }

    /// The fluid that a body with its feet at `position` is in. Water counts
    /// before lava.
    pub(in crate::server::game) fn wet_at(
        &mut self,
        position: [f64; 3],
        legs: Legs,
    ) -> Option<Wet> {
        let [x, y, z] = position;
        let (half, bottom) = (legs.half_width - TOUCH, y + TOUCH);
        let cells = |from: f64, to: f64| (from.floor() as i32)..=(to.floor() as i32);
        let mut wet: Option<(Wet, f64)> = None;
        for cell_y in cells(bottom, y + legs.height - TOUCH) {
            for cell_x in cells(x - half, x + half) {
                for cell_z in cells(z - half, z + half) {
                    let pos = (cell_x, cell_y, cell_z);
                    let Some(fluid) = self.fluid_at(pos) else {
                        continue;
                    };
                    let above = self.fluid_at((cell_x, cell_y + 1, cell_z));
                    let is_full = above.is_some_and(|above| above.kind == fluid.kind);
                    let height = if is_full { 1.0 } else { surface(fluid) };
                    let depth = f64::from(cell_y) + height - y;
                    let counts = match &wet {
                        None => true,
                        Some((wet, _)) => wet.kind == fluid.kind || fluid.kind == FluidKind::Water,
                    };
                    if depth < TOUCH || !counts {
                        continue;
                    }
                    let stream = self.stream_at(pos, fluid);
                    let (all, count) = wet.get_or_insert_with(|| (Wet::dry(fluid.kind), 0.0));
                    if all.kind != fluid.kind {
                        (*all, *count) = (Wet::dry(fluid.kind), 0.0);
                    }
                    all.depth = all.depth.max(depth);
                    for (sum, part) in all.stream.iter_mut().zip(stream) {
                        *sum += part;
                    }
                    *count += 1.0;
                }
            }
        }
        let (mut wet, count) = wet?;
        wet.stream = wet.stream.map(|part| part / count);
        wet.paddles = legs.floats && wet.is_deep() && self.random.next_float() < PADDLE_CHANCE;
        Some(wet)
    }
}

impl Wet {
    /// Nothing of a fluid yet.
    fn dry(kind: FluidKind) -> Self {
        Self {
            kind,
            depth: 0.0,
            stream: [0.0; 3],
            paddles: false,
        }
    }
}
