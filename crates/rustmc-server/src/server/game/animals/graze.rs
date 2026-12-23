//! Sheep that eat grass.
//!
//! Why: it is how a sheared sheep gets its wool back and a young one grows up
//! sooner, and what a flock does to a meadow.
//! Done: grass blocks that become dirt, and short plants that are gone.
//! With the game rule `mob_griefing` off the grass stays.
//!
//! Sources: 72 meals of sheep on the official 26.3 server
//! (docs/provenance/mob-behaviour.md); chances and plants from minecraft.wiki
//! `Sheep`, revision 3940290.

use super::{Animal, AnimalKind, ENTITY_EVENT_SHEEP_EAT};
use crate::server::game::Game;
use crate::server::game::game_rules::GameRule;
use crate::server::game::harm::EVENT_BLOCK_BREAKS;

/// In one of how many ticks a grown sheep and a young one begin to eat.
const SELDOM: u32 = 1_000;
const YOUNG_SELDOM: u32 = 50;
/// Ticks it stands with its head down, and after how many the grass is gone.
const MEAL: u32 = 40;
const BITE: u32 = 35;
/// By how many ticks a meal makes a young sheep older.
const GROWTH: i32 = 1_200;
/// Plants that are eaten whole.
const PLANTS: [&str; 4] = [
    "minecraft:short_grass",
    "minecraft:short_dry_grass",
    "minecraft:tall_dry_grass",
    "minecraft:fern",
];
const GRASS_BLOCK: &str = "minecraft:grass_block";
const DIRT: &str = "minecraft:dirt";

type Place = (i32, i32, i32);

impl Game {
    /// One tick of a sheep that has nothing more urgent to do. Returns whether
    /// it eats, for which it stands still.
    pub(super) fn graze(&mut self, sheep: &mut Animal) -> bool {
        if sheep.kind != AnimalKind::Sheep {
            return false;
        }
        if sheep.meal_ticks == 0 {
            let seldom = if sheep.is_baby() {
                YOUNG_SELDOM
            } else {
                SELDOM
            };
            if !sheep.on_ground
                || self.random.next_int_bounded(seldom) != 0
                || self.grass_at(sheep.position).is_none()
            {
                return false;
            }
            self.broadcast_animal_event(sheep.entity_id, ENTITY_EVENT_SHEEP_EAT);
            sheep.wander_target = None;
            sheep.meal_ticks = MEAL;
            return true;
        }
        sheep.meal_ticks -= 1;
        if sheep.meal_ticks == MEAL - BITE
            && let Some((place, left)) = self.grass_at(sheep.position)
        {
            let eaten = self.store.block(place.0, place.1, place.2);
            if self.game_rules.is_on(GameRule::MobGriefing)
                && self.set_block(place, left)
                && let Some(eaten) = eaten
            {
                self.broadcast_level_event(EVENT_BLOCK_BREAKS, place, eaten as i32, false);
            }
            sheep.has_eaten();
        }
        true
    }

    /// What a sheep at `position` can eat, and what is left of it.
    fn grass_at(&self, [x, y, z]: [f64; 3]) -> Option<(Place, u32)> {
        let feet = [x, y, z].map(|part| part.floor() as i32);
        let tables = &self.source.tables;
        let kind = |(x, y, z)| {
            let name = tables.state_name(self.store.block(x, y, z)?)?;
            name.split('[').next()
        };
        let here = (feet[0], feet[1], feet[2]);
        if PLANTS.contains(&kind(here)?) {
            return Some((here, tables.air_state()));
        }
        let below = (here.0, here.1 - 1, here.2);
        if kind(below)? != GRASS_BLOCK {
            return None;
        }
        Some((below, tables.state(DIRT).ok()?.id))
    }
}

impl Animal {
    /// Gives a sheep its wool back and lets a young one grow.
    fn has_eaten(&mut self) {
        self.meta_dirty |= self.sheared;
        self.sheared = false;
        if self.is_baby() {
            // It grows up in the tick that follows.
            self.age = (self.age + GROWTH).min(-1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meal_brings_wool_back_and_a_young_sheep_grows() {
        let mut sheep = Animal::new_for_test(AnimalKind::Sheep, 1, [0.0; 3], -2_000, 0, true);
        sheep.has_eaten();
        assert!(!sheep.sheared && sheep.meta_dirty);
        assert_eq!(sheep.age, -800);
        sheep.has_eaten();
        assert_eq!(sheep.age, -1, "grown in the next tick");
        let mut grown = Animal::new_for_test(AnimalKind::Sheep, 1, [0.0; 3], 0, 0, false);
        grown.has_eaten();
        assert!(!grown.meta_dirty);
        assert_eq!(grown.age, 0);
    }
}
