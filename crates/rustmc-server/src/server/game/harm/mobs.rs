//! What the world does to animals and monsters, and how they keep clear of it.
//!
//! Why: a cow that stands in lava unharmed looks broken, and mob farms are
//! built on falls, water and fire.
//!
//! Measured tick by tick on the official Java 26.3 server
//! (docs/provenance/harmful-blocks.md):
//! - Mobs take what players take, by the size of their own body. They burn at
//!   once in a fire, where a player has 20 ticks.
//! - Chickens take no fall damage, zombies and skeletons do not drown, and
//!   skeletons do not freeze.
//! - Whoever falls out of the world loses 4 health at once and every 10 ticks.
//! - In the sun zombies and skeletons catch fire with a chance of about 1 in 25
//!   per tick, for 160 ticks, which go on in the shade.
//!
//! Own choice: how mobs keep clear of danger when they flee or go straight at
//! something. They look half a block ahead; other ways are planned (`paths`).
//! Done: everything above.
//! TODO: burning animals that run to water, zombies that become drowned and
//! skeletons that become strays, helmets against the sun, and weaker sun in the
//! morning and evening.
//!
//! Sources: measurements on the official Java 26.3 server; its entity type tags
//! `fall_damage_immune`, `can_breathe_under_water` and `burn_in_daylight` and
//! its damage type tag `panic_environmental_causes`.

use super::super::Game;
use super::super::animals::physics::is_passable_block;
use super::super::block_sounds::Faller;
use super::super::falling::split_state;
use super::super::health::{VOID_DAMAGE, is_in_void};
use super::super::hunger::Difficulty;
use super::super::monsters::Monster;
use super::exposure::FIRE_BURN_TICKS;
use super::landing::{SAFE_DISTANCE, mob_fall};
use super::{
    Exposure, Hazard, Shape, Surroundings, cells, counted, fluid_in, is_pricked, short,
    surroundings,
};
use crate::server::game::fluids::FluidKind;
use crate::vanilla::feature::BlockTags;

/// Ticks after a hit in which only a larger one counts.
const PROTECTED_TICKS: u32 = 10;
/// Ticks in which a mob that was struck flies instead of walking.
const KNOCKED_TICKS: u32 = 6;
/// Ticks between two hurts of a poisoned mob, what one takes, and the health it leaves.
const POISON_EVERY: u32 = 25;
const POISON_DAMAGE: f32 = 1.0;
const POISON_LEAVES: f32 = 1.0;
/// What a wither rose does to a mob that is in it.
const WITHER_DAMAGE: f32 = 1.0;
/// What water does to a mob that cannot stand it.
const WET_DAMAGE: f32 = 1.0;
/// How bright it has to be before the sun sets an undead mob on fire, and the
/// chance per tick for each bit above.
const SUN_FROM: f32 = 0.4;
const SUN_CHANCE: f32 = 2.0 / 30.0;
/// How far ahead a mob looks where it is going.
const LOOK_AHEAD: f64 = 0.5;
/// Blocks a mob steps down without a thought.
pub(in crate::server::game) const EASY_DROP: i32 = 3;
/// The share of its health that a hunting mob keeps when it jumps down.
const HEALTH_KEPT: f32 = 1.0 / 3.0;

/// What a kind of mob can suffer from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frailty {
    pub falls: bool,
    /// How many blocks further than others it falls before that hurts.
    pub falls_further: f32,
    pub drowns: bool,
    pub freezes: bool,
    pub burns_in_sunlight: bool,
    /// Whether water and rain hurt it.
    pub hates_water: bool,
    /// Whether poison does.
    pub is_poisoned: bool,
    /// Whether berry bushes prick it.
    pub is_pricked: bool,
}

impl Default for Frailty {
    fn default() -> Self {
        Self {
            falls: true,
            falls_further: 0.0,
            drowns: true,
            freezes: true,
            burns_in_sunlight: false,
            hates_water: false,
            is_poisoned: true,
            is_pricked: true,
        }
    }
}

