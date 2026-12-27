//! Grass, mycelium and mushrooms that spread, and leaves that rot.
//!
//! Why: dug-up ground turns green again, and a felled tree's leaves must not
//! hang in the air for ever.
//!
//! Measured on the official Java 26.3 server (docs/provenance/growing.md):
//! - Grass and mycelium turn to dirt under anything that lets no light
//!   through. With light of level 9 above them they try four blocks around
//!   them, at most one to the side, three down and one up, and take those
//!   that are dirt with light above.
//! - Leaves seven blocks from a trunk vanish with their first random tick and
//!   drop what broken leaves do.
//! - Fields of mushrooms get as full as with this rule: once in 25 random
//!   ticks one looks for a place near by, unless five already grow there.
//!
//! - Paths and farmland turn to dirt a tick after a solid block comes to stand on them,
//!   but not under fence gates (docs/provenance/blocks.md).
//!
//! Done: everything above.
//! TODO: nylium, and vines.

use super::crops::GROWTH_LIGHT;
use super::kinds::LOST_LEAVES;
use super::{Pos, down, number, up, value};
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::server::game::ticks::{NEIGHBORS, NORMAL_PRIORITY};
use crate::server::placement::surfaces::{is_soft_ground, is_solid, presses};
use crate::worldgen::light::occlusion::{Dir, FULL_FACE};

/// Ticks after which ground that is pressed down turns to dirt.
const PRESSED_AFTER: u64 = 1;
const TURF_TRIES: usize = 4;
/// Light a block lets through less than this keeps the grass below it.
const DARK: u8 = 15;
const MUSHROOM_CHANCE: u32 = 25;
const MOST_MUSHROOMS: usize = 5;
/// How far others count, to the sides and up or down.
const MUSHROOM_REACH: (i32, i32) = (4, 1);
const MUSHROOM_STEPS: usize = 4;
/// Mushrooms stay only where it is darker than this.
const MUSHROOM_LIGHT: u8 = 13;

impl Game {
    /// Whether grass can live at `pos`: some light must get through what is
    /// above it.
    fn turf_lives(&self, pos: Pos) -> bool {
        let above = up(pos);
        let Some(key) = self.key_at(above) else {
            return false;
        };
        if split_state(key).0 == "minecraft:snow" {
            return value(key, "layers") == Some("1");
        }
        let fluid = matches!(split_state(key).0, "minecraft:water" | "minecraft:lava")
            && matches!(value(key, "level"), Some("0" | "8"));
        if fluid || value(key, "waterlogged") == Some("true") {
            return false;
        }
        let Some(blocks) = self.store.light_blocks() else {
            return !is_solid(key, &self.block_tags);
        };
        self.store
            .block(above.0, above.1, above.2)
            .and_then(|state| u16::try_from(state).ok())
            .is_some_and(|state| {
                blocks.opacity(state) < DARK && blocks.occlusion(state).face(Dir::Down) != FULL_FACE
            })
    }

    /// Whether `pos` holds what turns the grass below it white.
    fn is_snow_at(&self, pos: Pos) -> bool {
        matches!(
            self.name_at(pos),
            "minecraft:snow" | "minecraft:snow_block" | "minecraft:powder_snow"
        )
    }

    /// Whitens the grass below the changed block at `pos`, or greens it again.
    pub(in crate::server::game) fn cover_ground(&mut self, pos: Pos) {
        let ground = down(pos);
        let Some(key) = self.key_at(ground) else {
            return;
        };
        let snowy = if self.is_snow_at(pos) {
            "true"
        } else {
            "false"
        };
        if value(key, "snowy").is_some_and(|before| before != snowy) {
            let key = super::changed(key, &[("snowy", snowy)]);
            self.put(ground, &key);
        }
    }

    /// Lets a path or farmland under the changed block at `pos` turn to dirt soon, if that
    /// block is one that presses it down.
    pub(in crate::server::game) fn press_ground(&mut self, pos: Pos) {
        let ground = down(pos);
        if is_soft_ground(self.name_at(ground)) && self.is_pressed(ground) {
            let name = self.name_at(ground).to_owned();
            self.schedule_block_tick(ground, name, PRESSED_AFTER, NORMAL_PRIORITY);
        }
    }

    /// Turns the path or farmland at `pos` to dirt if something still presses it down.
    pub(in crate::server::game) fn pack_ground(&mut self, pos: Pos) {
        if is_soft_ground(self.name_at(pos)) && self.is_pressed(pos) {
            self.put(pos, "minecraft:dirt");
        }
    }

