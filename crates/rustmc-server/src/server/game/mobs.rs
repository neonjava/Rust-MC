//! What all mobs have in common beyond their legs: where they look, how fast
//! they go, when they wander off, and what those who see them are told.
//!
//! Why: animals and monsters behaved alike only by chance while each had its own
//! copy of this, and none of the copies was like the official server.
//! Done: heads that turn by themselves (`look`), speeds and turns (`steer`),
//! idle walks (`wander`), short packets for viewers (`show`),
//! crowds that part (`crowd`), flight from what is feared (`fear`),
//! whom they fight (`foe`), voices and steps (`voice`).
//! TODO: goals of each kind in one place, senses such as hearing.
//!
//! Sources: recordings of the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

mod crowd;
mod fear;
mod foe;
mod look;
mod show;
mod steer;
mod voice;
mod wander;

pub(super) use fear::{CLOSE, Feared, away_from};
pub(super) use foe::{Foe, FoeBody, PLAYER_HALF_WIDTH};
pub(super) use look::{Gaze, Look};
pub(super) use show::{Pose, Told, show};
pub(super) use steer::{PACE, knocked, leap_towards, speed, turned, yaw_along};
pub(super) use voice::{STEP_VOLUME, Voice, pitch};
pub(super) use wander::{flight_from, wander_off};

use super::Game;
use super::reach::eye_position;
use crate::server::connection::ConnectionId;
use crate::server::join::GameMode;

/// What a mob keeps in mind, whatever its kind.
#[derive(Debug, Clone, Default)]
pub(super) struct Mind {
    pub look: Look,
    pub voice: Voice,
    /// What viewers were last told; `None` before the first of them.
    pub told: Option<Told>,
    /// It was hit or leapt: viewers are told at once.
    pub jolted: bool,
}

impl Game {
    /// Lets a mob with its `eyes` there turn its head for one tick. One that
    /// has nothing to look at may find something no farther than `range`.
    pub(super) fn look_around(
        &mut self,
        mind: &mut Mind,
        eyes: [f64; 3],
        (body, pitch): (f32, &mut f32),
        (range, walks): (f64, bool),
    ) {
        if mind.look.is_idle()
            && let Some(wish) = look::wish(&mut self.random)
        {
            match wish {
                look::Wish::Player => {
                    if let Some(id) = self.nearest_face(eyes, range) {
                        let ticks = look::player_ticks(&mut self.random);
                        mind.look.start(Gaze::Player(id), ticks);
                    }
                }
                look::Wish::Around if !walks => {
                    let yaw = self.random.next_float() * 360.0 - 180.0;
                    let ticks = look::around_ticks(&mut self.random);
                    mind.look.start(Gaze::Direction(yaw), ticks);
                }
                look::Wish::Around => {}
            }
        }
        let at = match mind.look.gaze() {
            Gaze::Nothing => None,
            Gaze::Direction(yaw) => Some((yaw, 0.0)),
            Gaze::Place(place) => Some(look::towards(eyes, place)),
            Gaze::Player(id) => self
                .players
                .get(&id)
                .filter(|player| !player.health.dead)
                .map(|player| eye_position(player.position, player.sneaking))
                .filter(|face| distance(*face, eyes) < range)
                .map(|face| look::towards(eyes, face)),
        };
        mind.look.turn(body, pitch, at, walks);
    }

    /// The nearest player that can be looked at from `eyes`.
    fn nearest_face(&self, eyes: [f64; 3], range: f64) -> Option<ConnectionId> {
        self.players
            .iter()
            .filter(|(_, player)| !player.health.dead && player.game_mode != GameMode::Spectator)
            .map(|(id, player)| {
                let face = eye_position(player.position, player.sneaking);
                (*id, distance(face, eyes))
            })
            .filter(|(_, away)| *away < range)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(id, _)| id)
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let square = |axis: usize| (a[axis] - b[axis]).powi(2);
    (square(0) + square(1) + square(2)).sqrt()
}