/// The damage types of falling blocks.
const ANVIL: &str = "minecraft:falling_anvil";
const STALACTITE: &str = "minecraft:falling_stalactite";
/// The damage type of a bottle that somebody threw.
const SPELL: &str = "minecraft:indirect_magic";

/// Who strikes, with what, and from where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Striker {
    /// The entity that is to blame.
    pub id: i32,
    /// The entity that hit: an arrow, or the striker.
    pub with: i32,
    pub from: [f64; 3],
    /// The `minecraft:damage_type`, by which clients choose what they show.
    pub kind: &'static str,
}

impl Striker {
    fn itself(id: i32, from: [f64; 3], kind: &'static str) -> Self {
        Self {
            id,
            with: id,
            from,
            kind,
        }
    }

    pub fn mob(id: i32, from: [f64; 3]) -> Self {
        Self::itself(id, from, "minecraft:mob_attack")
    }

    /// A goat, which does not mean it: others do not turn on it.
    pub fn goat(id: i32, from: [f64; 3]) -> Self {
        Self::itself(id, from, "minecraft:mob_attack_no_aggro")
    }

    pub fn player(id: i32, from: [f64; 3]) -> Self {
        Self::itself(id, from, "minecraft:player_attack")
    }

    /// Somebody who blew up at `from`.
    pub fn explosion(id: i32, from: [f64; 3]) -> Self {
        Self::itself(id, from, "minecraft:player_explosion")
    }

    /// Who shot the arrow `arrow`.
    pub fn archer(id: i32, arrow: i32, from: [f64; 3]) -> Self {
        Self {
            with: arrow,
            ..Self::itself(id, from, "minecraft:arrow")
        }
    }

    /// Who threw the bottle `bottle` of a harming potion, which broke at `from`.
    pub fn splasher(id: i32, bottle: i32, from: [f64; 3]) -> Self {
        Self {
            with: bottle,
            ..Self::itself(id, from, SPELL)
        }
    }

    /// The falling block `id`: an anvil, or a stalactite.
    pub fn falling(id: i32, from: [f64; 3], is_stalactite: bool) -> Self {
        let kind = if is_stalactite { STALACTITE } else { ANVIL };
        Self::itself(id, from, kind)
    }

    /// Whether it is no creature: helmets help against it, shields do not, and no animal
    /// runs from it (the damage type tags `damages_helmet`, `bypasses_shield` and
    /// `panic_causes`).
    pub fn is_block(&self) -> bool {
        matches!(self.kind, ANVIL | STALACTITE)
    }

    /// Whether armor does not help against it, but the skin of a witch does.
    pub fn is_magic(&self) -> bool {
        self.kind == SPELL
    }
}

/// Who or what hurts a mob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    Creature(Striker),
    World(Hazard),
}

impl Hazard {
    /// Whether it makes an animal run (`panic_environmental_causes`, and what
    /// somebody throws from `panic_causes`).
    pub fn scares(self) -> bool {
        matches!(
            self,
            Self::Cactus
                | Self::Freeze
                | Self::HotFloor
                | Self::Fire
                | Self::Lava
                | Self::Burning
                | Self::Lightning
                | Self::Spell
        )
    }

    /// Whether it hits before the tick's protection wears off. The official
    /// server looks at these before a mob moves, and at the rest after.
    fn is_early(self) -> bool {
        matches!(self, Self::Burning | Self::Wall | Self::Drown)
    }
}

/// How long the last hit of a mob still counts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Protection {
    ticks: u32,
    last: f32,
    knocked: u32,
}

impl Protection {
    /// One tick goes by.
    pub fn tick(&mut self) {
        if self.ticks == 0 {
            self.last = 0.0;
        }
        self.ticks = self.ticks.saturating_sub(1);
        self.knocked = self.knocked.saturating_sub(1);
    }

