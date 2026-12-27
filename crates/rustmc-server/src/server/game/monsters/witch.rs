//! Witches: which bottle they throw at whom, and what they drink themselves.
//!
//! Why: a witch is dangerous because she slows, poisons and weakens before she
//! harms, and because she heals herself while one comes nearer.
//! Done: both choices, the way a bottle leaves her hand, drinking, during which she
//! stands still, what the potions do to her, and that magic hurts her little.
//! TODO: raids; swirls around one that drank; her effects in the world's files.
//!
//! Sources: 200 first throws in 27 situations, and witches that were hurt, burned and
//! drowned, on the official Java 26.3 server (docs/provenance/witches.md).

use super::Monster;
use super::hunt::Prey;
use super::kinds::MonsterKind;
use crate::server::game::Game;
use crate::server::game::bottles::Thrower;
use crate::server::game::combat::SoundSource;
use crate::server::game::effects::EffectKind;
use crate::server::game::harm::Hazard;
use crate::server::game::potions::Potion;
use crate::server::game::reach::eye_position;
use crate::vanilla::random::RandomSource;

/// Ticks between two throws, and from finding a player to the first.
const THROWS_EVERY: u32 = 60;
/// She comes no nearer than this once she saw the player for so many ticks.
const RANGE: f64 = 10.0;
const SEEN_TICKS: u32 = 5;
/// From this far on she slows a player first.
const FAR: f64 = 8.0;
/// Healthier players are poisoned.
const HEALTHY: f32 = 8.0;
/// Players this near are weakened, in this share of cases.
const NEAR: f64 = 3.0;
const WEAKENS: f32 = 0.25;
/// How fast a bottle leaves her hand, how far off it may go, and how much higher she
/// aims for each block of distance.
const SPEED: f64 = 0.75;
/// How fast one leaves it towards players nearer than this.
const LOBBED: f64 = 0.45;
const LOBS_WITHIN: f64 = 2.0;
const STRAY: f64 = 0.017_227_5 * 8.0;
const RISE_PER_BLOCK: f64 = 0.2;
/// She aims this far below the eyes, and throws from this far below her own.
const BELOW_EYES: f64 = 1.1;
const HAND_BELOW_EYES: f64 = 0.1;
/// Ticks she takes to empty a bottle.
const DRINKS: u32 = 33;
/// How likely she reaches for a bottle in a tick: against water and fire, against
/// wounds, and to run after somebody farther away than the last.
const PROTECTS: f32 = 0.15;
const HEALS: f32 = 0.05;
const HURRIES: f32 = 0.5;
const HURRIES_BEYOND: f64 = 11.0;
const HEALING: f32 = 4.0;
/// What swiftness adds to her speed.
const SWIFTER: f64 = 1.2;
/// The share of magic that hurts her.
const MAGIC_SHARE: f32 = 0.15;

/// What only a witch has.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Witch {
    /// What she drinks, and for how many more ticks.
    drinks: Option<(Potion, u32)>,
    /// Whether those who see her were not told of that yet.
    pub changed: bool,
    stands_fire: u32,
    breathes: u32,
    is_swift: u32,
    throws_in: u32,
}

impl Witch {
    pub fn of(kind: MonsterKind) -> Option<Self> {
        (kind == MonsterKind::Witch).then(Self::default)
    }

    pub fn drinks(&self) -> Option<Potion> {
        self.drinks.map(|(potion, _)| potion)
    }

    pub fn breathes_under_water(&self) -> bool {
        self.breathes > 0
    }

    /// Her speed as a part of what it usually is.
    pub fn haste(&self) -> f64 {
        if self.drinks.is_some() {
            0.0
        } else if self.is_swift > 0 {
            SWIFTER
        } else {
            1.0
        }
    }

    /// What is left for her of `damage` by the world.
    pub fn resists(&self, damage: f32, hazard: Hazard) -> f32 {
        match hazard {
            Hazard::Magic | Hazard::Spell => damage * MAGIC_SHARE,
            _ if hazard.is_fire() && self.stands_fire > 0 => 0.0,
            _ => damage,
        }
    }
}

/// How a player is that a witch throws a bottle at.
#[derive(Debug, Clone, Copy)]
struct Target {
    away: f64,
    health: f32,
    is_slow: bool,
    is_poisoned: bool,
    is_weak: bool,
}

impl Target {
    /// The bottle for them.
    fn bottle(&self, random: &mut RandomSource) -> Potion {
        if self.away >= FAR && !self.is_slow {
            Potion::Slowness
        } else if self.health >= HEALTHY && !self.is_poisoned {
            Potion::Poison
        } else if self.away <= NEAR && !self.is_weak && random.next_float() < WEAKENS {
            Potion::Weakness
        } else {
            Potion::Harming
        }
    }
}

