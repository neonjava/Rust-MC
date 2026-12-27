//! How things on the ground move: through the air, over blocks, in water and in lava.
//!
//! Why: water carries what a farm drops to its chest, and what falls into lava is lost.
//! Done: falls and slides among blocks of every shape, ice, soul sand and honey; items that
//! float, go with a stream, burn, are pricked by cactus, and merge with others of their
//! kind; what viewers are told of all that.
//! TODO: slime that throws items up, bubble columns, hoppers.
//!
//! Sources: items summoned on the official Java 26.3 server, which tells the place and speed
//! of floating ones in every tick (docs/provenance/items-on-the-ground.md); minecraft.wiki
//! `Slipperiness` for the kinds of ice.

use std::collections::HashMap;
use std::sync::Arc;

use super::{DRAG, Dropped, GRAVITY, GROUND_FRICTION, ITEM_HALF_SIZE, NEVER_DESPAWNS};
use crate::net::framing::Packet;
use crate::server::game::Game;
use crate::server::game::block_sounds::Faller;
use crate::server::game::combat::{SoundSource, entity_motion_packet};
use crate::server::game::entity_files::Kept;
use crate::server::game::falling::split_state;
use crate::server::game::fluids::FluidKind;
use crate::server::game::mobs::step_packet;
use crate::server::game::movement::room::{Blocks, Room, walls_in};
use crate::server::game::splashes::Dip;
use crate::server::game::stride::Legs;

/// The height of an item.
const HEIGHT: f64 = 0.25;
/// An item as something that can be wet.
const BODY: Legs = Legs {
    half_width: ITEM_HALF_SIZE,
    height: HEIGHT,
    flaps: false,
    floats: false,
    hurries: false,
    climbs: false,
    heavier: 0.0,
};
/// From this depth on an item floats: it keeps so much of its speed to the sides in water
/// and in lava, and gets so much faster upward until it rises that fast.
const FLOATS_FROM: f64 = 0.1;
const WATER_KEEPS: f64 = 0.99;
const LAVA_KEEPS: f64 = 0.95;
const RISES: f64 = 5.0e-4;
const RISES_MOST: f64 = 0.06;
/// From what depth on a stream pushes it, twice in each tick.
const STREAM_FROM: f64 = 0.01;
/// How far below its feet the block lies that slows an item or lets it slip.
const BELOW: f64 = 0.5;
/// The share of its speed that is left on soul sand and honey.
const STICKY: f64 = 0.4;
/// An item that lies still tries to move in one of so many ticks.
const TRIES_EVERY: i64 = 4;
/// Below this speed one on the ground lies still.
const RESTING_SPEED: f64 = 0.003;
/// Ticks between two looks for others to merge with, for one that lies in its block and
/// for one that came into another one.
const MERGES_EVERY: i16 = 40;
const MOVING_MERGES_EVERY: i16 = 2;
/// How far apart the boxes of two items that merge are at most.
const MERGES_WITHIN: f64 = 0.5;
/// Ticks between two reports of an item on its way.
const UPDATE_TICKS: i16 = 20;
/// Smaller changes are not told: of its place in blocks, and of its speed.
const UNSEEN_WAY: f64 = 7.6e-6;
const UNSEEN_SPEED: f64 = 1.0e-7;
/// A jolt, a change of speed that is told at once.
const JOLT: f64 = 0.01;
/// Parts of a block in which moves are counted.
const UNITS: f64 = 4096.0;
/// The damage of a tick in fire, soul fire, lava and at a cactus.
const FIRE: f32 = 1.0;
const SOUL_FIRE: f32 = 2.0;
const LAVA: f32 = 4.0;
const CACTUS: f32 = 1.0;
/// The sound of what lava burns: its volume, least pitch and how much higher it can be.
const BURNS: [f32; 3] = [0.4, 2.0, 0.4];
/// What fire does not harm.
const FIREPROOF: [&str; 2] = ["minecraft:netherite_", "minecraft:ancient_debris"];

