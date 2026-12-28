//! Fire: how it gets older, goes out, burns blocks and spreads.
//!
//! Why: a fire that only hurts is a lamp. In the real game it eats wooden
//! houses, stops at stone, and rain ends it.
//!
//! Each fire has its turn every 30 to 39 ticks. It may get older, go out, burn
//! one of the six blocks around it, and jump to air beside something that
//! burns. Older fires spread less. Each block has two numbers for this
//! (`fire/blocks.rs`): how easily it catches fire and how fast it burns away.
//!
//! Done: the above, fire that lasts on netherrack and magma, rain, damp
//! biomes, the shape beside what holds it, the game rule that limits where
//! fire is alive, lava that lights what is near it, lightning, and flint and steel and
//! fire charges (`fire/lighting.rs`).
//! TODO: TNT that fire sets off; portals.
//!
//! Sources: thousands of fires on the official Java 26.3 server
//! (docs/provenance/fire.md); minecraft.wiki `Fire`, revision 3936972.

mod blocks;
mod lighting;
#[cfg(test)]
mod tests;

use super::Game;
use super::falling::split_state;
use super::game_rules::GameRule;
use super::growing::{changed, number};
use super::hunger::Difficulty;
use super::ticks::{NEIGHBORS, NORMAL_PRIORITY};
use crate::server::placement::Face;
use crate::server::placement::surfaces::{Grip, holds};

pub(super) use blocks::BurningTable;
pub(super) use lighting::{sound_of_lighter, spark_pitch};

type Pos = (i32, i32, i32);

pub(super) const FIRE: &str = "minecraft:fire";
pub(super) const SOUL_FIRE: &str = "minecraft:soul_fire";
/// Ticks between two turns of a fire: this many, and up to one less than as
/// many more as the second number.
const PAUSE: (u32, u32) = (30, 10);
const OLDEST: u8 = 15;
/// The level event of a fire that a player hits out: its hiss.
const EVENT_FIRE_OUT: i32 = 1009;
/// A fire gets older in one of this many turns.
const AGEING: u32 = 3;
/// Older than this it goes out without anything that burns beside it.
const LONELY_AGE: u8 = 3;
/// At the highest age it goes out in one of this many turns, unless the block
/// below burns.
const LAST_TURNS: u32 = 4;
/// The chance that rain puts it out in a turn, and how much more for each age.
const RAIN_ENDS: (f32, f32) = (0.2, 0.03);
/// A block beside, or above and below, burns away with its number in so many.
const BESIDE: u32 = 300;
const UPRIGHT: u32 = 250;
/// How many fewer these are in damp biomes.
const DAMP: u32 = 50;
/// How far fire jumps down and up; sideways it is one block.
const DOWN: i32 = -1;
const UP: i32 = 4;
/// Out of how many it jumps, and how many more for each block above the first.
const JUMP: u32 = 100;

/// What the chance to jump is made of: a base, a part for each step of
/// difficulty, and what the age is added to before it divides them.
const REACH: (u32, u32, u32) = (40, 7, 30);
/// Fire takes the place of a block it burnt this many times out of so many,
/// the second number growing with its age.
const TAKES_OVER: (u32, u32) = (5, 10);
/// New fire is a step older than the one it comes from one time in so many.
const INHERITS: u32 = 5;

/// Out of [`JUMP`], how likely fire of an `age` jumps beside a block that
/// catches it with `ease`.
fn reach(ease: u32, difficulty: Difficulty, age: u8, damp: bool) -> u32 {
    let chance = (ease + REACH.0 + REACH.1 * difficulty as u32) / (u32::from(age) + REACH.2);
    if damp { chance / 2 } else { chance }
}

fn beside((x, y, z): Pos, (dx, dy, dz): Pos) -> Pos {
    (x + dx, y + dy, z + dz)
}

impl Game {
    fn burning_at(&self, (x, y, z): Pos) -> blocks::Burning {
        self.store
            .block(x, y, z)
            .map(|state| self.burning.of(state))
            .unwrap_or_default()
    }

