//! Splashes, swimming, jumps and slides, as others see and hear them.
//!
//! Why: clients move their own player, so nobody else would know that somebody jumped,
//! fell into water or slides down honey unless the server says so.
//! Done: the splash and the strokes of players, mobs, items and arrows; jumps; slides down
//! honey, which also end a fall; how players slide down what they climb.
//! TODO: mobs that slide down honey, bubble columns, and the splash of boats.
//!
//! Sources: every packet that two players were told of on the official Java 26.3 server
//! (docs/provenance/movement-checks.md); minecraft.wiki `Honey Block` for who slides.

use std::sync::Arc;

use super::Game;
use super::block_sounds::Faller;
use super::combat::{SoundSource, entity_motion_packet};
use super::digging::base_block_name;
use super::digging::entity_event_packet;
use super::effects::EffectKind;
use super::falling::split_state;
use super::stride::wet::WATER_SINKS;
use super::stride::{JUMP, Legs, Stance};
use crate::server::connection::ConnectionId;
use crate::server::join::GameMode;

/// How loud a speed is that enters water, and one that swims.
const SPLASH: f64 = 0.2;
const STROKE: f64 = 0.35;
/// From this volume on, a player's splash sounds like one from high up.
const HIGH_SPEED: f64 = 0.25;
/// The share of the speed to the sides that counts, squared.
const SIDEWAYS: f64 = 0.2;
/// How far the pitch of water is off at most.
const PITCH_SPREAD: f32 = 0.4;
/// How much faster to the front one jumps who sprints.
const LEAP: f64 = 0.2;
/// How much higher each level of Jump Boost begins.
const BOOST: f64 = 0.1;
/// The share of a jump that is left on honey.
const STICKY: f64 = 0.5;
/// Who falls faster than this slides down honey, and how fast then.
const SLIDES_FROM: f64 = -0.08;
const SLIDES: f64 = -0.05;
/// How fast one slides down a ladder at most, and gets on beside it.
const ON_LADDER: f64 = 0.15;
/// What even those who sneak slide down.
const SCAFFOLDING: &str = "minecraft:scaffolding";
/// How far the middle of a honey block is from the middle of who touches its side, besides
/// half their width, and how high above its floor their feet are at most.
const HONEY_SIDE: f64 = 0.4375;
const HONEY_TOP: f64 = 0.9375;
/// A slide is heard, and seen, in one of so many ticks.
const SLIDE_HEARD: u32 = 5;
/// `Entity Event` for the crumbs of honey behind who slides.
const EVENT_HONEY: u8 = 53;
/// A length that does not count.
const NOTHING: f64 = 1.0e-7;

/// The legs of a player, for how fast the server thinks they fall.
const LEGS: Legs = Legs {
    half_width: 0.3,
    height: 1.8,
    flaps: false,
    floats: false,
    hurries: false,
    climbs: false,
    heavier: 0.0,
};

/// What water did with a body in one tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Dip {
    /// How fast it went.
    pub speed: [f64; 3],
    /// Whether it is in water now, and whether it was not before.
    pub is_in: bool,
    pub enters: bool,
}

/// How fast the server thinks a player goes, who really is where their client says.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Sway {
    pub velocity: [f64; 3],
    pub is_wet: bool,
    /// Where the player was in the last tick, and whether there was ground under them.
    at: [f64; 3],
    is_held: bool,
}

/// How strong a speed is for water.
fn strength([x, y, z]: [f64; 3]) -> f64 {
    ((x * x + z * z) * SIDEWAYS + y * y).sqrt()
}

impl Faller {
    /// The name of its sounds in water.
    fn in_water(self) -> &'static str {
        match self {
            Self::Player(_) => "player",
            Self::Monster => "hostile",
            Self::Slime | Self::Animal | Self::Item | Self::Arrow => "generic",
        }
    }
}

