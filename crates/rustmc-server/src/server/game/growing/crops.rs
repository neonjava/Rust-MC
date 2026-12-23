//! Crops, the soil they stand on, and bushes.
//!
//! Why: bread, carrots and melons are how players eat after the first day.
//!
//! Measured on the official Java 26.3 server (docs/provenance/growing.md):
//! - Each random tick, a crop gets one step older with the chance
//!   `1 / (floor(25 / soil) + 1)`. `soil` is 1, plus 3 for wet farmland below
//!   (1 for dry), plus a quarter of that for each of the eight blocks around
//!   it. It is halved where the same crop stands next to it at a corner, or
//!   both beside it and before or behind it: this is why rows grow faster.
//! - Crops need light of level 9 to grow and break below 8. Beetroot and
//!   torchflowers skip every third chance.
//! - Farmland gets wet with water at most four blocks away, on its level or
//!   one above, and in rain. Otherwise it dries, and becomes dirt once it is dry and
//!   nothing grows on it.
//!
//! Done: everything above, melons and pumpkins, pitcher plants, sweet
//! berries, cocoa, nether wart.

use super::kinds::Grower;
use super::{Pos, down, number, older, up};
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::server::game::fluids::FluidKind;
use crate::server::game::harm::fluid_in;

pub(super) const WART_CHANCE: u32 = 10;
pub(super) const COCOA_CHANCE: u32 = 5;
const BERRY_CHANCE: u32 = 5;
/// The light plants grow in, and what crops need to stay.
pub(super) const GROWTH_LIGHT: u8 = 9;
const CROP_LIGHT: u8 = 8;
/// What the soil is divided into for the chance of a crop.
const SOIL_SHARE: f32 = 25.0;
/// Slow crops skip one chance in this many.
const SLOW_SKIP: u32 = 3;
/// The age from which a pitcher plant is two blocks high.
const TALL_PITCHER: u8 = 3;
const RIPE_PITCHER: u8 = 4;
/// The age at which a stem bears fruit.
const RIPE_STEM: u8 = 7;
/// How far water reaches in farmland.
const WATER_REACH: i32 = 4;
const WETTEST: u8 = 7;

const SIDES: [(&str, i32, i32); 4] = [
    ("north", 0, -1),
    ("south", 0, 1),
    ("west", -1, 0),
    ("east", 1, 0),
];

impl Game {
    /// Rolls whether the crop at `pos` grows now.
    fn crop_grows(&mut self, pos: Pos, name: &str) -> bool {
        self.is_lit(pos, GROWTH_LIGHT) && {
            let soil = self.soil(pos, name);
            self.once_in((SOIL_SHARE / soil) as u32 + 1)
        }
    }

    /// How good the soil around the crop `name` at `pos` is.
    fn soil(&self, (x, y, z): Pos, name: &str) -> f32 {
        let mut soil = 1.0;
        for dx in -1..=1 {
            for dz in -1..=1 {
                let key = self.key_at((x + dx, y - 1, z + dz)).unwrap_or("");
                let base = split_state(key).0;
                if !self.block_tags.contains("minecraft:grows_crops", base) {
                    continue;
                }
                let wet = number(key, "moisture").is_some_and(|moisture| moisture > 0);
                let part = if wet { 3.0 } else { 1.0 };
                soil += if (dx, dz) == (0, 0) { part } else { part / 4.0 };
            }
        }
        let same = |dx, dz| self.name_at((x + dx, y, z + dz)) == name;
        let beside = same(-1, 0) || same(1, 0);
        let before = same(0, -1) || same(0, 1);
        let corner = || same(-1, -1) || same(1, -1) || same(-1, 1) || same(1, 1);
        if beside && before || corner() {
            soil / 2.0
        } else {
            soil
        }
    }

    pub(super) fn grow_crop(&mut self, pos: Pos, key: &str, grower: Grower) {
        if !self.is_lit(pos, CROP_LIGHT) {
            self.fall_off(pos);
            return;
        }
        if grower == Grower::SlowCrop && self.once_in(SLOW_SKIP) {
            return;
        }
        let name = split_state(key).0;
        if !self.crop_grows(pos, name) {
            return;
        }
        if name == "minecraft:torchflower_crop" && number(key, "age") == Some(1) {
            self.put(pos, "minecraft:torchflower");
            return;
        }
        if grower == Grower::Pitcher {
            self.raise_pitcher(pos, key);
        } else if let Some(grown) = older(key, 1) {
            self.put(pos, &grown);
        }
    }

