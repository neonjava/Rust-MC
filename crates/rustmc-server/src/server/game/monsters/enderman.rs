//! Endermen: whom they notice, how they stand still under a gaze, and teleports.
//!
//! Why: an enderman leaves players alone until one looks it in the face, and none of
//! the ways to fight or avoid one works without its teleports.
//! Done: gazes with the official angle, distance and pumpkin, anger, freezing,
//! teleports from harm, water, projectiles and daylight, and after a target.
//! What they carry: `carrying`.
//! TODO: anger that lasts over a restart (`anger_end_time`).
//!
//! Sources: stares, chases, hits, rain and daylight on the official Java 26.3
//! server (docs/provenance/endermen.md).

use std::collections::BTreeMap;

use super::carrying::Load;
use super::hunt::{Prey, SIGHT_EVERY};
use super::kinds::{Family, MonsterKind};
use super::{Monster, PROVOKED_TICKS};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::arrows::bow::look;
use crate::server::game::harm::mobs::sun_chance;
use crate::server::game::movement::room::Room;
use crate::server::game::reach::eye_position;
use crate::server::world::column::MAX_Y;
use crate::server::world::view::chunk_of;
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;
use crate::world::inventory::HEAD_SLOT;
use crate::worldgen::MIN_Y;

/// The entity event that lets clients show where it went.
const ENTITY_EVENT_TELEPORT: u8 = 46;
/// It does not notice a gaze from farther away.
const NOTICES_WITHIN: f64 = 64.0;
/// How far a gaze may miss its eyes: this over the distance, off the cosine of the
/// angle.
const GAZE: f64 = 0.025;
/// What a player can wear to look at one: the item tag `gaze_disguise_equipment`.
const DISGUISE: &str = "minecraft:carved_pumpkin";
/// Ticks it bears a gaze after the first.
const PATIENCE: u32 = 3;
/// It stands still under the gaze of its target within this distance, and goes away
/// if that is as near as the second.
const FROZEN_WITHIN: f64 = 16.0;
const TOO_NEAR: f64 = 4.0;
/// Ticks for which its target is farther than that before it teleports there.
const FAR_TICKS: u32 = 30;
/// How far a teleport goes at most along each axis.
const REACH: f64 = 32.0;
/// How far one towards a target goes, and how exact it is.
const STRIDE: f64 = 16.0;
const SPREAD: f64 = 8.0;
/// How often it tries to get out of the way of a projectile.
const DODGES: u32 = 64;
/// In one of this many cases harm does not make it teleport.
const STAYS_SELDOM: u32 = 10;
/// Ticks for which daylight does not drive away one that is new or found a target.
const DAY_PATIENCE: u32 = 600;

/// What only an enderman has.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Ender {
    /// Who looks at it, and how much longer it bears that.
    gazer: Option<(ConnectionId, u32)>,
    /// Whether it shakes and screams, and whether those who see it were told.
    pub is_angry: bool,
    pub is_stared_at: bool,
    pub changed: bool,
    /// Whether it stands still because its target looks at it.
    is_frozen: bool,
    /// How long its target has been far away.
    far_ticks: u32,
    age: u32,
    /// The age from which daylight can drive it away.
    minds_day_from: u32,
    /// Whether harm makes it teleport in its next tick.
    is_startled: bool,
    pub load: Option<Load>,
}

impl Ender {
    pub fn of(kind: MonsterKind) -> Option<Self> {
        (kind.family() == Family::Enderman).then(|| Self {
            minds_day_from: DAY_PATIENCE,
            ..Self::default()
        })
    }

    fn show(&mut self, is_stared_at: bool, is_angry: bool) -> bool {
        let is_news = (self.is_stared_at, self.is_angry) != (is_stared_at, is_angry);
        (self.is_stared_at, self.is_angry) = (is_stared_at, is_angry);
        self.changed |= is_news;
        is_news
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        if let Some(load) = &self.load {
            load.write(tags);
        }
    }
}

impl Monster {
    /// Lets an enderman that fights another mob show it. Its next target shows after that.
    pub(super) fn looks_angry(&mut self) {
        if let Some(ender) = &mut self.ender {
            self.meta_dirty |= ender.show(ender.is_stared_at, true);
        }
    }

    /// Whether it stands still under the gaze of its target.
    pub(super) fn is_frozen(&self) -> bool {
        self.ender.as_ref().is_some_and(|ender| ender.is_frozen)
    }

    /// Whether harm by the world makes it teleport in its next tick.
    pub(super) fn startle(&mut self, random: &mut RandomSource) {
        if let Some(ender) = &mut self.ender {
            ender.is_startled |= random.next_int_bounded(STAYS_SELDOM) != 0;
        }
    }
}

