//! One tick of a mob on its legs: walking, stepping up, jumping and falling.
//!
//! Why: animals and monsters are moved by the server, so it has to know where
//! blocks stop them, and they share how.
//!
//! Done: boxes of every shape, among them slabs, stairs, fences and campfires;
//! steps up to 0.6 blocks without a jump and jumps of one block; falls that get
//! faster, speed that builds up and runs out over a few ticks, chickens that flutter
//! down, water and lava (`stride/wet.rs`), ice, soul sand, honey, slime, beds, webs and
//! powder snow (`stride/ground.rs`), ladders and vines, and spiders on walls.
//!
//! Sources: minecraft.wiki `Entity` (gravity 0.08, drag 0.98) and `Jumping`
//! (0.42), `Ladder` (0.15), `Slipperiness` (0.6 and 0.91, which make the grip); the step height as measured for players
//! (docs/provenance/movement-checks.md); mobs in shafts and pits
//! (docs/provenance/climbing.md).

pub(super) mod ground;
pub(super) mod wet;

use super::Game;
use super::fluids::FluidKind;
use super::movement::room::{Blocks, Room, walls_in};
use super::movement::{STEP, WorldBlocks};
use super::splashes::Dip;
use ground::{Ground, ground_below, hampers, underfoot};
pub(super) use wet::{Wet, way_to_swim};

/// Blocks per tick that a falling mob gains, and the share it keeps.
const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
/// The speed a jump starts with.
pub(super) const JUMP: f64 = 0.42;
/// The height of a jump over a block, and what a mob must gain by it.
const JUMP_HEIGHT: f64 = 1.0;
/// How fast it jumps from the ground of deep water.
const WET_JUMP: f64 = 0.295;
/// Who bumps into a bank from the water gets this fast, if there is air so high
/// above its feet.
const CLIMB_OUT: f64 = 0.3;
const BANK: f64 = 0.6;
/// The share of its falling speed that a bird keeps when it flaps its wings.
const FLAP: f64 = 0.6;
/// The part of the way from its speed to the one it wants that a mob makes good
/// in one tick: on the ground, where feet have a grip, and in the air.
pub(super) const GRIP: f64 = 0.454;
pub(super) const GLIDE: f64 = 0.09;
/// The speed of who is pressed against a wall that it climbs, before gravity takes its
/// part of it.
const CLIMB: f64 = 0.2;
/// The highest speed along each side, and down, of who holds on to a ladder.
const LADDER_SPEED: f64 = 0.15;
/// What is left of a speed along an axis is lost when it is less than this. A step is not,
/// however small.
const CRAWL: f64 = 0.003;
/// A shorter way than this is none.
const NOTHING: f64 = 1.0e-7;

/// What the legs of a mob know of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Legs {
    pub half_width: f64,
    pub height: f64,
    /// Whether it flaps its wings to fall slowly.
    pub flaps: bool,
    /// Whether it stays up in water; others sink.
    pub floats: bool,
    /// Whether it swims with all its might, and not as fast as it walks. It does
    /// not jump then.
    pub hurries: bool,
    /// Whether it goes up walls.
    pub climbs: bool,
    /// How much faster it gets in each tick in the air than others.
    pub heavier: f64,
}

/// Where a mob is and how it moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stance {
    pub position: [f64; 3],
    /// What it still has of its speed after its last step. A blow adds to it, and leaves
    /// `on_ground` as it is: the ground still holds a mob in the tick in which it leaves it.
    pub velocity: [f64; 3],
    pub on_ground: bool,
}

/// The part of its speed that a mob still has after a tick without steps.
pub(super) fn kept(on_ground: bool) -> f64 {
    1.0 - if on_ground { GRIP } else { GLIDE }
}