    /// Whether a blow of any size counts in full.
    pub fn is_over(&self) -> bool {
        self.ticks == 0
    }

    /// Whether a blow of `amount` counts at all.
    pub fn lets_through(&self, amount: f32) -> bool {
        self.counts(amount, self.ticks).is_some()
    }

    /// The part of a hit of `amount` that counts while `protected` ticks remain. One that
    /// takes no health, like a fist on the shell of an armadillo, still scares.
    fn counts(&self, amount: f32, protected: u32) -> Option<f32> {
        let is_harmless = protected == 0 && amount == 0.0;
        is_harmless
            .then_some(0.0)
            .or_else(|| counted(amount, protected, self.last))
    }

    /// Whether the mob still flies from a blow.
    pub fn is_knocked(&self) -> bool {
        self.knocked > 0
    }

    /// Takes a hit of `amount`: the part of it that counts, and whether it is a
    /// new one that others see and hear.
    pub fn take(&mut self, amount: f32, source: &Source) -> Option<(f32, bool)> {
        let early = matches!(source, Source::World(hazard) if hazard.is_early());
        let protected = if early && self.last > 0.0 {
            self.ticks.max(1)
        } else {
            self.ticks
        };
        let above = self.counts(amount, protected)?;
        self.last = amount;
        let fresh = protected == 0;
        if fresh {
            // An early hit has this tick still to run.
            self.ticks = PROTECTED_TICKS - u32::from(early);
            if matches!(source, Source::Creature(_)) {
                self.knocked = KNOCKED_TICKS;
            }
        }
        Some((above, fresh))
    }
}

/// A living mob as the world finds it.
#[derive(Debug, Clone, Copy)]
pub struct MobBody {
    pub position: [f64; 3],
    pub shape: Shape,
    pub on_ground: bool,
    pub frailty: Frailty,
    pub exposure: Exposure,
    pub health: f32,
}

/// How deep a mob with `health` of `full` goes down after its prey.
pub(in crate::server::game) fn drop_dared(health: f32, full: f32) -> i32 {
    EASY_DROP + (health - full * HEALTH_KEPT).max(0.0) as i32
}

/// Whether a block hurts who is in it.
fn is_harmful(state: &str, tags: &BlockTags) -> bool {
    let (base, properties) = split_state(state);
    match short(state) {
        "fire" | "soul_fire" | "cactus" | "powder_snow" | "sweet_berry_bush" | "wither_rose" => {
            true
        }
        _ if tags.contains("minecraft:campfires", base) => {
            !properties.split(',').any(|pair| pair == "lit=false")
        }
        _ => matches!(fluid_in(state), Some((FluidKind::Lava, _))),
    }
}

/// Whether a mob that walks from `position` along `way` comes into something
/// that hurts it, or falls more than `deepest` blocks.
fn leads_to_harm<'a>(
    position: [f64; 3],
    way: [f64; 2],
    shape: Shape,
    deepest: i32,
    tags: &BlockTags,
    state_at: impl Fn(i32, i32, i32) -> Option<&'a str>,
) -> bool {
    let speed = way[0].hypot(way[1]);
    if speed < f64::EPSILON {
        return false;
    }
    let [x, y, z] = position;
    let after = |distance: f64| (x + way[0] / speed * distance, z + way[1] / speed * distance);
    let around = |(x, z): (f64, f64)| {
        (
            cells(x - shape.half_width, x + shape.half_width),
            cells(z - shape.half_width, z + shape.half_width),
        )
    };
    // What it already touches does not keep it from leaving.
    let (here_x, here_z) = around((x, z));
    let harmful = |x, y, z| state_at(x, y, z).is_some_and(|state| is_harmful(state, tags));
    // The next step as well: on a slant the look ahead may skip a corner.
    let touches = [speed, LOOK_AHEAD].into_iter().any(|distance| {
        let (there_x, there_z) = around(after(distance));
        there_x.into_iter().any(|cx| {
            there_z.clone().any(|cz| {
                !(here_x.contains(&cx) && here_z.contains(&cz))
                    && cells(y, y + shape.height).any(|cy| harmful(cx, cy, cz))
            })
        })
    });
    if touches {
        return true;
    }

    let (ahead_x, ahead_z) = after(LOOK_AHEAD);
    let (cx, cz) = (ahead_x.floor() as i32, ahead_z.floor() as i32);
    if (cx, cz) == (x.floor() as i32, z.floor() as i32) {
        return false;
    }
    let feet = y.floor() as i32;
    for cy in (feet - deepest - 1..=feet).rev() {
        let Some(state) = state_at(cx, cy, cz) else {
            // Below the world, or where no chunk is loaded.
            return false;
        };
        if is_harmful(state, tags) || short(state) == "magma_block" {
            return true;
        }
        if fluid_in(state).is_some() || !is_passable_block(state) {
            return false;
        }
    }
    true
}

