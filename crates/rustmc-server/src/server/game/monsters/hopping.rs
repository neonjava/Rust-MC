//! Slimes: hops instead of steps, bodies of several sizes, and what is left of one.
//!
//! Why: a slime has no legs and no way to look for. It sits, hops the way it faces
//! and hurts whoever it lands on, and a large one falls apart into smaller ones.
//! Done: the wait between two hops, their speed, turning, hunting, swimming,
//! hits, sizes, sounds and splitting.
//! TODO: magma cubes, which hop the same way.
//!
//! Sources: slimes of sizes 1, 2 and 4 followed tick by tick on the official Java
//! 26.3 server (docs/provenance/slimes.md).

use std::collections::BTreeMap;

use super::Monster;
use super::hunt::Prey;
use super::kinds::{Family, MonsterKind};
use crate::net::crypto::random_bytes;
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::combat::Difficulty;
use crate::server::game::entity_files::Kept;
use crate::server::game::mobs::{Look, turned};
use crate::server::game::stride::{JUMP, kept, way_to_swim};
use crate::storage::mobs::SavedMob;
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

/// Its size in a file, which is one less, and whether it stood on the ground.
const SIZE: &str = "Size";
const WAS_ON_GROUND: &str = "wasOnGround";
/// The tags the smaller ones take over: a name, and to stay or be unhurt for good.
const PASSED_ON: [&str; 4] = [
    "CustomName",
    "CustomNameVisible",
    "PersistenceRequired",
    "Invulnerable",
];

/// The largest there is on the official server.
const LARGEST: i32 = 127;
/// New ones have size 1, 2 or 4, each as often as the others.
const NEW_SIZES: u32 = 3;

/// It acts in one of so many ticks.
const ACTS_EVERY: u64 = 2;
/// Its turns to act that it waits for between two hops, and how much shorter the
/// wait is when it hunts.
const WAIT: u32 = 10;
const WAIT_MORE: u32 = 20;
const HUNTING_HASTE: u32 = 3;
/// Ticks until one that does not hunt turns somewhere else.
const TURN: u32 = 40;
const TURN_MORE: u32 = 60;
/// Degrees it turns in a tick, towards its prey and otherwise.
const PREY_TURN: f32 = 10.0;
const FREE_TURN: f32 = 90.0;
/// What it adds to its speed in a tick, as a share of its speed value: in the air,
/// and how much more when it swims.
const IN_AIR: f64 = 0.02;
const SWIMS: f64 = 1.2;
/// It does not notice players who stand higher or lower than this.
const NOTICES_UP_TO: f64 = 4.0;
/// Ticks between two blows of one.
const BLOW_EVERY: u32 = 10;
/// How loud it is for each step of its size.
const VOLUME: f32 = 0.4;

/// What only a slime has.
#[derive(Debug, Clone)]
pub(in crate::server::game) struct Hopper {
    pub size: u8,
    /// Its turns to act until the next hop.
    wait: u32,
    /// Where it wants to face, and how long.
    heading: f32,
    turns_in: u32,
    was_on_ground: bool,
}