impl Game {
    /// Lets it be heard that `who` got into the water at `at`.
    pub(super) fn play_splash(&mut self, who: Faller, at: [f64; 3], dip: &Dip) {
        if !dip.enters {
            return;
        }
        let volume = (strength(dip.speed) * SPLASH).min(1.0);
        let fast = matches!(who, Faller::Player(_)) && volume >= HIGH_SPEED;
        let more = if fast { ".high_speed" } else { "" };
        self.play_water(who, at, &format!("splash{more}"), volume);
    }

    /// Lets one stroke of `who` be heard.
    pub(super) fn play_stroke(&mut self, who: Faller, at: [f64; 3], speed: [f64; 3]) {
        let volume = (strength(speed) * STROKE).min(1.0);
        self.play_water(who, at, "swim", volume);
    }

    fn play_water(&mut self, who: Faller, at: [f64; 3], what: &str, volume: f64) {
        let sound = format!("minecraft:entity.{}.{what}", who.in_water());
        let off = self.random.next_float() - self.random.next_float();
        let how = [volume as f32, 1.0 + off * PITCH_SPREAD];
        self.play_sound_to_others(who.source(), at, &sound, how, who.player());
    }

    /// Follows a player who moved `from` one place to where they are now: whether they
    /// jumped, fell into water or swim.
    pub(super) fn sway_of_player(&mut self, id: ConnectionId, from: [f64; 3], was_standing: bool) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.game_mode == GameMode::Spectator {
            return;
        }
        let at = player.position;
        if was_standing && !player.on_ground && at[1] > from[1] {
            self.show_jump(id, from);
        }
        self.dip_player(id);
    }

    /// Lets it be heard if a player got into water where they are now.
    fn dip_player(&mut self, id: ConnectionId) {
        let Some(at) = self.players.get(&id).map(|player| player.position) else {
            return;
        };
        let is_wet = self.reaches_water(at, LEGS);
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let dip = Dip {
            speed: player.sway.velocity,
            is_in: is_wet,
            enters: is_wet && !player.sway.is_wet,
        };
        player.sway.is_wet = is_wet;
        self.play_splash(Faller::Player(id), at, &dip);
    }

    /// Shows others that a player jumped off the ground at `from`.
    fn show_jump(&mut self, id: ConnectionId, from: [f64; 3]) {
        let sticks = self.is_honey(from.map(|part| part.floor() as i32), 1);
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let boost = f64::from(player.effects.level(EffectKind::JumpBoost)) * BOOST;
        let speed = &mut player.sway.velocity;
        speed[1] = JUMP * if sticks { STICKY } else { 1.0 } + boost;
        if player.sprinting {
            let (sin, cos) = f64::from(player.yaw).to_radians().sin_cos();
            speed[0] -= sin * LEAP;
            speed[2] += cos * LEAP;
        }
        // Their place goes with it, and they are off the ground from here on.
        player.is_changed = true;
        let packet = entity_motion_packet(player.entity_id, *speed);
        let entity_id = player.entity_id;
        self.send_about(id, entity_id, &Arc::new(packet), false);
    }

    /// Lets everybody's speed go on for a tick, as if they did nothing.
    pub(super) fn tick_sways(&mut self) {
        let ids: Vec<ConnectionId> = self.players.keys().copied().collect();
        for id in ids {
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            let (at, on_ground) = (player.position, player.on_ground);
            let rests = player.health.dead
                || player.flying
                || player.awaiting_teleport.is_some()
                || player.asleep.is_some()
                || player.game_mode == GameMode::Spectator;
            let (sneaks, sprints) = (player.sneaking, player.sprinting);
            let mut slid = 0.0;
            if !rests && player.sway.at != at {
                // Teleports bring players into water as well.
                self.dip_player(id);
            }
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            let mut sway = player.sway;
            let stands = sway.is_held && sway.at == at && !sway.is_wet;
            sway.at = at;
            if rests {
                (sway.velocity, sway.is_held) = ([0.0; 3], false);
            } else if !stands || sway.velocity[0] != 0.0 || sway.velocity[2] != 0.0 {
                if !on_ground && sway.velocity[1] < SLIDES_FROM && self.touches_honey(at) {
                    sway.velocity[1] = SLIDES;
                    self.show_slide(id, at);
                }
                let climbed = self.climbed_at(at).filter(|_| !on_ground);
                if let Some(block) = climbed {
                    let [x, y, z] = sway.velocity;
                    let holds = sneaks && block != SCAFFOLDING;
                    let down = if holds { 0.0 } else { -ON_LADDER };
                    let aside = |part: f64| part.clamp(-ON_LADDER, ON_LADDER);
                    sway.velocity = [aside(x), y.max(down), aside(z)];
                }
                let climbs = climbed.is_some();
                let mut ghost = Stance {
                    position: at,
                    velocity: sway.velocity,
                    on_ground,
                };
                self.stride_in_world(&mut ghost, LEGS, [0.0; 2], false);
                (sway.velocity, sway.is_held) = (ghost.velocity, ghost.on_ground);
                if sway.is_wet && sprints {
                    // Who swims lying does not sink.
                    sway.velocity[1] += WATER_SINKS;
                }
                if climbs {
                    let by: [f64; 3] = std::array::from_fn(|axis| ghost.position[axis] - at[axis]);
                    slid = by[0].hypot(by[1]).hypot(by[2]);
                }
            }
            if let Some(player) = self.players.get_mut(&id) {
                player.sway = sway;
            }
            if slid > 0.0 {
                self.stride_of_player(id, slid, true);
            }
        }
    }

    /// A player slides down honey for a tick, which ends their fall.
    fn show_slide(&mut self, id: ConnectionId, at: [f64; 3]) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.health.exposure.reset_fall();
        let entity_id = player.entity_id;
        if self.random.next_int_bounded(SLIDE_HEARD) == 0 {
            let sound = "minecraft:block.honey_block.slide";
            self.play_sound_to_others(SoundSource::Players, at, sound, [1.0; 2], Some(id));
        }
        if self.random.next_int_bounded(SLIDE_HEARD) == 0 {
            let packet = entity_event_packet(entity_id, EVENT_HONEY);
            self.send_about(id, entity_id, &Arc::new(packet), true);
        }
    }

    /// The block that somebody with their feet at `at` climbs, such as a ladder.
    pub(super) fn climbed_at(&self, at: [f64; 3]) -> Option<&str> {
        let [x, y, z] = at.map(|part| part.floor() as i32);
        let block = base_block_name(self.state_name_at((x, y, z))?);
        self.block_tags
            .contains("minecraft:climbable", block)
            .then_some(block)
    }

    /// Whether the block `below` a place is honey.
    fn is_honey(&self, [x, y, z]: [i32; 3], below: i32) -> bool {
        let state = self.state_name_at((x, y - below, z));
        state.is_some_and(|state| split_state(state).0 == "minecraft:honey_block")
    }

    /// Whether a player with their feet at `at` touches the side of a honey block.
    fn touches_honey(&self, at: [f64; 3]) -> bool {
        let half = LEGS.half_width;
        let cells =
            |from: f64, to: f64| (from + NOTHING).floor() as i32..=(to - NOTHING).floor() as i32;
        let beside = |cell: i32, axis: usize| {
            let away = (f64::from(cell) + 0.5 - at[axis]).abs();
            away + NOTHING > HONEY_SIDE + half
        };
        cells(at[1], at[1] + LEGS.height).any(|y| {
            at[1] <= f64::from(y) + HONEY_TOP
                && cells(at[0] - half, at[0] + half).any(|x| {
                    cells(at[2] - half, at[2] + half)
                        .any(|z| (beside(x, 0) || beside(z, 2)) && self.is_honey([x, y, z], 0))
                })
        })
    }
}

#[cfg(test)]
mod tests;