/// The chance per tick that the sun sets an undead mob on fire under a sky of
/// this light. Brightness falls faster than light does.
pub(in crate::server::game) fn sun_chance(light: u8) -> f32 {
    let light = f32::from(light) / 15.0;
    let brightness = light / (4.0 - 3.0 * light);
    (brightness - SUN_FROM) * SUN_CHANCE
}

impl Game {
    /// Whether a mob should not go on along `way`.
    pub(in crate::server::game) fn is_risky_way(
        &self,
        position: [f64; 3],
        way: [f64; 2],
        shape: Shape,
        deepest: i32,
    ) -> bool {
        leads_to_harm(
            position,
            way,
            shape,
            deepest,
            &self.block_tags,
            |x, y, z| self.state_name_at((x, y, z)),
        )
    }

    fn mob_body(&self, id: i32) -> Option<MobBody> {
        self.animals
            .get(&id)
            .filter(|animal| animal.is_alive())
            .map(|animal| animal.body())
            .or_else(|| {
                let monster = self.monsters.get(&id)?;
                monster.is_alive().then(|| monster.body())
            })
    }

    fn faller_of(&self, id: i32) -> Faller {
        let monster = self.monsters.get(&id);
        monster.map_or(Faller::Animal, Monster::sounds_like)
    }