/// Moves a small body by its speed, first up or down and then along the longer side, until
/// blocks are in the way, which end the speed. Returns whether it landed.
pub(in crate::server::game) fn glide(
    position: &mut [f64; 3],
    velocity: &mut [f64; 3],
    (half_width, height): (f64, f64),
    blocks: &mut impl Blocks,
) -> bool {
    let start = Room::of_body(*position, half_width, height);
    let way = (0..3).fold(start, |room, axis| room.swept(axis, velocity[axis]));
    let walls = walls_in(&way, &start, blocks);
    let order = if velocity[0].abs() < velocity[2].abs() {
        [1, 2, 0]
    } else {
        [1, 0, 2]
    };
    let (mut room, mut landed) = (start, false);
    for axis in order {
        let wanted = velocity[axis];
        let done = room.reach(axis, wanted, &walls);
        room = room.moved(axis, done);
        position[axis] += done;
        if done.to_bits() != wanted.to_bits() {
            landed |= axis == 1 && wanted < 0.0;
            velocity[axis] = 0.0;
        }
    }
    landed
}

/// The share of its speed that something keeps on the block `state`.
fn slipperiness(state: &str) -> f64 {
    match split_state(state).0 {
        "minecraft:ice" | "minecraft:packed_ice" | "minecraft:frosted_ice" => 0.98,
        "minecraft:blue_ice" => 0.989,
        "minecraft:slime_block" => 0.8,
        _ => GROUND_FRICTION,
    }
}

/// What the block below an item does to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Ground {
    /// The share of its speed that it keeps on it, and above it.
    slips: f64,
    sticks: f64,
}

impl Ground {
    pub(super) fn of(state: Option<&str>) -> Self {
        let sticky = |state: &str| {
            matches!(
                split_state(state).0,
                "minecraft:soul_sand" | "minecraft:honey_block"
            )
        };
        Self {
            slips: state.map_or(GROUND_FRICTION, slipperiness),
            sticks: if state.is_some_and(sticky) {
                STICKY
            } else {
                1.0
            },
        }
    }
}

/// What viewers know of an item.
#[derive(Debug, Clone, Copy)]
pub(super) struct Known {
    place: [i64; 3],
    velocity: [f64; 3],
    on_ground: bool,
    /// Its age then.
    age: i16,
}

fn units(position: [f64; 3]) -> [i64; 3] {
    position.map(|part| (part * UNITS).round() as i64)
}

fn squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum()
}

impl Known {
    /// What they know of an item that appears there with that speed.
    pub(super) fn new(position: [f64; 3], velocity: [f64; 3], age: i16) -> Self {
        Self {
            place: units(position),
            velocity,
            on_ground: false,
            age,
        }
    }

    /// Where viewers think that it is.
    pub(super) fn position(&self) -> [f64; 3] {
        self.place.map(|part| part as f64 / UNITS)
    }
}

impl Dropped {
    /// Adds what a stream does to its speed.
    fn drift(&mut self) {
        let Some(wet) = &self.wet else {
            return;
        };
        if wet.depth > STREAM_FROM {
            for (speed, part) in self.item.velocity.iter_mut().zip(wet.stream) {
                *speed += part * wet.pushes();
            }
        }
    }

    /// Moves the item for one tick.
    pub(super) fn advance(&mut self, ground: Ground, blocks: &mut impl Blocks) {
        self.drift();
        let velocity = &mut self.item.velocity;
        match self.wet.filter(|wet| wet.depth > FLOATS_FROM) {
            Some(wet) => {
                let keeps = match wet.kind {
                    FluidKind::Water => WATER_KEEPS,
                    FluidKind::Lava => LAVA_KEEPS,
                };
                velocity[0] *= keeps;
                velocity[2] *= keeps;
                if velocity[1] < RISES_MOST {
                    velocity[1] += RISES;
                }
            }
            None => velocity[1] -= GRAVITY,
        }
        let size = (ITEM_HALF_SIZE, HEIGHT);
        let landed = glide(&mut self.item.position, velocity, size, blocks);
        let slips = if landed { ground.slips } else { 1.0 };
        let sideways = ground.sticks * DRAG * slips;
        velocity[0] *= sideways;
        velocity[1] *= DRAG;
        velocity[2] *= sideways;
        let still = |axis: usize| velocity[axis].abs() < RESTING_SPEED;
        self.resting = landed && still(0) && still(2);
        self.item.on_ground = landed;
    }

