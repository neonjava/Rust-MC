//! How foxes hunt: up to a rabbit or a chicken, crouching, and a leap from above.
//!
//! Why: the pounce is what foxes are known for, and it carries them over fences.
//! Done: finding prey in sight, the run, the crouch, the leap, and bites.
//! TODO: fish and young turtles, and the head that gets stuck in snow.
//!
//! Sources: foxes 4, 6, 7 and 11 blocks from a chicken on the official 26.3 server, tick
//! by tick (docs/provenance/foxes.md).

use super::foxes::Fox;
use super::pets::{Errand, distance};
use super::species::Doing;
use super::{Animal, AnimalKind};
use crate::server::game::Game;
use crate::server::game::mobs::{Foe, FoeBody};
use crate::server::game::stride::kept;

/// In one of how many ticks it looks for prey, how far, and at how many of them.
const LOOKS_SELDOM: u32 = 10;
const SEES: f64 = 16.0;
const SIGHT_LINES: usize = 4;
/// It stalks prey that is further away than this, up to this.
const STALKS_FROM: f64 = 6.0;
/// Ticks it crouches before it leaps.
const CROUCHES: u32 = 26;
/// How it leaps, in blocks a tick: up, and ahead.
const LEAPS_UP: f64 = 0.82;
const LEAPS_AHEAD: f64 = 0.8;
/// After so many ticks it is no leap any more: it fell into water, or far.
const LONGEST_LEAP: u32 = 100;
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
    /// It is so near that it runs at the prey and bites.
    Bites,
}

impl Game {
    /// Keeps a fox that leapt in the air, and lets it bite when it lands.
    pub(super) fn stay_in_the_air(&mut self, fox: &mut Fox, animal: &mut Animal) -> Option<Errand> {
        let hunt = fox.hunt.as_mut()?;
        let Stage::Leaps(ticks) = &mut hunt.stage else {
            return None;
        };
        *ticks += 1;
        if *ticks == 1 {
            // The ground it left still held it.
            for axis in [0, 2] {
                animal.velocity[axis] *= kept(true) / kept(false);
            }
        }
        if !animal.on_ground && *ticks < LONGEST_LEAP {
            return Some(Errand::STAYS);
        }
        hunt.stage = Stage::Bites;
        let foe = Foe::Animal(hunt.prey);
        if let Some(body) = self.body_of(foe)
            && distance(body.feet, animal.position) <= LANDS_WITHIN
        {
            let who = (animal.entity_id, animal.position);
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
        if away > SEES {
            return None;
        }
        let is_far = away > STALKS_FROM;
        let mut stage = hunt.map_or(Stage::Stalks, |hunt| hunt.stage);
        stage = match stage {
            // Prey that was near from the start is not stalked.
            Stage::Stalks if is_far => Stage::Stalks,
            Stage::Stalks if hunt.is_none() => Stage::Bites,
            Stage::Stalks => Stage::Crouches(CROUCHES),
            Stage::Crouches(_) if away > STALKS_FROM + 1.0 => Stage::Stalks,
            Stage::Crouches(0) if animal.on_ground => Stage::Leaps(0),
            Stage::Crouches(left) => Stage::Crouches(left.saturating_sub(1)),
            Stage::Bites if is_far => Stage::Stalks,
            Stage::Bites | Stage::Leaps(_) => Stage::Bites,
        };
        let [x, y, z] = body.feet;
        let face = [x, y + body.height / 2.0, z];
        let errand = match stage {
            Stage::Stalks => Errand::at(body.feet, face, Some(Doing::Bolts)),
            Stage::Crouches(_) => Errand::at(body.feet, face, None),
            Stage::Leaps(_) => {
                let [dx, dz] = [0, 2].map(|axis| body.feet[axis] - animal.position[axis]);
                let ahead = LEAPS_AHEAD / kept(false) / dx.hypot(dz).max(f64::EPSILON);
                animal.velocity = [dx * ahead, LEAPS_UP, dz * ahead];
                animal.on_ground = false;
                animal.mind.jolted = true;
                Errand::STAYS
            }
            Stage::Bites => self.bite_like_a_fox(fox, animal, (foe, body)),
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

    /// Runs at somebody and bites them.
    pub(super) fn bite_like_a_fox(
        &mut self,
        fox: &mut Fox,
        animal: &mut Animal,
        (foe, body): (Foe, FoeBody),
    ) -> Errand {
        let bites = fox.bites_in;
        let errand = self.fight(
            &mut fox.bites_in,
            animal,
            (foe, body, DAMAGE),
            Doing::Follows,
        );
        if fox.bites_in > bites {
            let voice = (animal.kind, animal.voice_type, false);
            self.play_voice(animal.position, voice, "bite");
        }
        errand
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