/// Moves a mob that wants to go along `way`, or was `knocked` and flies, on by
/// one tick. Returns whether it stands before a wall that it cannot get over.
pub(super) fn stride(
    stance: &mut Stance,
    legs: Legs,
    way: [f64; 2],
    knocked: bool,
    wet: Option<Wet>,
    blocks: &mut impl Blocks,
) -> bool {
    let body = (legs.half_width, legs.height);
    // The ground of its last step holds it, also if that ended beyond an edge.
    let ground = if stance.on_ground {
        ground_below(stance.position, legs.half_width, blocks)
    } else {
        Ground::PLAIN
    };
    let (kept, hold) = if stance.on_ground {
        (ground.keeps(), GRIP * ground.grips())
    } else {
        (1.0 - GLIDE, GLIDE)
    };
    let hampered = hampers(stance.position, body, blocks);
    // Who flies from a blow has no say in it.
    let way = if knocked { [0.0; 2] } else { way };
    let along = |axis: usize, wanted: f64| {
        let left = stance.velocity[axis];
        let left = if left.abs() < CRAWL { 0.0 } else { left };
        left + wanted * hold
    };
    let ([push_x, push_z], fall) = match &wet {
        Some(wet) => (
            wet.pushed(stance.velocity, way, legs.hurries),
            wet.lifted(stance.velocity[1]),
        ),
        None => {
            let more = if stance.on_ground { 0.0 } else { legs.heavier };
            (
                [along(0, way[0]), along(2, way[1])],
                stance.velocity[1] - more,
            )
        }
    };

    let (push_x, fall, push_z) = if wet.is_none() && is_climbed_at(stance.position, blocks) {
        let slowed = |push: f64| push.clamp(-LADDER_SPEED, LADDER_SPEED);
        (slowed(push_x), fall.max(-LADDER_SPEED), slowed(push_z))
    } else {
        (push_x, fall, push_z)
    };

    // What holds a body takes its part of each step, and all speed after it.
    let [part_x, part_y, part_z] = hampered.unwrap_or([1.0; 3]);
    let (push_x, fall, push_z) = (push_x * part_x, fall * part_y, push_z * part_z);
    let left = if hampered.is_some() { 0.0 } else { 1.0 };

    let is_deep = wet.is_some_and(|wet| wet.is_deep());

    let start = Room::of_body(stance.position, legs.half_width, legs.height);
    let around = start.swept(0, push_x).swept(2, push_z);
    let walls = walls_in(&around.swept(1, fall), &start, blocks);
    // Up or down first and then along the longer side, as clients do.
    let sides = if push_x.abs() < push_z.abs() {
        [2, 0]
    } else {
        [0, 2]
    };
    let along = |mut room: Room, walls: &[Room]| {
        let mut done = [0.0; 3];
        for axis in sides {
            let by = if axis == 0 { push_x } else { push_z };
            done[axis] = room.reach(axis, by, walls);
            room = room.moved(axis, done[axis]);
        }
        (room, done)
    };
    let gained = |done: [f64; 3]| done[0].abs() + done[2].abs();

    let down = start.reach(1, fall, &walls);
    let landed = fall < 0.0 && down - fall > NOTHING;
    let (_, mut done) = along(start.moved(1, down), &walls);
    done[1] = down;
    let missing = |done| push_x.abs() + push_z.abs() - gained(done) > NOTHING;
    let grounded = stance.on_ground || landed;
    let mut jumps = false;
    if missing(done) && grounded {
        let walls = walls_in(&around.swept(1, JUMP_HEIGHT), &start, blocks);
        let up = start.reach(1, STEP, &walls);
        let (stepped, mut over) = along(start.moved(1, up), &walls);
        // Back down onto what it stepped on.
        over[1] = up + stepped.reach(1, -up, &walls);
        if gained(over) - gained(done) > NOTHING {
            done = over;
        } else if landed && !(is_deep && legs.hurries) {
            let up = start.reach(1, JUMP_HEIGHT, &walls);
            let (_, over) = along(start.moved(1, up), &walls);
            jumps = JUMP_HEIGHT - up < NOTHING && gained(over) - gained(done) > NOTHING;
        }
    }
    let blocked = missing(done);

    for (place, by) in stance.position.iter_mut().zip(done) {
        *place += by;
    }
    // Slime and beds throw it up again.
    let (thrown, held) = if landed {
        let floor = underfoot(stance.position, legs.half_width, blocks);
        let thrown = floor.throws(fall, down, |fall| (fall - GRAVITY) * DRAG) * left;
        (thrown, floor.holds(thrown))
    } else {
        (0.0, 1.0)
    };
    let sticks = ground_below(stance.position, legs.half_width, blocks).sticks;
    // A wall ends the speed towards it, and the ground, the air or the water takes its share.
    let kept = wet.as_ref().map_or(kept, Wet::keeps) * left * held * sticks;
    for (axis, push) in [(0, push_x), (2, push_z)] {
        let is_free = (done[axis] - push).abs() <= NOTHING;
        stance.velocity[axis] = if is_free { push * kept } else { 0.0 };
    }
    stance.on_ground = landed;
    // A floor or a ceiling ends the speed up and down.
    let mut speed = if (done[1] - fall).abs() > NOTHING {
        thrown
    } else {
        fall * left
    };
    speed = match &wet {
        Some(wet) => wet.slowed(speed),
        None => (speed - GRAVITY) * DRAG,
    };
    if legs.flaps && !landed && speed < 0.0 {
        speed *= FLAP;
    }
    let is_on_ladder = blocked && is_climbed_at(stance.position, blocks);
    if is_on_ladder || blocked && legs.climbs {
        speed = match &wet {
            Some(_) => CLIMB,
            None => (CLIMB - GRAVITY) * DRAG,
        };
        stance.on_ground = false;
    } else if jumps {
        speed = if is_deep {
            WET_JUMP
        } else {
            JUMP * ground.jumps
        };
        stance.on_ground = false;
    } else if blocked && wet.is_some_and(|wet| wet.depth < speed + BANK) {
        // Out of the water, if there is room above the bank.
        let by = [
            stance.velocity[0],
            speed + BANK - done[1],
            stance.velocity[2],
        ];
        let there = Room::of_body(stance.position, legs.half_width, legs.height);
        let there = (0..3).fold(there, |room, axis| room.moved(axis, by[axis]));
        let walls = walls_in(&there, &start, blocks);
        if !walls.iter().any(|wall| wall.overlaps(&there)) {
            speed = CLIMB_OUT;
        }
    }
    stance.velocity[1] = speed;
    blocked && !jumps && grounded && !is_on_ladder
}