/// What a slime did in a tick besides moving.
#[derive(Debug, Default)]
pub(super) struct Hopped {
    pub hit: Vec<ConnectionId>,
    pub sounds: Vec<(&'static str, f32)>,
}

impl Hopper {
    pub fn of(kind: MonsterKind, tags: &BTreeMap<String, Tag>, yaw: f32) -> Option<Self> {
        let number = |name| tags.get(name).and_then(Tag::as_i32).unwrap_or(0);
        (kind.family() == Family::Slime).then(|| Self {
            size: number(SIZE).saturating_add(1).clamp(1, LARGEST) as u8,
            wait: 0,
            heading: yaw,
            turns_in: 0,
            was_on_ground: number(WAS_ON_GROUND) != 0,
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        let size = i32::from(self.size) - 1;
        tags.insert(SIZE.to_owned(), Tag::Int(size));
        let on_ground = i8::from(self.was_on_ground);
        tags.insert(WAS_ON_GROUND.to_owned(), Tag::Byte(on_ground));
    }

    /// Whether the smallest, which hurt nobody.
    pub fn is_tiny(&self) -> bool {
        self.size == 1
    }

    pub fn health(&self) -> f32 {
        f32::from(self.size).powi(2)
    }

    /// Its speed value.
    fn pace(&self) -> f64 {
        0.2 + 0.1 * f64::from(self.size)
    }

    pub fn damage(&self, difficulty: Difficulty) -> f32 {
        let damage = if self.is_tiny() {
            0.0
        } else {
            f32::from(self.size)
        };
        match difficulty {
            Difficulty::Peaceful => 0.0,
            Difficulty::Easy => damage.min(damage / 2.0 + 1.0),
            Difficulty::Normal => damage,
            Difficulty::Hard => damage * 1.5,
        }
    }

    pub fn volume(&self) -> f32 {
        f32::from(self.size) * VOLUME
    }

    /// What it adds to its speed this tick, as a way to walk or swim, and whether it
    /// hops.
    fn push(&mut self, place: Place, hunts: bool, random: &mut RandomSource) -> (f64, bool) {
        let along = |push: f64, on_ground: bool| push / (1.0 - kept(on_ground));
        match place {
            Place::Fluid => (way_to_swim(IN_AIR * SWIMS * self.pace()), false),
            Place::Air { acts: true } => (along(IN_AIR * self.pace(), false), false),
            Place::Ground { acts: true } if self.wait == 0 => {
                self.wait = WAIT + random.next_int_bounded(WAIT_MORE);
                if hunts {
                    self.wait /= HUNTING_HASTE;
                }
                (along(self.pace().powi(2), true), true)
            }
            Place::Ground { acts: true } => {
                self.wait -= 1;
                (0.0, false)
            }
            Place::Air { .. } | Place::Ground { .. } => (0.0, false),
        }
    }
}

/// Where a slime is, and whether it is its turn to act.
#[derive(Debug, Clone, Copy)]
enum Place {
    Ground { acts: bool },
    Air { acts: bool },
    Fluid,
}

/// The tag that says how large a new slime is.
pub(super) fn new_size(random: &mut RandomSource) -> (String, Tag) {
    let size = 1 << random.next_int_bounded(NEW_SIZES);
    (SIZE.to_owned(), Tag::Int(size - 1))
}

impl Monster {
    /// Whether it cannot notice a player whose feet are at `feet` because of the
    /// height between them.
    pub(super) fn overlooks(&self, feet: [f64; 3]) -> bool {
        self.hopper.is_some() && (feet[1] - self.position[1]).abs() > NOTICES_UP_TO
    }

    pub(super) fn is_tiny_slime(&self) -> bool {
        self.hopper.as_ref().is_some_and(Hopper::is_tiny)
    }

    pub(super) fn hurt_sound(&self, in_water: bool) -> &'static str {
        if self.is_tiny_slime() {
            return "minecraft:entity.slime.hurt_small";
        }
        self.kind.hurt_sound(in_water)
    }

    pub(super) fn death_sound(&self, in_water: bool) -> &'static str {
        if self.is_tiny_slime() {
            return "minecraft:entity.slime.death_small";
        }
        self.kind.death_sound(in_water)
    }