/// Whether eyes at `eyes` that look along `along`, a way of length 1, look at `at`.
fn gazes_at(eyes: [f64; 3], along: [f64; 3], at: [f64; 3]) -> bool {
    let there: [f64; 3] = std::array::from_fn(|axis| at[axis] - eyes[axis]);
    let away = there.iter().map(|part| part * part).sum::<f64>().sqrt();
    let straight = (0..3).map(|axis| along[axis] * there[axis]).sum::<f64>();
    straight > away - GAZE
}

impl Game {
    /// Whether a player looks an enderman with its `eyes` there in the face.
    fn gazes(&mut self, id: ConnectionId, eyes: [f64; 3]) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let from = eye_position(player.position, player.sneaking);
        let head = player.inventory.get_slot(HEAD_SLOT);
        let is_disguised = head.is_some_and(|worn| worn.item() == DISGUISE);
        !is_disguised
            && gazes_at(from, look(player.yaw, player.pitch), eyes)
            && self.is_line_free(eyes, from)
    }

    /// Whom an enderman hunts, among the `players` that can be hurt, and what else it
    /// does about them.
    pub(super) fn mood_of(
        &mut self,
        mob: &mut Monster,
        players: &[(ConnectionId, [f64; 3])],
    ) -> Option<Prey> {
        let eyes = mob.eyes();
        let place = mob.position;
        let seen = |(id, feet): &(ConnectionId, [f64; 3])| {
            Some(Prey::of(*id, *feet, place)).filter(|prey| prey.distance <= NOTICES_WITHIN)
        };
        let find = |id: ConnectionId| players.iter().find(|(other, _)| *other == id);
        let near = |id: ConnectionId| find(id).and_then(seen);
        let had_target = mob.hunt.target.is_some();
        // However far its target goes, it comes after them.
        let kept = mob.hunt.target.and_then(find);
        let mut prey = kept.map(|(id, feet)| Prey::of(*id, *feet, place));
        let was_hit = mob.provoked_ticks == PROVOKED_TICKS - 1;
        if prey.is_none() && was_hit {
            let all = players.iter().filter_map(seen);
            prey = all.min_by(|a, b| a.distance.total_cmp(&b.distance));
        }
        let gazer = mob.ender.as_ref().and_then(|ender| ender.gazer);
        let mut next_gazer = None;
        if prey.is_none() {
            // The one who began goes on, or else the nearest who looks at it.
            let gazer = gazer.filter(|(id, _)| near(*id).is_some() && self.gazes(*id, eyes));
            next_gazer = match gazer {
                Some((id, 0)) => {
                    prey = near(id);
                    None
                }
                Some((id, patience)) => Some((id, patience - 1)),
                None => {
                    let mut all: Vec<_> = players.iter().filter_map(seen).collect();
                    all.sort_unstable_by(|a, b| a.distance.total_cmp(&b.distance));
                    let first = all.into_iter().filter_map(|prey| prey.player());
                    let first = first.into_iter().find(|id| self.gazes(*id, eyes));
                    first.map(|id| (id, PATIENCE))
                }
            };
        }
        let is_gazed_at = prey.as_ref().and_then(Prey::player);
        let is_gazed_at = is_gazed_at.is_some_and(|id| self.gazes(id, eyes));
        let turn = self.tick.wrapping_add(mob.entity_id as u64);
        let looks = prey
            .as_ref()
            .filter(|_| turn.is_multiple_of(SIGHT_EVERY))
            .map(|prey| self.is_line_free(eyes, prey.eyes()));

        let Some(ender) = &mut mob.ender else {
            return None;
        };
        ender.age = ender.age.saturating_add(1);
        ender.gazer = next_gazer;
        if prey.is_some() != had_target {
            let from = if prey.is_some() { ender.age } else { 0 };
            ender.minds_day_from = from + DAY_PATIENCE;
            ender.far_ticks = 0;
            mob.hunt.start(prey.as_ref().and_then(Prey::player));
        }
        mob.hunt.follow(looks);
        let is_stared_at = next_gazer.is_some() || (prey.is_some() && ender.is_stared_at);
        mob.meta_dirty |= ender.show(is_stared_at, prey.is_some());

        ender.is_frozen = false;
        if let Some(prey) = &prey {
            if is_gazed_at {
                ender.far_ticks = 0;
                ender.is_frozen = prey.distance <= FROZEN_WITHIN;
                if prey.distance < TOO_NEAR {
                    self.teleport_away(mob);
                }
            } else if prey.distance > FROZEN_WITHIN {
                ender.far_ticks += 1;
                if ender.far_ticks >= FAR_TICKS
                    && self.teleport_towards(mob, prey.eyes())
                    && let Some(ender) = &mut mob.ender
                {
                    ender.far_ticks = 0;
                }
            }
        }
        prey
    }

    /// Lets an enderman flee from daylight and from what hurt it. In
    /// daylight it gives up its target.
    pub(super) fn flee_enderman(&mut self, mob: &mut Monster) {
        let Some(ender) = &mut mob.ender else {
            return;
        };
        let is_startled = std::mem::take(&mut ender.is_startled);
        let minds_day = ender.age >= ender.minds_day_from;
        if is_startled {
            self.teleport_away(mob);
        } else if minds_day
            && self.random.next_float() < sun_chance(self.sky_light())
            && self.is_under_sky(mob.position.map(|part| part.floor() as i32).into())
        {
            mob.hunt.start(None);
            self.teleport_away(mob);
        }
    }

    pub(in crate::server::game) fn is_enderman(&self, id: i32) -> bool {
        self.monsters
            .get(&id)
            .is_some_and(|mob| mob.ender.is_some())
    }

    /// Lets the enderman `id` get out of the way of a projectile, which never hurts
    /// one. Returns whether it got away, or `None` if this is no enderman.
    pub(in crate::server::game) fn dodges(&mut self, id: i32) -> Option<bool> {
        let is_one = |mob: &Monster| mob.ender.is_some() && mob.is_alive();
        if !self.monsters.get(&id).is_some_and(is_one) {
            return None;
        }
        let mut mob = self.monsters.remove(&id)?;
        let is_away = (0..DODGES).any(|_| self.teleport_away(&mut mob));
        self.monsters.insert(id, mob);
        Some(is_away)
    }

    /// One try to teleport somewhere around.
    fn teleport_away(&mut self, mob: &mut Monster) -> bool {
        let mut part = || (self.random.next_double() - 0.5) * 2.0 * REACH;
        let by = [part(), part().floor(), part()];
        self.teleport(
            mob,
            std::array::from_fn(|axis| mob.position[axis] + by[axis]),
        )
    }

    /// One try to teleport on the way to `target`.
    fn teleport_towards(&mut self, mob: &mut Monster, target: [f64; 3]) -> bool {
        let [x, y, z] = mob.position;
        let middle = [x, y + mob.bounds().1 / 2.0, z];
        let way: [f64; 3] = std::array::from_fn(|axis| target[axis] - middle[axis]);
        let away = way.iter().map(|part| part * part).sum::<f64>().sqrt();
        if away < f64::EPSILON {
            return false;
        }
        let mut near = |spread: f64| (self.random.next_double() - 0.5) * spread;
        let by = [near(SPREAD), near(2.0 * SPREAD).floor(), near(SPREAD)];
        let goal =
            std::array::from_fn(|axis| mob.position[axis] + by[axis] + way[axis] / away * STRIDE);
        self.teleport(mob, goal)
    }

    /// Where a body of this half width and height stands that teleports to `goal`: on the
    /// ground there or below, if there is room and it stays dry.
    pub(in crate::server::game) fn landing(
        &mut self,
        [x, y, z]: [f64; 3],
        (half_width, height): (f64, f64),
    ) -> Option<[f64; 3]> {
        let (cell_x, cell_z) = (x.floor() as i32, z.floor() as i32);
        let y = y.clamp(f64::from(MIN_Y), f64::from(MAX_Y - 1));
        let top = y.floor() as i32;
        let is_ground = |game: &Self, y: i32| {
            let is_wet = game.fluid_at((cell_x, y, cell_z)).is_some();
            is_wet || game.is_monster_solid(cell_x, y, cell_z)
        };
        // From inside a block it goes nowhere.
        let ground = (MIN_Y..top).rev().find(|y| is_ground(self, *y));
        let ground = ground.filter(|_| !is_ground(self, top))?;
        let place = [x, f64::from(ground + 1) + y - y.floor(), z];
        let room = Room::of_body(place, half_width, height);
        let is_wet = |y: i32| self.fluid_at((cell_x, y, cell_z)).is_some();
        if !self.store.is_loaded(chunk_of(x, z))
            || (ground..=ground + height.ceil() as i32).any(is_wet)
            || self.has_block_in(&room)
        {
            return None;
        }
        Some(place)
    }

    /// Puts an enderman on the ground at or below `goal`, if it has room there and
    /// stays dry. Those who were near hear it, and those who are there.
    fn teleport(&mut self, mob: &mut Monster, goal: [f64; 3]) -> bool {
        let Some(place) = self.landing(goal, mob.bounds()) else {
            return false;
        };
        let from = std::mem::replace(&mut mob.position, place);
        mob.velocity = [0.0; 3];
        mob.on_ground = true;
        mob.route = None;
        mob.wander_target = None;
        mob.mind.jolted = true;
        mob.exposure.forget_fall();
        self.entity_work.note_crossing(
            mob.entity_id,
            chunk_of(from[0], from[2]),
            chunk_of(place[0], place[2]),
        );
        self.broadcast_monster_event(mob.entity_id, ENTITY_EVENT_TELEPORT);
        for at in [from, place] {
            self.play_monster_sound(at, "minecraft:entity.enderman.teleport", 1.0, 1.0);
        }
        true
    }
}

#[cfg(test)]
mod tests;
