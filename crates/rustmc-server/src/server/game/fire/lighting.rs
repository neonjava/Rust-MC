//! What lights a fire: lava, lightning, flint and steel, and fire charges.
//!
//! Why: a wooden house beside a lava lake burns down one day, and players
//! light their campfires and candles by hand.
//!
//! Done: lava that lights the air above it; lightning; both items on blocks, campfires,
//! candles and cakes with a candle.
//! TODO: TNT that is lit by hand; burning arrows that light candles.
//!
//! Measured on the official Java 26.3 server (docs/provenance/fire.md): each
//! block that lava lights, how often and how far, and what players are told.

use super::{Pos, beside};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::server::game::growing::changed;
use crate::server::game::ticks::NEIGHBORS;
use crate::server::game::use_block::block_centre;
use crate::server::placement::Face;
use crate::vanilla::random::RandomSource;

/// Lava has this many turns in one random tick: one as a block, one as a fluid.
const LAVA_TURNS: u32 = 2;
/// Lava climbs up to one block less than this in a turn. If it does not climb,
/// it tries this many blocks around itself.
const LAVA_STEPS: u32 = 3;
/// Both items sound a little lower or higher each time: the lowest pitch, and
/// how much more it may be.
const PITCH: (f32, f32) = (0.8, 0.4);

/// What is heard of a fire charge or of flint and steel.
pub(in crate::server::game) fn sound_of_lighter(is_charge: bool) -> &'static str {
    if is_charge {
        "minecraft:item.firecharge.use"
    } else {
        "minecraft:item.flintandsteel.use"
    }
}

/// How high that is.
pub(in crate::server::game) fn spark_pitch(random: &mut RandomSource) -> f32 {
    PITCH.0 + PITCH.1 * random.next_float()
}

impl Game {
    /// The random tick of the lava at `pos`.
    pub(in crate::server::game) fn light_by_lava(&mut self, pos: Pos) {
        if !self.is_fire_awake(pos) {
            return;
        }
        for _ in 0..LAVA_TURNS {
            let climbs = self.random.next_int_bounded(LAVA_STEPS);
            if climbs > 0 {
                self.climb_from_lava(pos, climbs);
                continue;
            }
            for _ in 0..LAVA_STEPS {
                let near = self.step_aside(pos, 0);
                let above = beside(near, (0, 1, 0));
                if self.is_air_at(above) && self.burning_at(near).is_lit_by_lava {
                    self.light(above);
                }
            }
        }
    }

    /// Walks up from the lava at `pos` and lights the first air beside
    /// something that catches fire. Anything solid stops it.
    fn climb_from_lava(&mut self, mut pos: Pos, climbs: u32) {
        for _ in 0..climbs {
            pos = self.step_aside(pos, 1);
            if self.is_air_at(pos) {
                let catches = |step| self.burning_at(beside(pos, step)).is_lit_by_lava;
                if NEIGHBORS.into_iter().any(catches) {
                    self.light(pos);
                    return;
                }
            } else if self.key_at(pos).is_none_or(|key| {
                self.block_tags
                    .contains("minecraft:blocks_lava_fire_spread", split_state(key).0)
            }) {
                return;
            }
        }
    }

    /// A block up to one to each side of `pos`, and `rise` above it.
    fn step_aside(&mut self, pos: Pos, rise: i32) -> Pos {
        let mut aside = || self.random.next_int_bounded(3) as i32 - 1;
        beside(pos, (aside(), rise, aside()))
    }

    /// Puts a new fire at `pos` if something holds it there.
    fn light(&mut self, pos: Pos) -> bool {
        self.fire_at(pos, 0).is_some_and(|key| self.put(pos, &key))
    }

    /// Lightning strikes into `pos`: a fire there, and up to `more` around it.
    pub(in crate::server::game) fn light_by_lightning(&mut self, pos: Pos, more: u32) {
        if !self.is_fire_awake(pos) {
            return;
        }
        if self.is_air_at(pos) {
            self.light(pos);
        }
        for _ in 0..more {
            let rise = self.random.next_int_bounded(3) as i32 - 1;
            let near = self.step_aside(pos, rise);
            if self.is_air_at(near) {
                self.light(near);
            }
        }
    }

    /// Lights the block at `pos`, or a fire at its `face`, with `item`, which
    /// is flint and steel or a fire charge. Returns whether it did anything.
    pub(in crate::server::game) fn light_by_hand(
        &mut self,
        id: ConnectionId,
        pos: Pos,
        face: Face,
        item: &str,
    ) -> bool {
        let Some(key) = self.key_at(pos) else {
            return false;
        };
        let (block, props) = split_state(key);
        // TODO: this sets TNT off.
        if block == "minecraft:tnt" {
            return false;
        }
        let has_wick = ["campfires", "candles", "candle_cakes"]
            .into_iter()
            .any(|tag| self.block_tags.contains(&format!("minecraft:{tag}"), block))
            && props.contains("lit=false")
            && !props.contains("waterlogged=true");
        let (at, done) = if has_wick {
            let lit = changed(key, &[("lit", "true")]);
            (pos, self.put(pos, &lit))
        } else {
            let at = face.step(pos);
            (at, self.is_air_at(at) && self.light(at))
        };
        if done {
            // The user's own client plays flint and steel, but not the charge.
            let is_charge = item == "minecraft:fire_charge";
            let sound = sound_of_lighter(is_charge);
            let but = (!is_charge).then_some(id);
            let pitch = spark_pitch(&mut self.random);
            self.play_sound_at(sound, block_centre(at), 1.0, pitch, but);
        }
        done
    }
}
