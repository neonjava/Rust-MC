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
mod drift;
mod fear;
mod foe;
mod look;
mod pursuit;
mod show;
mod steer;
mod voice;
mod wander;

pub(super) use drift::Drift;
pub(super) use fear::{CLOSE, Feared, away_from};
pub(super) use foe::{Foe, FoeBody, PLAYER_HALF_WIDTH};
pub(super) use look::{Gaze, Glances, Habits, Look, WALKING_LIMIT, between};
pub(super) use pursuit::{Manner, Pursuit, Turn};
pub(super) use show::{Hurry, Pass, Pose, Told, put_before_head, show, step_packet};
pub(super) use steer::{
    LEAP_UP, LEAP_UP_OF_CATS, PACE, ahead, attribute_of, knocked, leap_towards, speed, turned,
    yaw_along,
};
pub(super) use voice::{STEP_VOLUME, Voice, pitch};
pub(super) use wander::{Idle, Rhythm, flight_from};

use super::Game;
use super::splashes::Dip;
use crate::server::connection::ConnectionId;
use crate::server::join::GameMode;

/// What a mob keeps in mind, whatever its kind.
#[derive(Debug, Clone, Default)]
pub(super) struct Mind {
    pub look: Look,
    pub voice: Voice,
    pub idle: Idle,
    /// For how many ticks it has been in the world, up to when it does something.
    pub woke: u32,
    /// What viewers were last told; `None` before the first of them.
    pub told: Option<Told>,
    /// It was hit or leapt: viewers are told at once.
    pub jolted: bool,
    /// How its legs pushed it in the last tick.
    pub way: [f64; 2],
    /// Whether it leapt at somebody and has not landed: it cannot steer or bite then.
    pub leaps: bool,
    /// How it goes on until it lands after it set off beside a ladder.
    pub hop: Option<[f64; 2]>,
    /// Whether it came down from such a leap in the last tick.
    pub lands: bool,
    /// How far it is with its hunt.
    pub pursuit: Pursuit,
    /// What water did with it in this tick.
    pub dip: Dip,
}

impl Mind {
    /// Ticks in which a new mob does nothing yet.
    const WAKES: u32 = 4;

    /// One tick; whether it is long enough in the world to do something.
    pub fn is_awake(&mut self) -> bool {
        let is_awake = self.woke >= Self::WAKES;
        self.woke += u32::from(!is_awake);
        is_awake
    }

    /// Whether its feet do what it wants: not in a leap, nor in the tick after it landed, in
    /// which it can only bite.
    pub fn steers(&mut self) -> bool {
        !std::mem::take(&mut self.lands) && !self.leaps
    }

    /// A step after which it is `on_ground` or not.
    pub fn has_stepped(&mut self, on_ground: bool) {
        if self.leaps && on_ground {
            (self.leaps, self.lands) = (false, true);
        }
    }
}

impl Game {
    /// Lets a mob with its `eyes` there turn its head for one tick. One that
    /// has nothing to look at may find something, by the habits of its kind.
    pub(super) fn look_around(
        &mut self,
        mind: &mut Mind,
        eyes: [f64; 3],
        (body, pitch): (f32, &mut f32),
        (habits, walks): (Habits, bool),
    ) {
        let range = habits.notices;
        if let Some(wish) = mind.look.wish(habits, &mut self.random) {
            match wish {
                look::Wish::Player => {
                    if let Some(id) = self.nearest_face(eyes, range) {
                        let ticks = look::player_ticks(&mut self.random);
                        mind.look.start(Gaze::Player(id), ticks);
                    }
                }
                look::Wish::Around if habits.glances == Glances::Aside => {
                    let spot = look::spot_beside(eyes, body, &mut self.random);
                    let ticks = look::glance_ticks(habits.glances, &mut self.random);
                    mind.look.start(spot, ticks);
                }
                look::Wish::Around if walks => {}
                look::Wish::Around => {
                    let yaw = self.random.next_float() * 360.0 - 180.0;
                    let ticks = look::glance_ticks(habits.glances, &mut self.random);
                    mind.look.start(Gaze::Direction(yaw), ticks);
                }
            }
        }
        let at = match mind.look.gaze() {
            Gaze::Nothing => None,
            Gaze::Direction(yaw) => Some((yaw, 0.0)),
            Gaze::Spot(spot) => Some(look::towards_spot(eyes, spot)),
            Gaze::Place(place) | Gaze::Food(place, _) => Some(look::towards(eyes, place)),
            Gaze::Player(id) => self
                .players
                .get(&id)
                .filter(|player| !player.health.dead)
                .map(|player| player.eyes())
                .filter(|face| distance(*face, eyes) < range)
                .map(|face| look::towards(eyes, face)),
        };
        mind.look.turn(body, pitch, at, walks || habits.looks_ahead);
    }

    /// The nearest player that can be looked at from `eyes`.
    fn nearest_face(&self, eyes: [f64; 3], range: f64) -> Option<ConnectionId> {
        self.players
            .iter()
            .filter(|(_, player)| !player.health.dead && player.game_mode != GameMode::Spectator)
            .map(|(id, player)| {
                let face = player.eyes();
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