    /// Makes the pitcher plant whose lower half `key` is at `pos` one step
    /// older. False when it is fully grown or has no room.
    pub(super) fn raise_pitcher(&mut self, pos: Pos, key: &str) -> bool {
        if number(key, "age").is_none_or(|age| age >= RIPE_PITCHER) {
            return false;
        }
        let Some(grown) = older(key, 1) else {
            return false;
        };
        if number(&grown, "age") >= Some(TALL_PITCHER) {
            let top = self.name_at(up(pos));
            if top != "minecraft:air" && top != split_state(key).0 {
                return false;
            }
            // The lower half first: the upper one stands on it.
            self.put(pos, &grown);
            self.put(up(pos), &super::changed(&grown, &[("half", "upper")]));
            return true;
        }
        self.put(pos, &grown)
    }

    /// Takes away the plant at `pos` and drops what it leaves behind.
    pub(super) fn fall_off(&mut self, pos: Pos) {
        if let Some(state) = self.store.block(pos.0, pos.1, pos.2)
            && self.put(pos, self.cleared(pos))
        {
            self.drop_loot_of_fallen_block(pos, state);
        }
    }

    pub(super) fn grow_stem(&mut self, pos: Pos, key: &str) {
        if !self.is_lit(pos, CROP_LIGHT) {
            self.fall_off(pos);
            return;
        }
        let name = split_state(key).0;
        if !self.crop_grows(pos, name) {
            return;
        }
        if number(key, "age").is_some_and(|age| age < RIPE_STEM) {
            if let Some(grown) = older(key, 1) {
                self.put(pos, &grown);
            }
            return;
        }
        let Some(fruit) = name.strip_suffix("_stem") else {
            return;
        };
        let (facing, dx, dz) = SIDES[self.random.next_int_bounded(SIDES.len() as u32) as usize];
        let at = (pos.0 + dx, pos.1, pos.2 + dz);
        let short = fruit.trim_start_matches("minecraft:");
        let ground = format!("minecraft:supports_{short}_stem_fruit");
        if self.is_air_at(at) && self.block_tags.contains(&ground, self.name_at(down(at))) {
            self.put(at, fruit);
            self.put(
                pos,
                &format!("minecraft:attached_{short}_stem[facing={facing}]"),
            );
        }
    }

    /// Lets the stem at `pos` go back to a ripe one once its fruit is gone.
    pub(super) fn mend_stem(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos) else { return };
        let Some(fruit) = split_state(key)
            .0
            .strip_prefix("minecraft:attached_")
            .and_then(|name| name.strip_suffix("_stem"))
        else {
            return;
        };
        let facing = super::value(key, "facing");
        let Some((_, dx, dz)) = SIDES.iter().find(|(side, _, _)| Some(*side) == facing) else {
            return;
        };
        let beside = self.name_at((pos.0 + dx, pos.1, pos.2 + dz));
        if !beside.is_empty() && beside.strip_prefix("minecraft:") != Some(fruit) {
            let stem = format!("minecraft:{fruit}_stem[age={RIPE_STEM}]");
            self.put(pos, &stem);
        }
    }

    /// One step older, once in `times`, in any light.
    pub(super) fn grow_by_chance(&mut self, pos: Pos, key: &str, times: u32) {
        if self.once_in(times)
            && let Some(grown) = older(key, 1)
        {
            self.put(pos, &grown);
        }
    }

    pub(super) fn grow_berries(&mut self, pos: Pos, key: &str) {
        if self.once_in(BERRY_CHANCE)
            && self.is_lit(up(pos), GROWTH_LIGHT)
            && let Some(grown) = older(key, 1)
        {
            self.put(pos, &grown);
        }
    }

    pub(super) fn tick_farmland(&mut self, pos: Pos, key: &str) {
        let Some(moisture) = number(key, "moisture") else {
            return;
        };
        let wet = |moisture: u8| super::changed(key, &[("moisture", &moisture.to_string())]);
        if self.has_water_near(pos) || self.rains_at(up(pos)) {
            if moisture < WETTEST {
                self.put(pos, &wet(WETTEST));
            }
        } else if moisture > 0 {
            self.put(pos, &wet(moisture - 1));
        } else if !self
            .block_tags
            .contains("minecraft:maintains_farmland", self.name_at(up(pos)))
        {
            self.put(pos, "minecraft:dirt");
        }
    }

    fn has_water_near(&self, (x, y, z): Pos) -> bool {
        (0..=1).any(|dy| {
            (-WATER_REACH..=WATER_REACH).any(|dx| {
                (-WATER_REACH..=WATER_REACH).any(|dz| self.has_water((x + dx, y + dy, z + dz)))
            })
        })
    }

    /// Whether there is water at `pos`, also in a waterlogged block.
    pub(in crate::server::game) fn has_water(&self, pos: Pos) -> bool {
        self.key_at(pos)
            .and_then(fluid_in)
            .is_some_and(|(kind, _)| kind == FluidKind::Water)
    }
}