    /// Hurts the mobs that moved this tick, given with the place each came
    /// from, for what they touch and how they fell.
    pub(in crate::server::game) fn harm_mobs(&mut self, moved: &[(i32, [f64; 3])]) {
        for &(id, from) in moved {
            let Some(body) = self.mob_body(id) else {
                continue;
            };
            let MobBody {
                position, shape, ..
            } = body;
            let state_at = |x, y, z| self.state_name_at((x, y, z));
            let around = surroundings(position, shape, false, &self.block_tags, state_at);
            let mut at = body.frailty.spared(around);
            at.in_rain = self.rains_on(position, shape.height);
            at.bush &= is_pricked(from, position);
            let mut exposure = body.exposure;
            let landing = mob_fall(
                &mut exposure,
                (from, position),
                body.on_ground,
                shape,
                &self.block_tags,
                state_at,
            );
            if let Some(landing) = &landing {
                let room = 4.0 * shape.half_width * shape.half_width * shape.height;
                self.trample(position, landing.distance, Some(room));
                let safe = SAFE_DISTANCE + f64::from(body.frailty.falls_further);
                self.raise_dust(position, landing.before, safe);
            }
            let fall = landing
                .and_then(|landing| landing.hit)
                .filter(|_| body.frailty.falls)
                .map(|(amount, hazard)| (amount - body.frailty.falls_further, hazard))
                .filter(|(amount, _)| *amount > 0.0);
            if let Some((damage, _)) = fall {
                self.play_landing(self.faller_of(id), position, damage);
            }
            if at.in_lava {
                exposure.slow_fall(position[1]);
            }
            let mut harmed = exposure.tick_harm(&at, 0, false);
            harmed.hits.extend(fall);
            if is_in_void(position[1]) {
                harmed.hits.push((VOID_DAMAGE, Hazard::Void));
            }
            if body.frailty.hates_water && (at.in_water || at.in_rain) {
                harmed.hits.push((WET_DAMAGE, Hazard::Drown));
            }
            if at.rose && self.difficulty != Difficulty::Peaceful {
                harmed.hits.push((WITHER_DAMAGE, Hazard::Wither));
            }
            harmed.hits.extend(exposure.tick_poison(body.health));
            let warm = !body.frailty.freezes;
            harmed
                .hits
                .extend(exposure.tick_freezing(&at, warm, self.tick));
            if body.frailty.burns_in_sunlight
                && !at.in_water
                && !at.in_rain
                && at.powder_snow.is_none()
                && self.random.next_float() < sun_chance(self.sky_light())
                && self.is_in_sunlight(position)
            {
                exposure.set_alight();
            }
            self.set_mob_exposure(id, exposure);

            if harmed.melted
                && let Some(column) = at.powder_snow
            {
                self.melt_snow(position, shape.height, column);
            }
            if harmed.extinguished {
                self.play_extinguished(position);
            }
            for (amount, hazard) in harmed.hits {
                if hazard == Hazard::Drown {
                    self.show_drowning(id);
                }
                let source = Source::World(hazard);
                let hurt = if self.animals.contains_key(&id) {
                    self.hurt_animal(id, amount, source)
                } else {
                    self.hurt_monster(id, amount, source)
                };
                if hurt.is_some() && hazard == Hazard::Lava {
                    self.play_scorched(position);
                }
            }
            self.tick_turning(id, around.eyes_in_water, around.powder_snow.is_some());
        }
    }

    /// Poisons a mob for `ticks`, unless it is for longer already or cannot be.
    pub(in crate::server::game) fn poison_mob(&mut self, id: i32, ticks: u32) {
        let body = self.mob_body(id).filter(|body| body.frailty.is_poisoned);
        if let Some(MobBody { mut exposure, .. }) = body {
            exposure.poisoned = exposure.poisoned.max(ticks);
            self.set_mob_exposure(id, exposure);
        }
    }

    /// Keeps the new clocks of a mob; those who see it are told of what shows.
    fn set_mob_exposure(&mut self, id: i32, exposure: Exposure) {
        let (kept, shown, meta_dirty) = if let Some(animal) = self.animals.get_mut(&id) {
            (&mut animal.exposure, &animal.shown, &mut animal.meta_dirty)
        } else if let Some(monster) = self.monsters.get_mut(&id) {
            (
                &mut monster.exposure,
                &monster.shown,
                &mut monster.meta_dirty,
            )
        } else {
            return;
        };
        *meta_dirty |= exposure.looks_different(shown);
        *kept = exposure;
    }
}

impl Frailty {
    /// What of its surroundings can hurt such a mob.
    fn spared(self, mut at: Surroundings) -> Surroundings {
        at.eyes_in_water &= self.drowns;
        at.bush &= self.is_pricked;
        at
    }
}

impl Exposure {
    /// One tick of poison for a mob with so much `health`.
    fn tick_poison(&mut self, health: f32) -> Option<(f32, Hazard)> {
        let hurts = self.poisoned > 0 && self.poisoned.is_multiple_of(POISON_EVERY);
        self.poisoned = self.poisoned.saturating_sub(1);
        (hurts && health > POISON_LEAVES).then_some((POISON_DAMAGE, Hazard::Magic))
    }

    /// The sun sets a mob on fire.
    fn set_alight(&mut self) {
        self.fire = self.fire.max(FIRE_BURN_TICKS);
    }
}

#[cfg(test)]
mod tests;