    /// Whether something on `ground` presses it down.
    fn is_pressed(&self, ground: Pos) -> bool {
        let above = self.key_at(up(ground));
        above.is_some_and(|key| presses(key, &self.block_tags))
    }

    pub(super) fn spread_turf(&mut self, pos: Pos, key: &str) {
        if !self.turf_lives(pos) {
            // Next to an unloaded chunk nothing is known.
            if self.key_at(up(pos)).is_some() {
                self.put(pos, "minecraft:dirt");
            }
            return;
        }
        let name = split_state(key).0;
        // Most grass has no place to go, so its light, which costs more to
        // find out, is only asked for once there is one.
        let mut is_lit = None;
        for _ in 0..TURF_TRIES {
            let mut around = |count: u32| self.random.next_int_bounded(count) as i32;
            let at = (
                pos.0 + around(3) - 1,
                pos.1 + around(5) - 3,
                pos.2 + around(3) - 1,
            );
            if self.name_at(at) != "minecraft:dirt" || !self.turf_lives(at) {
                continue;
            }
            if !*is_lit.get_or_insert_with(|| self.is_lit(up(pos), GROWTH_LIGHT)) {
                return;
            }
            let snowy = self.is_snow_at(up(at));
            self.put(at, &format!("{name}[snowy={snowy}]"));
        }
    }

    /// Works out anew how far the leaves at `pos` are from a trunk. Leaves
    /// next to them hear of a change one tick later, and so on.
    pub(in crate::server::game) fn measure_leaves(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos) else { return };
        let Some(before) = number(key, "distance") else {
            return;
        };
        let mut distance = LOST_LEAVES;
        for (dx, dy, dz) in NEIGHBORS {
            let Some(near) = self.key_at((pos.0 + dx, pos.1 + dy, pos.2 + dz)) else {
                // The trunk may be in a chunk that is not loaded.
                return;
            };
            let base = split_state(near).0;
            let from = if self
                .block_tags
                .contains("minecraft:prevents_nearby_leaf_decay", base)
            {
                0
            } else if self.block_tags.contains("minecraft:leaves", base) {
                number(near, "distance").unwrap_or(LOST_LEAVES)
            } else {
                LOST_LEAVES
            };
            distance = distance.min(from.saturating_add(1));
        }
        if distance != before {
            let measured = super::changed(key, &[("distance", &distance.to_string())]);
            self.put(pos, &measured);
        }
    }

    pub(super) fn rot_leaves(&mut self, pos: Pos, state: u32) {
        let left = self.cleared(pos);
        if self.put(pos, left) {
            self.drop_loot_of_fallen_block(pos, state);
        }
    }

    pub(super) fn spread_mushroom(&mut self, pos: Pos, key: &str) {
        if !self.once_in(MUSHROOM_CHANCE) {
            return;
        }
        let name = split_state(key).0;
        let (side, height) = MUSHROOM_REACH;
        let near = (-side..=side)
            .flat_map(|dx| (-height..=height).map(move |dy| (dx, dy)))
            .flat_map(|(dx, dy)| (-side..=side).map(move |dz| (dx, dy, dz)))
            .filter(|(dx, dy, dz)| self.name_at((pos.0 + dx, pos.1 + dy, pos.2 + dz)) == name)
            .take(MOST_MUSHROOMS)
            .count();
        if near >= MOST_MUSHROOMS {
            return;
        }
        let mut place = pos;
        let step = |game: &mut Self, from: Pos| {
            let mut around = |count: u32| game.random.next_int_bounded(count) as i32;
            let (dx, up, less, dz) = (around(3) - 1, around(2), around(2), around(3) - 1);
            (from.0 + dx, from.1 + up - less, from.2 + dz)
        };
        let mut candidate = step(self, place);
        for _ in 0..MUSHROOM_STEPS {
            if self.mushroom_fits(candidate) {
                place = candidate;
            }
            candidate = step(self, place);
        }
        if self.mushroom_fits(candidate) {
            self.put(candidate, key);
        }
    }

    fn mushroom_fits(&self, pos: Pos) -> bool {
        if !self.is_air_at(pos) {
            return false;
        }
        let ground = self.name_at(down(pos));
        if self
            .block_tags
            .contains("minecraft:overrides_mushroom_light_requirement", ground)
        {
            return true;
        }
        let opaque = self.store.light_blocks().is_none_or(|blocks| {
            self.store
                .block(pos.0, pos.1 - 1, pos.2)
                .and_then(|state| u16::try_from(state).ok())
                .is_some_and(|state| blocks.opacity(state) == DARK)
        });
        opaque && !self.is_lit(pos, MUSHROOM_LIGHT)
    }
}