    /// Whether the block at `pos` is firm enough for fire to stand on it.
    fn is_firm(&self, pos: Pos) -> bool {
        self.key_at(pos)
            .is_some_and(|key| holds(key, Face::Up, Grip::Whole, &self.block_tags))
    }

    /// The state fire of an `age` has at `pos`; none if nothing holds it there.
    pub(super) fn fire_at(&self, pos: Pos, age: u8) -> Option<String> {
        let below = beside(pos, (0, -1, 0));
        let ground = self.key_at(below)?;
        if self
            .block_tags
            .contains("minecraft:soul_fire_base_blocks", split_state(ground).0)
        {
            return Some(SOUL_FIRE.to_owned());
        }
        let burns = |step| self.burning_at(beside(pos, step)).ease > 0;
        let stands = self.is_firm(below) || burns((0, -1, 0));
        let sides = [(1, 0, 0), (0, 0, -1), (0, 0, 1), (0, 1, 0), (-1, 0, 0)];
        let [east, north, south, up, west] = sides.map(|step| !stands && burns(step));
        (stands || east || north || south || up || west).then(|| {
            format!("{FIRE}[age={age},east={east},north={north},south={south},up={up},west={west}]")
        })
    }

    /// Lets the fire at `pos` follow a change beside it: it changes its shape,
    /// or goes when nothing holds it any more.
    pub(super) fn mend_fire(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos) else {
            return;
        };
        let base = split_state(key).0;
        if base != FIRE && base != SOUL_FIRE {
            return;
        }
        // Beside a chunk that is not loaded nobody knows what holds it.
        let is_known = |step| self.key_at(beside(pos, step)).is_some();
        if !NEIGHBORS
            .into_iter()
            .filter(|step| step.1 == 0)
            .all(is_known)
        {
            return;
        }
        let next = self.fire_at(pos, number(key, "age").unwrap_or(0));
        // One kind of fire does not become the other.
        let next = next.filter(|next| split_state(next).0 == base);
        if next.as_deref() != Some(key) {
            self.put(pos, next.as_deref().unwrap_or("minecraft:air"));
        }
    }

    /// Tells everyone near `pos` that a fire, if `state` was one, was hit out.
    pub(super) fn hiss_if_fire(&mut self, pos: Pos, state: u32) {
        if self.is_fire(state) {
            self.broadcast_level_event(EVENT_FIRE_OUT, pos, 0, false);
        }
    }

    pub(super) fn is_fire(&self, state: u32) -> bool {
        let key = self.source.tables.state_name(state);
        matches!(key.map(|key| split_state(key).0), Some(FIRE | SOUL_FIRE))
    }

    /// When the fire at `pos` has its next turn.
    pub(super) fn schedule_fire(&mut self, pos: Pos) {
        let delay = PAUSE.0 + self.random.next_int_bounded(PAUSE.1);
        self.schedule_block_tick(pos, FIRE, u64::from(delay), NORMAL_PRIORITY);
    }

    /// Whether fire at `pos` is alive: near a player, as the game rule says.
    fn is_fire_awake(&self, (x, y, z): Pos) -> bool {
        let radius = self
            .game_rules
            .number(GameRule::FireSpreadRadiusAroundPlayer);
        // Measured to the corner of the block, as the official server does.
        let at = [x, y, z].map(f64::from);
        radius < 0
            || self.players.values().any(|player| {
                let far: f64 = (0..3).map(|i| (player.position[i] - at[i]).powi(2)).sum();
                far < f64::from(radius).powi(2)
            })
    }

    /// Whether rain falls on `pos` or on one of the blocks beside it.
    fn is_rained_on(&self, pos: Pos) -> bool {
        self.weather.is_raining()
            && [(0, 0, 0), (-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1)]
                .into_iter()
                .any(|step| self.rains_at(beside(pos, step)))
    }

    /// One turn of the fire at `pos`.
    pub(super) fn tick_fire(&mut self, pos: Pos) {
        let Some(age) = self
            .key_at(pos)
            .filter(|key| split_state(key).0 == FIRE)
            .and_then(|key| number(key, "age"))
        else {
            return;
        };
        self.schedule_fire(pos);
        if !self.is_fire_awake(pos) {
            return;
        }
        let below = beside(pos, (0, -1, 0));
        let lasts = self.key_at(below).is_some_and(|key| {
            self.block_tags
                .contains("minecraft:infiniburn_overworld", split_state(key).0)
        });
        let ends = RAIN_ENDS.0 + RAIN_ENDS.1 * f32::from(age);
        if !lasts && self.is_rained_on(pos) && self.random.next_float() < ends {
            self.put(pos, "minecraft:air");
            return;
        }
        let older = (age + u8::from(self.random.next_int_bounded(AGEING) == 0)).min(OLDEST);
        if !lasts && self.is_burnt_out(pos, age) {
            self.put(pos, "minecraft:air");
            return;
        }
        if older != age
            && let Some(key) = self.key_at(pos)
        {
            // The official server does not tell clients: all ages look alike.
            let key = changed(key, &[("age", &older.to_string())]);
            if let Ok(entry) = self.source.tables.state(&key) {
                self.write_block(pos, entry.id);
            }
        }
        let damp = self.store.climate(pos).is_some_and(|air| air.is_damp);
        for step in NEIGHBORS {
            let out_of = if step.1 == 0 { BESIDE } else { UPRIGHT };
            let out_of = if damp { out_of - DAMP } else { out_of };
            self.burn(beside(pos, step), out_of, age);
        }
        self.spread_fire(pos, age, damp);
    }

    /// Whether a fire of this `age` has nothing left to live on.
    fn is_burnt_out(&mut self, pos: Pos, age: u8) -> bool {
        let below = beside(pos, (0, -1, 0));
        let has_food = NEIGHBORS
            .into_iter()
            .any(|step| self.burning_at(beside(pos, step)).ease > 0);
        if !has_food {
            return age > LONELY_AGE || !self.is_firm(below);
        }
        age == OLDEST
            && self.burning_at(below).ease == 0
            && self.random.next_int_bounded(LAST_TURNS) == 0
    }

    /// The age of a new fire that comes from one of this `age`.
    fn age_of_young(&mut self, age: u8) -> u8 {
        (age + u8::from(self.random.next_int_bounded(INHERITS) == 0)).min(OLDEST)
    }

    /// Burns the block at `pos` away with its number in `out_of`. A young fire
    /// often takes its place.
    fn burn(&mut self, pos: Pos, out_of: u32, age: u8) {
        let speed = u32::from(self.burning_at(pos).speed);
        if speed == 0 || self.random.next_int_bounded(out_of) >= speed {
            return;
        }
        // TODO: TNT goes off instead.
        if self
            .key_at(pos)
            .is_some_and(|key| split_state(key).0 == "minecraft:tnt")
        {
            return;
        }
        let catches = self.random.next_int_bounded(u32::from(age) + TAKES_OVER.1) < TAKES_OVER.0
            && !self.rains_at(pos);
        let next = catches.then(|| {
            let age = self.age_of_young(age);
            self.fire_at(pos, age)
        });
        self.put(pos, next.flatten().as_deref().unwrap_or("minecraft:air"));
    }

    /// Lets a fire jump to the air around it.
    fn spread_fire(&mut self, pos: Pos, age: u8, damp: bool) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                for dy in DOWN..=UP {
                    let to = beside(pos, (dx, dy, dz));
                    if to == pos || !self.is_air_at(to) {
                        continue;
                    }
                    let near = NEIGHBORS.into_iter();
                    let ease = near
                        .map(|step| self.burning_at(beside(to, step)).ease)
                        .max();
                    let Some(ease) = ease.filter(|ease| *ease > 0) else {
                        continue;
                    };
                    let chance = reach(u32::from(ease), self.difficulty, age, damp);
                    let out_of = JUMP * (dy.max(1) as u32);
                    if chance == 0
                        || self.random.next_int_bounded(out_of) > chance
                        || self.is_rained_on(to)
                    {
                        continue;
                    }
                    let young = self.age_of_young(age);
                    if let Some(key) = self.fire_at(to, young) {
                        self.put(to, &key);
                    }
                }
            }
        }
    }
}
