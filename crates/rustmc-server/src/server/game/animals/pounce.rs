//! How foxes hunt: up to a rabbit or a chicken, crouching, and a leap from above.
//!
//! Why: the pounce is what foxes are known for, and it carries them over fences.
//! Done: finding prey in sight, the run, the crouch, the leap, and bites; a small leap at
//! prey that is near.
//! TODO: fish and young turtles, and the head that gets stuck in snow.
//!
//! Sources: foxes 4, 6, 7 and 11 blocks from a chicken or a rabbit on the official 26.3
//! server, some of them near a stranger, tick by tick (docs/provenance/foxes.md).

use super::foxes::Fox;
use super::pets::{Errand, distance};
use super::species::Doing;
use super::{Animal, AnimalKind};
use crate::server::game::Game;
use crate::server::game::harm::Striker;
use crate::server::game::mobs::{Foe, FoeBody, LEAP_UP};

/// In one of how many ticks it looks for prey, how far, and at how many of them.
const LOOKS_SELDOM: u32 = 10;
pub(super) const SEES: f64 = 32.0;
const SIGHT_LINES: usize = 4;
/// It stalks prey that is further away than this, up to this.
const STALKS_FROM: f64 = 6.0;
/// Ticks it crouches before it leaps, after the first.
const CROUCHES: u32 = 25;
/// How it leaps, in blocks a tick: up, and ahead.
const LEAPS_UP: f64 = 0.82;
const LEAPS_AHEAD: f64 = 0.8;
/// After so many ticks it is no leap any more: it fell into water, or far.
const LONGEST_LEAP: u32 = 100;
/// Ticks it stays where it landed.
const RECOVERS: u32 = 3;
/// Once in so many ticks it may set off at prey that is near.
const SETS_OFF_EVERY: u32 = 20;
/// It bites prey so near when it lands.
const LANDS_WITHIN: f64 = 2.0;
const DAMAGE: f32 = 2.0;
/// Ticks from that bite to the next.
const BITES_AGAIN: u32 = 10;

/// The prey a fox is after, and how far it got.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Hunt {
    prey: i32,
    pub stage: Stage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Stage {
    /// It runs up to prey that is far away.
    Stalks,
    /// It leaps in so many ticks.
    Crouches(u32),
    /// It has been in the air for so many ticks.
    Leaps(u32),
    /// It landed, and goes on in so many ticks.
    Lands(u32),
    /// It saw prey near it, and has not set off yet.
    Eyes,
    /// It is so near that it runs at the prey and bites.
    Bites,
}

impl Game {
    /// Keeps a fox that leapt in the air, and lets it bite when it lands.
    pub(super) fn stay_in_the_air(&mut self, fox: &mut Fox, animal: &mut Animal) -> Option<Errand> {
        let hunt = fox.hunt.as_mut()?;
        let ticks = match &mut hunt.stage {
            Stage::Leaps(ticks) => ticks,
            Stage::Lands(left) if *left > 0 => {
                *left -= 1;
                return Some(Errand::STAYS);
            }
            _ => return None,
        };
        *ticks += 1;
        if !animal.on_ground && *ticks < LONGEST_LEAP {
            return Some(Errand::STAYS);
        }
        hunt.stage = if animal.on_ground {
            Stage::Lands(RECOVERS - 1)
        } else {
            Stage::Eyes
        };
        let foe = Foe::Animal(hunt.prey);
        if let Some(body) = self.body_of(foe)
            && distance(body.feet, animal.position) <= LANDS_WITHIN
        {
            let who = Striker::mob(animal.entity_id, animal.position);
            if self.bite(foe, DAMAGE, (who, animal.kind.display_name())) {
                let voice = (animal.kind, animal.voice_type, false);
                self.play_voice(animal.position, voice, "bite");
            }
            fox.bites_in = BITES_AGAIN;
        }
        Some(Errand::STAYS)
    }

