//! Ocelots that hunt chickens, and stray cats that hunt rabbits.
//!
//! Why: a hen house in the jungle needs a fence.
//! Done: finding prey in sight, creeping up to it, the rush, the leap and the bites.
//! TODO: young turtles.
//!
//! Sources: ocelots 4, 9 and 14 blocks from a chicken, and cats beside a rabbit, on the
//! official 26.3 server (docs/provenance/cats.md).

use super::cats::Cat;
use super::pets::Errand;
use super::species::Doing;
use super::{Animal, AnimalKind};
use crate::server::game::Game;
use crate::server::game::harm::Striker;
use crate::server::game::mobs::LEAP_UP_OF_CATS;

/// In one of how many ticks it looks for prey, and how far.
const LOOKS_SELDOM: u32 = 10;
const SEES: f64 = 16.0;
/// How many animals it looks for at most in one look.
const SIGHT_LINES: usize = 4;
/// Nearer than this it stops creeping and rushes.
const RUSHES_WITHIN: f64 = 4.0;
/// From how far it bites, how hard, how it pushes, and ticks between two bites.
const BITES_WITHIN: f64 = 1.1;
const DAMAGE: f32 = 3.0;
const PUSH: f64 = 0.4;
const BITES_EVERY: u32 = 20;

impl Game {
    /// What an ocelot does about a chicken, or a stray cat about a rabbit.
    pub(super) fn hunt_of(&mut self, cat: &mut Cat, animal: &mut Animal) -> Option<Errand> {
        cat.bites_in = cat.bites_in.saturating_sub(1);
        let hunted = match animal.kind {
            AnimalKind::Ocelot => AnimalKind::Chicken,
            _ => AnimalKind::Rabbit,
        };
        if cat.pet.owner.is_some() || animal.is_baby() || animal.in_love_ticks > 0 {
            return None;
        }
        let known = cat
            .prey
            .and_then(|id| Some((id, self.prey_at(id, hunted)?)));
        let (id, feet) = match known {
            Some(prey) => prey,
            None => self.look_for_prey(animal, hunted)?,
        };
        let away = (0..3)
            .map(|axis| (feet[axis] - animal.position[axis]).powi(2))
            .sum::<f64>()
            .sqrt();
        if away > SEES {
            cat.prey = None;
            return None;
        }
        cat.prey = Some(id);
        cat.creeps = away > RUSHES_WITHIN;
        if away <= BITES_WITHIN {
            // One that leapt bites once it is down again.
            if cat.bites_in == 0 && !animal.mind.leaps {
                cat.bites_in = BITES_EVERY;
                let ocelot = Striker::mob(animal.entity_id, animal.position);
                self.strike_animal(id, DAMAGE, ocelot, PUSH, false);
            }
            return Some(Errand::to(feet, None));
        }
        self.may_leap(animal, feet, LEAP_UP_OF_CATS);
        let does = if cat.creeps {
            Doing::Creeps
        } else {
            Doing::Bolts
        };
        Some(Errand::to(feet, Some(does)))
    }

    /// Where the prey `id` is, if it lives.
    fn prey_at(&self, id: i32, hunted: AnimalKind) -> Option<[f64; 3]> {
        let prey = self.animals.get(&id)?;
        (prey.kind == hunted && prey.is_alive()).then_some(prey.position)
    }

    /// The nearest prey in sight, once in a while.
    fn look_for_prey(&mut self, animal: &Animal, hunted: AnimalKind) -> Option<(i32, [f64; 3])> {
        if self.random.next_int_bounded(LOOKS_SELDOM) != 0 {
            return None;
        }
        let away = |at: [f64; 3]| -> f64 {
            let square = |axis: usize| (at[axis] - animal.position[axis]).powi(2);
            square(0) + square(1) + square(2)
        };
        let prey = self.animals.values();
        let mut near: Vec<_> = prey
            .filter(|prey| prey.kind == hunted && prey.is_alive())
            .filter(|prey| away(prey.position) <= SEES * SEES)
            .map(|prey| (prey.entity_id, prey.position, prey.eye_height()))
            .collect();
        near.sort_unstable_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        let [x, y, z] = animal.position;
        let eyes = [x, y + animal.eye_height(), z];
        near.into_iter()
            .take(SIGHT_LINES)
            .find(|(_, [x, y, z], high)| self.is_line_free(eyes, [*x, y + high, *z]))
            .map(|(id, feet, _)| (id, feet))
    }
}