    /// What to tell viewers in this tick, in which its speed was `before`.
    pub(super) fn news(&mut self, before: [f64; 3]) -> Vec<Arc<Packet>> {
        let (position, velocity) = (self.item.position, self.item.velocity);
        let jolted = squared(before, velocity) > JOLT;
        let age = self.item.age;
        if !(age % UPDATE_TICKS == 0 || jolted || self.wet.is_some()) {
            return Vec::new();
        }
        let known = &mut self.known;
        let mut news = Vec::new();
        let changed = squared(known.velocity, velocity);
        let stops = velocity == [0.0; 3] && changed > 0.0;
        if changed > UNSEEN_SPEED || stops {
            known.velocity = velocity;
            news.push(entity_motion_packet(self.entity_id, velocity));
        }
        let place = units(position);
        let on_ground = self.item.on_ground;
        if squared(known.position(), position) >= UNSEEN_WAY {
            let ticks = age.saturating_sub(known.age).clamp(1, UPDATE_TICKS) as u32;
            let way: [i64; 3] = std::array::from_fn(|axis| place[axis] - known.place[axis]);
            let step = step_packet(self.entity_id, way, ticks, on_ground);
            let whole = || super::position_packet(self.entity_id, position, on_ground);
            news.push(
                step.filter(|_| on_ground == known.on_ground)
                    .unwrap_or_else(whole),
            );
            (known.place, known.on_ground) = (place, on_ground);
        }
        known.age = age;
        news.into_iter().map(Arc::new).collect()
    }

    /// Whether it may become one with others of its kind now.
    fn may_merge(&self, max: u16) -> bool {
        self.item.pickup_delay != super::NEVER_PICKED_UP
            && self.item.age != NEVER_DESPAWNS
            && self.item.stack.count() < max
    }
}

impl Game {
    /// Moves an item that somebody could see, and returns whether it is still there and in
    /// which block it was.
    pub(super) fn tick_item(&mut self, item: &mut Dropped) -> bool {
        let [x, y, z] = item.item.position;
        let cell = |[x, y, z]: [f64; 3]| [x, y, z].map(|part| part.floor() as i32);
        let is_wet = self.is_fluid_at([x, y, z]);
        let tries = (self.tick as i64 + i64::from(item.entity_id)).rem_euclid(TRIES_EVERY) == 0;
        if item.resting && !tries && !is_wet {
            return !self.harms_item(item);
        }
        if is_wet && item.wet.is_none() {
            item.wet = self.wet_at([x, y, z], BODY);
        }
        let was_dry = item.wet.is_none();
        let below = cell([x, y - BELOW, z]);
        let ground = Ground::of(self.state_name_at((below[0], below[1], below[2])));
        let speed = item.item.velocity;
        item.advance(ground, &mut self.walls());
        let at = item.item.position;
        item.wet = self.wet_at(at, BODY);
        if was_dry && item.wet.is_some_and(|wet| wet.kind == FluidKind::Water) {
            let dip = Dip {
                speed: [speed[0], speed[1] - GRAVITY, speed[2]],
                is_in: true,
                enters: true,
            };
            self.play_splash(Faller::Item, at, &dip);
        }
        item.drift();
        item.has_crossed = cell(at) != cell([x, y, z]);
        !self.harms_item(item)
    }

    /// Hurts an item by what it lies in; whether that was its end.
    fn harms_item(&mut self, item: &mut Dropped) -> bool {
        let at = item.item.position;
        let mut damage = 0.0_f32;
        let is_proof = FIREPROOF
            .iter()
            .any(|name| item.item.stack.item().starts_with(name));
        let cells = |from: f64, to: f64| from.floor() as i32..=to.floor() as i32;
        let half = ITEM_HALF_SIZE;
        for y in cells(at[1], at[1] + HEIGHT) {
            for x in cells(at[0] - half, at[0] + half) {
                for z in cells(at[2] - half, at[2] + half) {
                    let Some(state) = self.state_name_at((x, y, z)) else {
                        continue;
                    };
                    let harm = match split_state(state).0 {
                        "minecraft:fire" if !is_proof => FIRE,
                        "minecraft:soul_fire" if !is_proof => SOUL_FIRE,
                        "minecraft:cactus" => CACTUS,
                        _ => 0.0,
                    };
                    damage = damage.max(harm);
                }
            }
        }
        let in_lava = item.wet.is_some_and(|wet| wet.kind == FluidKind::Lava);
        if in_lava && !is_proof {
            damage = LAVA;
        }
        if damage == 0.0 || item.item.hurt(damage) {
            return false;
        }
        if in_lava {
            let [volume, low, more] = BURNS;
            let pitch = low + self.random.next_float() * more;
            let sound = "minecraft:entity.generic.burn";
            self.play_sound(SoundSource::Ambient, at, sound, volume, pitch);
        }
        true
    }