    pub(super) fn volume(&self) -> f32 {
        self.hopper.as_ref().map_or(1.0, Hopper::volume)
    }
}

impl Game {
    /// One tick of a slime that hunts `prey`, if any, among the `players` it can hurt.
    pub(super) fn tick_slime(
        &mut self,
        mob: &mut Monster,
        prey: Option<&Prey>,
        players: &[(ConnectionId, [f64; 3])],
    ) -> Hopped {
        let mut done = Hopped::default();
        let in_fluid = self.is_fluid_at(mob.position);
        let turn = self.tick.wrapping_add(mob.entity_id as u64);
        let acts = turn.is_multiple_of(ACTS_EVERY);
        let place = match (in_fluid, mob.on_ground) {
            (true, _) => Place::Fluid,
            (_, true) => Place::Ground { acts },
            _ => Place::Air { acts },
        };
        let is_knocked = mob.protection.is_knocked();
        let Some(hopper) = &mut mob.hopper else {
            return done;
        };

        hopper.turns_in = hopper.turns_in.saturating_sub(1);
        if let Some(prey) = prey {
            let [dx, dz] = [0, 2].map(|axis| prey.feet[axis] - mob.position[axis]);
            let there = (-dx).atan2(dz).to_degrees() as f32;
            hopper.heading = turned(mob.yaw, there, PREY_TURN);
        } else if hopper.turns_in == 0 && (in_fluid || mob.on_ground) {
            hopper.turns_in = TURN + self.random.next_int_bounded(TURN_MORE);
            hopper.heading = self.random.next_float() * 360.0 - 180.0;
        }
        mob.yaw = turned(mob.yaw, hopper.heading, FREE_TURN);
        mob.pitch = 0.0;
        mob.mind.look = Look::along(mob.yaw);

        let hunts = prey.is_some() && !hopper.is_tiny();
        let (push, hops) = if is_knocked {
            (0.0, false)
        } else {
            hopper.push(place, hunts, &mut self.random)
        };
        let (is_tiny, had_ground) = (hopper.is_tiny(), mob.on_ground);
        if hops {
            mob.velocity[1] = JUMP;
            let (name, high) = if is_tiny {
                ("minecraft:entity.slime.jump_small", 1.4)
            } else {
                ("minecraft:entity.slime.jump", 0.8)
            };
            done.sounds.push((name, wobble(&mut self.random) * high));
        }
        let (sin, cos) = f64::from(mob.yaw).to_radians().sin_cos();
        self.step_monster_physics(mob, [-sin * push, cos * push]);
        // What it keeps of its speed goes by where the hop began.
        if had_ground != mob.on_ground {
            for axis in [0, 2] {
                mob.velocity[axis] *= kept(had_ground) / kept(mob.on_ground);
            }
        }

        if let Some(hopper) = &mut mob.hopper {
            if mob.on_ground && !hopper.was_on_ground {
                let name = if is_tiny {
                    "minecraft:entity.slime.squish_small"
                } else {
                    "minecraft:entity.slime.squish"
                };
                done.sounds.push((name, wobble(&mut self.random) / 0.8));
            }
            hopper.was_on_ground = mob.on_ground;
        }
        if !is_tiny && mob.attack_cooldown == 0 {
            let reached = players.iter().filter(|(_, feet)| mob.reaches(*feet));
            done.hit = reached
                .filter(|(_, feet)| self.is_line_free(mob.eyes(), Prey::eyes_above(*feet)))
                .map(|(id, _)| *id)
                .collect();
            if !done.hit.is_empty() {
                mob.attack_cooldown = BLOW_EVERY;
            }
        }
        done
    }

    /// The smaller ones a dead slime falls apart into.
    pub(super) fn split_slime(&mut self, mob: &Monster) {
        let size = mob.hopper.as_ref().map_or(1, |hopper| hopper.size) / 2;
        if size == 0 {
            return;
        }
        let (half_width, _) = mob.bounds();
        for number in 0..2 + self.random.next_int_bounded(3) {
            let aside = |is_far: bool| if is_far { 0.5 } else { -0.5 } * half_width;
            let [x, y, z] = mob.position;
            let place = [
                x + aside(number % 2 == 1),
                y + 0.5,
                z + aside(number / 2 == 1),
            ];
            let mut uuid = [0; 16];
            if random_bytes(&mut uuid).is_err() {
                return;
            }
            let yaw = self.random.next_float() * 360.0 - 180.0;
            let name = mob.kind.entity_id_name();
            let mut small = SavedMob::new(name, uuid, place, yaw, f32::from(size).powi(2));
            small
                .other
                .insert(SIZE.to_owned(), Tag::Int(i32::from(size) - 1));
            for tag in PASSED_ON {
                if let Some(value) = mob.other.get(tag) {
                    small.other.insert(tag.to_owned(), value.clone());
                }
            }
            if let Some(id) = self.add_monster(mob.kind, small, None) {
                self.entity_work.note(id, mob.chunk());
            }
        }
    }
}

/// A pitch near 1.
fn wobble(random: &mut RandomSource) -> f32 {
    (random.next_float() - random.next_float()) * 0.2 + 1.0
}

#[cfg(test)]
mod tests;