    /// Goes after prey in sight; none if there is none.
    pub(super) fn hunt_of_fox(&mut self, fox: &mut Fox, animal: &mut Animal) -> Option<Errand> {
        if animal.is_baby() {
            return None;
        }
        let hunt = fox.hunt.take();
        let prey = match hunt {
            Some(hunt) => hunt.prey,
            None => self.game_in_sight(animal)?,
        };
        let foe = Foe::Animal(prey);
        let body = self.body_of(foe)?;
        let away = distance(body.feet, animal.position);
        let mut stage = hunt.map_or(Stage::Stalks, |hunt| hunt.stage);
        // One that crouches leaps, wherever its prey went.
        if away > SEES && !matches!(stage, Stage::Crouches(_)) {
            return None;
        }
        let is_far = away > STALKS_FROM;
        stage = match stage {
            // Prey that was near from the start is not stalked.
            Stage::Stalks if is_far => Stage::Stalks,
            Stage::Stalks if hunt.is_none() => Stage::Eyes,
            Stage::Stalks => Stage::Crouches(CROUCHES),
            Stage::Crouches(0) if animal.on_ground => Stage::Leaps(0),
            Stage::Crouches(left) => Stage::Crouches(left.saturating_sub(1)),
            _ if is_far => Stage::Stalks,
            Stage::Bites => Stage::Bites,
            Stage::Eyes | Stage::Leaps(_) | Stage::Lands(_) => Stage::Eyes,
        };
        if stage == Stage::Eyes && fox.sets_off_in == 0 {
            stage = Stage::Bites;
        }
        let [x, y, z] = body.feet;
        let face = [x, y + body.height / 2.0, z];
        let errand = match stage {
            Stage::Stalks => Errand::at(body.feet, face, Some(Doing::Stalks)),
            Stage::Crouches(_) => Errand::at(body.feet, face, None),
            Stage::Leaps(_) => {
                let [dx, dz] = [0, 2].map(|axis| body.feet[axis] - animal.position[axis]);
                let ahead = LEAPS_AHEAD / dx.hypot(dz).max(f64::EPSILON);
                animal.velocity = [dx * ahead, LEAPS_UP, dz * ahead];
                animal.mind.jolted = true;
                Errand::STAYS
            }
            Stage::Eyes | Stage::Lands(_) => {
                self.may_leap(animal, body.feet, LEAP_UP);
                Errand::STAYS
            }
            Stage::Bites => self.bite_like_a_fox(fox, animal, (foe, body), false),
        };
        fox.hunt = Some(Hunt { prey, stage });
        Some(errand)
    }

    /// The nearest rabbit or chicken in sight, once in a while.
    fn game_in_sight(&mut self, animal: &Animal) -> Option<i32> {
        if self.random.next_int_bounded(LOOKS_SELDOM) != 0 {
            return None;
        }
        let away = |prey: &Animal| distance(prey.position, animal.position);
        let is_game = |prey: &&Animal| {
            matches!(prey.kind, AnimalKind::Rabbit | AnimalKind::Chicken) && prey.is_alive()
        };
        let game = self.animals.values().filter(is_game);
        let mut near: Vec<_> = game
            .map(|prey| (away(prey), prey))
            .filter(|(away, _)| *away <= SEES)
            .map(|(away, prey)| (away, prey.entity_id, prey.position, prey.eye_height()))
            .collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let [x, y, z] = animal.position;
        let eyes = [x, y + animal.eye_height(), z];
        near.into_iter()
            .take(SIGHT_LINES)
            .find(|(_, _, [x, y, z], high)| self.is_line_free(eyes, [*x, y + high, *z]))
            .map(|(_, id, ..)| id)
    }

    /// Runs at somebody and bites them, and leaps on the way if it `leaps`.
    pub(super) fn bite_like_a_fox(
        &mut self,
        fox: &mut Fox,
        animal: &mut Animal,
        (foe, body): (Foe, FoeBody),
        leaps: bool,
    ) -> Errand {
        let bites = fox.bites_in;
        let errand = self.fight(
            &mut fox.bites_in,
            animal,
            (foe, body, DAMAGE),
            (Some(Doing::Follows), leaps),
        );
        if fox.bites_in > bites {
            let voice = (animal.kind, animal.voice_type, false);
            self.play_voice(animal.position, voice, "bite");
        }
        errand
    }
}

impl Hunt {
    /// The hunt of a fox that runs from somebody for a tick. One that stalked crouches
    /// from then on, wherever its prey is, and pounces when it has stopped.
    pub fn put_off(self) -> Self {
        let stage = match self.stage {
            Stage::Stalks => Stage::Crouches(CROUCHES),
            Stage::Crouches(left) => Stage::Crouches(left.saturating_sub(1)),
            stage => stage,
        };
        Self { stage, ..self }
    }

    /// Whether it runs at its prey.
    pub fn is_on(&self) -> bool {
        self.stage == Stage::Bites
    }
}

/// Ticks until a fox that `runs` at its prey, or not, may set off, one tick later.
pub(super) fn sets_off_in(left: u32, runs: bool) -> u32 {
    match left {
        0 if runs => 0,
        0 => SETS_OFF_EVERY - 1,
        left => left - 1,
    }
}

#[cfg(test)]
impl Hunt {
    /// A fox that leaps now.
    pub fn ready(prey: i32) -> Self {
        Self {
            prey,
            stage: Stage::Crouches(0),
        }
    }
}