    /// Lets items that lie together become one, and returns those that are gone.
    pub(super) fn merge_items(&mut self) -> Vec<i32> {
        let looks = |item: &Dropped| {
            let every = if item.has_crossed {
                MOVING_MERGES_EVERY
            } else {
                MERGES_EVERY
            };
            item.item.age > 0 && item.item.age % every == 0
        };
        let most = |item: &Dropped| self.items.max_stack(item.item.stack.item()).unwrap_or(1);
        let mut looking: Vec<i32> = self
            .drops
            .values()
            .filter(|item| looks(item) && item.may_merge(most(item)))
            .map(|item| item.entity_id)
            .collect();
        if looking.is_empty() {
            return Vec::new();
        }
        looking.sort_unstable();
        // By blocks, so that a heap of thousands costs no more than its neighbours.
        let cell = |position: [f64; 3]| position.map(|part| part.floor() as i32);
        let mut places: HashMap<[i32; 3], Vec<i32>> = HashMap::new();
        for item in self
            .drops
            .values()
            .filter(|item| item.may_merge(most(item)))
        {
            let place = places.entry(cell(item.item.position)).or_default();
            place.push(item.entity_id);
        }
        let (mut changed, mut gone) = (Vec::new(), Vec::new());
        for id in looking {
            let Some(at) = self.drops.get(&id).map(|item| item.item.position) else {
                continue;
            };
            let [x, y, z] = cell(at);
            let mut near: Vec<i32> = (-1..=1)
                .flat_map(|dy| (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| [dx, dy, dz])))
                .filter_map(|[dx, dy, dz]| places.get(&[x + dx, y + dy, z + dz]))
                .flatten()
                .copied()
                .filter(|other| *other != id)
                .collect();
            near.sort_unstable();
            for other in near {
                if gone.contains(&id) {
                    break;
                }
                if gone.contains(&other) {
                    continue;
                }
                if let Some((kept, lost)) = self.merge_two(id, other) {
                    changed.push(kept);
                    gone.push(lost);
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        for id in changed {
            let chunk = self.drops.get(&id).map(Kept::chunk);
            if let Some(chunk) = chunk.filter(|_| !gone.contains(&id)) {
                self.entity_work.note(id, chunk);
                self.show_stack(id);
            }
        }
        gone
    }

    /// Puts the smaller of two items into the other, if they are of one kind, near and few
    /// enough. Returns the one that is left and the one that is not.
    fn merge_two(&mut self, id: i32, other: i32) -> Option<(i32, i32)> {
        let (one, two) = (self.drops.get(&id)?, self.drops.get(&other)?);
        let (a, b) = (one.item.position, two.item.position);
        let side = 2.0 * ITEM_HALF_SIZE + MERGES_WITHIN;
        let near = [side, HEIGHT, side];
        let touch = (0..3).all(|axis| (a[axis] - b[axis]).abs() < near[axis]);
        let (first, second) = (&one.item.stack, &two.item.stack);
        if !touch || !first.is_like(second) {
            return None;
        }
        let (kept, lost) = if second.count() < first.count() {
            (id, other)
        } else {
            (other, id)
        };
        let less = &self.drops.get(&lost)?.item;
        let (more, age, delay) = (less.stack.count(), less.age, less.pickup_delay);
        let item = &mut self.drops.get_mut(&kept)?.item;
        if !item.stack.grow(more) {
            return None;
        }
        item.age = item.age.min(age);
        item.pickup_delay = item.pickup_delay.max(delay);
        Some((kept, lost))
    }
}

#[cfg(test)]
mod tests;
