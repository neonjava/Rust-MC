//! Long jumps of goats: on rocks above and below that they cannot walk to.
//!
//! Why: this is how goats get around on mountains.
//! Done: the choice of a place and an angle, the wait, the flight, and the landing.
//! TODO: frogs, which jump by the same rule from lily pad to lily pad.
//!
//! Sources: 226 jumps on the official 26.3 server; this gives the speeds of 210 to eight
//! digits (docs/provenance/goats.md).

use super::Animal;
use super::goats::{Act, Goat, ticks};
use super::pets::Errand;
use crate::server::game::Game;
use crate::server::game::movement::room::{Room, walls_in};
use crate::server::game::paths::Walker;
use crate::server::game::stride::kept;
use crate::vanilla::random::RandomSource;

/// How far to each side, up and down it looks, and how many places it considers.
const RANGE: i32 = 5;
const PLACES: usize = 4;
/// It would rather jump than drop further than this.
const STEPS_DOWN: i32 = 1;
/// From a ledge that is not higher than this it only jumps to places so far away; the
/// others it can drop to.
const EASY_LEDGE: f64 = 3.0;
const BEYOND_LEDGE: f64 = 4.0;
/// One try in so many comes to a jump; in the others something else comes up.
const JUMPS_SELDOM: u32 = 4;
/// Ticks for which it stands before it jumps.
const GATHERS: u32 = 40;
/// Ticks between a jump, or a try, and the next.
const BREAK: [u32; 2] = [600, 1_200];
const BREAK_AFTER_A_TRY: [u32; 2] = [300, 600];
/// The angles of its jumps, in degrees.
const ANGLES: [f64; 4] = [65.0, 70.0, 75.0, 80.0];
/// It aims so far before and above the middle of the place, with this share of the speed.
const SHORT_OF: f64 = 0.5;
const ABOVE: f64 = 0.5;
const SHARE: f64 = 0.95;
/// Blocks a tick that it loses upwards in each tick. The air does not slow it down.
const GRAVITY: f64 = 0.08;
/// The part of its size for which a goat looks whether a flight is clear. Its body itself
/// stays as large as ever.
const CURLED_UP: f64 = 0.7;
/// A flight is not longer than this.
const LONGEST: u32 = 100;

/// A jump: how it starts or goes on, and how long it has yet to wait.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Vault {
    velocity: [f64; 3],
    face: [f64; 3],
    waits: u32,
    /// Ticks it has been in the air.
    flies: u32,
}

impl Vault {
    pub fn is_in_the_air(&self) -> bool {
        self.flies > 0
    }
}

pub(super) fn break_after_a_jump(random: &mut RandomSource) -> u32 {
    ticks(random, BREAK)
}

/// The speed with which a goat jumps to a place that is `away` along x, y and z, at an
/// `angle` in degrees; none if that is too flat.
fn launch(away: [f64; 3], angle: f64) -> Option<[f64; 3]> {
    let [dx, dy, dz] = away;
    let whole = dx.hypot(dz);
    let far = whole - SHORT_OF;
    let (up, along) = angle.to_radians().sin_cos();
    let rise = far * up / along - dy - ABOVE;
    if far <= 0.0 || rise <= 0.0 {
        return None;
    }
    let speed = SHARE * (GRAVITY * far * far / (2.0 * along * along * rise)).sqrt();
    let sideways = speed * along / whole;
    Some([dx * sideways, speed * up, dz * sideways])
}

impl Game {
    /// Looks for a place to jump to, now and then.
    pub(super) fn look_for_a_jump(&mut self, goat: &mut Goat, animal: &Animal) -> Option<Errand> {
        goat.jumps_in = ticks(&mut self.random, BREAK_AFTER_A_TRY);
        if self.random.next_int_bounded(JUMPS_SELDOM) != 0 || self.is_fluid_at(animal.position) {
            return None;
        }
        let from = animal.position;
        let walker = Walker {
            deepest: STEPS_DOWN,
            ..animal.traveller(0.0).walker
        };
        let places = self.out_of_reach(from, walker, RANGE, PLACES);
        for place in places {
            let away = [0, 1, 2].map(|axis| place[axis] - from[axis]);
            let is_near = away[0].abs().max(away[2].abs()) < BEYOND_LEDGE;
            if is_near && (-EASY_LEDGE..0.0).contains(&away[1]) {
                continue;
            }
            let first = self.random.next_int_bounded(ANGLES.len() as u32) as usize;
            let angles = (0..ANGLES.len()).map(|next| ANGLES[(first + next) % ANGLES.len()]);
            for velocity in angles.filter_map(|angle| launch(away, angle)) {
                if self.can_fly(animal, velocity, place) {
                    goat.act = Act::Jumps(Vault {
                        velocity,
                        face: place,
                        waits: GATHERS,
                        flies: 0,
                    });
                    return Some(Errand::at(from, place, None));
                }
            }
        }
        None
    }

    /// Whether nothing is in the way of a jump until it comes down on `place`.
    fn can_fly(&mut self, animal: &Animal, mut velocity: [f64; 3], place: [f64; 3]) -> bool {
        let (half_width, height) = animal.bounds();
        let [half_width, height] = [half_width, height].map(|part| part * CURLED_UP);
        let nowhere = Room {
            from: [0.0; 3],
            to: [0.0; 3],
        };
        let mut at = animal.position;
        for _ in 0..LONGEST {
            for (part, speed) in at.iter_mut().zip(velocity) {
                *part += speed;
            }
            velocity[1] -= GRAVITY;
            if velocity[1] < 0.0 && at[1] <= place[1] {
                let reach = half_width + 0.5;
                return [0, 2]
                    .iter()
                    .all(|&axis| (at[axis] - place[axis]).abs() < reach);
            }
            let body = Room::of_body(at, half_width, height);
            let walls = walls_in(&body, &nowhere, &mut self.walls());
            if walls.iter().any(|wall| wall.overlaps(&body)) {
                return false;
            }
        }
        false
    }

    /// Goes on with a jump for a tick.
    pub(super) fn go_on_jumping(
        &mut self,
        goat: &mut Goat,
        animal: &mut Animal,
        mut vault: Vault,
    ) -> Option<Errand> {
        if vault.waits > 0 {
            vault.waits -= 1;
            let errand = Errand::at(animal.position, vault.face, None);
            goat.act = Act::Jumps(vault);
            return Some(errand);
        }
        let is_down = animal.on_ground || self.is_fluid_at(animal.position);
        if vault.flies > 0 && (is_down || vault.flies > LONGEST) {
            animal.velocity = [0.0; 3];
            goat.jumps_in = break_after_a_jump(&mut self.random);
            return Some(Errand::STAYS);
        }
        if vault.flies == 0 {
            let voice = (animal.kind, animal.voice_type, animal.is_baby());
            self.play_voice(animal.position, voice, "long_jump");
        } else {
            vault.velocity[1] -= GRAVITY;
            // A wall it met holds it.
            for axis in [0, 2] {
                if animal.velocity[axis] == 0.0 {
                    vault.velocity[axis] = 0.0;
                }
            }
        }
        vault.flies += 1;
        let [x, y, z] = vault.velocity;
        // The step takes from it what the air would.
        animal.velocity = [x / kept(false), y, z / kept(false)];
        animal.on_ground = false;
        goat.act = Act::Jumps(vault);
        Some(Errand::STAYS)
    }
}

#[cfg(test)]
mod tests;