/// How a bottle leaves her hand towards a place `way` from her feet.
fn thrown([x, y, z]: [f64; 3], random: &mut RandomSource) -> [f64; 3] {
    let way = [x, y + x.hypot(z) * RISE_PER_BLOCK, z];
    let speed = if x.hypot(z) < LOBS_WITHIN {
        LOBBED
    } else {
        SPEED
    };
    let length = way.iter().map(|part| part * part).sum::<f64>().sqrt();
    way.map(|part| {
        let stray = STRAY * (random.next_double() - random.next_double());
        (part / length.max(f64::EPSILON) + stray) * speed
    })
}

impl Game {
    /// Lets a witch drink, or reach for a bottle that helps her.
    pub(super) fn sip(&mut self, mob: &mut Monster) {
        let is_under_water = self.is_water_at(mob.eyes());
        let is_burning = mob.exposure.is_burning();
        let is_hurt = mob.health < mob.max_health();
        let place = mob.position;
        let target = mob.hunt.target.and_then(|id| self.players.get(&id));
        let is_far = target
            .is_some_and(|player| Prey::of(0, player.position, place).distance > HURRIES_BEYOND);
        let Some(witch) = &mut mob.witch else {
            return;
        };
        for left in [
            &mut witch.stands_fire,
            &mut witch.breathes,
            &mut witch.is_swift,
        ] {
            *left = left.saturating_sub(1);
        }
        if let Some((potion, left)) = &mut witch.drinks {
            *left -= 1;
            if *left > 0 {
                return;
            }
            let potion = *potion;
            witch.drinks = None;
            for &(effect, _, ticks) in potion.effects() {
                match effect {
                    EffectKind::FireResistance => witch.stands_fire = ticks,
                    EffectKind::WaterBreathing => witch.breathes = ticks,
                    EffectKind::Speed => witch.is_swift = ticks,
                    _ => {}
                }
            }
            witch.changed = true;
            mob.meta_dirty = true;
            if potion == Potion::Healing {
                mob.health = (mob.health + HEALING).min(mob.max_health());
            }
            return;
        }
        let mut happens = |chance: f32| self.random.next_float() < chance;
        let potion = if is_under_water && witch.breathes == 0 && happens(PROTECTS) {
            Potion::WaterBreathing
        } else if is_burning && witch.stands_fire == 0 && happens(PROTECTS) {
            Potion::FireResistance
        } else if is_hurt && happens(HEALS) {
            Potion::Healing
        } else if is_far && witch.is_swift == 0 && happens(HURRIES) {
            Potion::Swiftness
        } else {
            return;
        };
        witch.drinks = Some((potion, DRINKS));
        witch.changed = true;
        mob.meta_dirty = true;
        self.play_witch_sound(place, "minecraft:entity.witch.drink");
    }

    /// Lets a witch throw at `prey` when it is time. Returns whether she comes nearer.
    pub(super) fn throw_at(&mut self, mob: &mut Monster, prey: &Prey) -> bool {
        let comes = prey.distance > RANGE || !mob.hunt.has_seen_for(SEEN_TICKS);
        let is_new = mob.hunt.is_new();
        let (sees, eyes) = (mob.hunt.sees, mob.eyes());
        let feet = mob.position;
        let Some(witch) = &mut mob.witch else {
            return comes;
        };
        if is_new {
            witch.throws_in = THROWS_EVERY;
        }
        witch.throws_in = witch.throws_in.saturating_sub(1);
        if witch.throws_in > 0 {
            return comes;
        }
        witch.throws_in = THROWS_EVERY;
        if !sees || witch.drinks.is_some() {
            return comes;
        }
        let Some(player) = prey.player().and_then(|id| self.players.get(&id)) else {
            return comes;
        };
        let aim = eye_position(player.position, player.sneaking)[1] - BELOW_EYES;
        let [dx, dz] = [0, 2].map(|axis| player.position[axis] - feet[axis]);
        let target = Target {
            away: dx.hypot(dz),
            health: player.health.health,
            is_slow: player.effects.has(EffectKind::Slowness),
            is_poisoned: player.effects.has(EffectKind::Poison),
            is_weak: player.effects.has(EffectKind::Weakness),
        };
        let potion = target.bottle(&mut self.random);
        let velocity = thrown([dx, aim - feet[1], dz], &mut self.random);
        let thrower = Thrower {
            entity_id: mob.entity_id,
            who: mob.beast(),
        };
        let hand = [eyes[0], eyes[1] - HAND_BELOW_EYES, eyes[2]];
        self.play_witch_sound(feet, "minecraft:entity.witch.throw");
        self.throw_bottle(potion, thrower, hand, velocity);
        comes
    }

    fn play_witch_sound(&mut self, at: [f64; 3], sound: &str) {
        let pitch = 0.8 + self.random.next_float() * 0.4;
        self.play_sound(SoundSource::Hostile, at, sound, 1.0, pitch);
    }
}

#[cfg(test)]
mod tests;
