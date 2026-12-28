//! Players whom mobs push, as far as the server knows.
//!
//! Why: a client decides where its player is, but the official server moves its own copy of
//! the player for a moment in each tick. Mobs are pushed from there once more, so without it
//! they stand at another distance and leave it at other times.
//! Done: the speed that hits and mobs give a player, how it runs out, and the second push.
//! TODO: players who push each other.
//!
//! Sources: spiders, cave spiders and endermen at a player who stands still, and
//! `Set Entity Motion` after hits and poison, on the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::super::Game;
use super::super::stride::{Legs, Stance};
use super::crowd::{Body, Cells};
use crate::server::connection::ConnectionId;
use crate::server::join::GameMode;

/// How the legs of a player stop at walls.
const LEGS: Legs = Legs {
    half_width: super::PLAYER_HALF_WIDTH,
    height: crate::server::game::blocks::PLAYER_HEIGHT,
    flaps: false,
    floats: false,
    hurries: false,
    climbs: false,
    heavier: 0.0,
};

/// The speed that others gave a player. Their client knows only of hits.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::server::game) struct Drift {
    speed: [f64; 3],
    /// Whether a hit threw them up, until they would be down again.
    is_thrown: bool,
    /// Whether they are off the ground since.
    is_up: bool,
    /// Whether that was in this tick: they go from the next one on.
    is_new: bool,
}

impl Drift {
    /// That of a player who was hit, `on_ground` or not, and gets this fast.
    pub fn thrown(speed: [f64; 3], on_ground: bool) -> Self {
        Self {
            speed,
            is_thrown: speed[1] > 0.0,
            is_up: !on_ground,
            is_new: true,
        }
    }

    /// The same for one who was hit after all moved in this tick, and goes in the next.
    pub fn thrown_late(speed: [f64; 3], on_ground: bool) -> Self {
        Self {
            is_new: false,
            ..Self::thrown(speed, on_ground)
        }
    }

    /// The whole speed of a player who by themselves would fall as fast as `falls`.
    pub fn speed(&self, falls: f64) -> [f64; 3] {
        let [x, y, z] = self.speed;
        [x, if self.is_thrown { y } else { falls }, z]
    }

    fn is_still(&self) -> bool {
        !self.is_thrown && self.speed[0] == 0.0 && self.speed[2] == 0.0
    }

    fn pushed(&mut self, [x, z]: [f64; 2]) {
        self.speed[0] += x;
        self.speed[2] += z;
    }
}

impl Game {
    /// Lets the players drift for one tick. Those mobs that they would touch then push them
    /// and are pushed.
    pub(super) fn drift_players(&mut self, cells: &Cells) {
        let alive = self
            .players
            .iter()
            .filter(|(_, player)| !player.health.dead && player.game_mode != GameMode::Spectator);
        let bodies: Vec<(ConnectionId, Body)> = alive
            .map(|(id, player)| (*id, Body::of_player(player)))
            .collect();
        for (id, body) in bodies {
            let by = body.pushed_by_mobs(cells);
            let Some(player) = self.players.get_mut(&id) else {
                continue;
            };
            if std::mem::take(&mut player.drift.is_new) || (by.is_none() && player.drift.is_still())
            {
                continue;
            }
            player.drift.pushed(by.unwrap_or_default());
            let is_thrown = player.drift.is_thrown;
            let mut stance = Stance {
                position: body.feet,
                velocity: player.speed(),
                on_ground: if is_thrown {
                    !player.drift.is_up
                } else {
                    player.on_ground
                },
            };
            self.stride_in_world(&mut stance, LEGS, [0.0; 2], true);
            let there = body.moved_to(stance.position);
            self.shove(&there.pushes_mobs(cells));
            if let Some(player) = self.players.get_mut(&id) {
                player.drift = Drift {
                    speed: stance.velocity,
                    is_thrown: is_thrown && !stance.on_ground,
                    is_up: is_thrown && !stance.on_ground,
                    is_new: false,
                };
                let by = there.pushed_by_mobs(cells);
                player.drift.pushed(by.unwrap_or_default());
            }
        }
    }
}

#[cfg(test)]
mod tests;