/// Whether somebody with their feet at `place` can climb there.
fn is_climbed_at(place: [f64; 3], blocks: &mut impl Blocks) -> bool {
    blocks.is_climbed(place.map(|part| part.floor() as i32))
}

/// Whether a mob got nowhere from `before` though it wanted to go along `way`.
/// One that slides along a wall still gets on.
pub(super) fn made_no_way(before: [f64; 3], stance: &Stance, way: [f64; 2]) -> bool {
    /// The least share of its speed that counts as getting on. Wide bodies turn so early
    /// that they rub past corners, very slowly at the end.
    const SHARE: f64 = 0.02;
    let moved = (stance.position[0] - before[0]).hypot(stance.position[2] - before[2]);
    moved < way[0].hypot(way[1]) * SHARE
}

impl Game {
    /// Whether a place is in water or lava.
    pub(super) fn is_fluid_at(&self, position: [f64; 3]) -> bool {
        let [x, y, z] = position.map(|place| place.floor() as i32);
        self.fluid_at((x, y, z)).is_some()
    }

    /// Whether there is water at `position`.
    pub(super) fn is_wet_at(&self, position: [f64; 3]) -> bool {
        let [x, y, z] = position.map(|place| place.floor() as i32);
        let fluid = self.fluid_at((x, y, z));
        fluid.is_some_and(|fluid| fluid.kind == FluidKind::Water)
    }

    /// Moves a mob on by one tick among the blocks of the world. Returns whether it stands
    /// before a wall, and what water did with it.
    pub(super) fn stride_in_world(
        &mut self,
        stance: &mut Stance,
        legs: Legs,
        way: [f64; 2],
        knocked: bool,
    ) -> (bool, Dip) {
        let (before, wet) = (stance.position, self.wet_at(stance.position, legs));
        let is_blocked = stride(stance, legs, way, knocked, wet, &mut self.walls());
        let after = stance.position;
        let was_in = wet.is_some_and(|wet| wet.kind == FluidKind::Water);
        let is_in = after != before && self.reaches_water(after, legs) || was_in;
        let dip = Dip {
            speed: std::array::from_fn(|axis| after[axis] - before[axis]),
            is_in,
            enters: is_in && !was_in,
        };
        (is_blocked, dip)
    }

    /// How high a mob jumps from where it stands, as a part of a jump from most blocks.
    pub(super) fn jumps_from(&mut self, position: [f64; 3], half_width: f64) -> f64 {
        ground_below(position, half_width, &mut self.walls()).jumps
    }

    /// The blocks of the world as mobs run into them.
    pub(super) fn walls(&mut self) -> WorldBlocks<'_> {
        WorldBlocks {
            store: &self.store,
            tables: &self.source.tables,
            tags: &self.block_tags,
            shapes: &mut self.mob_walls,
        }
    }
}

#[cfg(test)]
mod tests;
