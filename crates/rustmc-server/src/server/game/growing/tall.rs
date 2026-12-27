//! Plants that get longer: sugar cane, cactus, bamboo, kelp and vines that
//! hang or climb.
//!
//! Why: paper, sugar, green dye and scaffolding come from plants that players
//! leave to grow and cut again.
//!
//! Measured on the official Java 26.3 server (docs/provenance/growing.md):
//! - Sugar cane and cactus get one step older with every random tick and one
//!   block higher from age 15, up to three blocks. At age 8 a cactus may
//!   flower instead: one in ten, one in four when it is three blocks high.
//! - Bamboo grows once in three with light of level 9 above it. The leaves
//!   and the thickness follow from the height. From 12 blocks on every fourth
//!   step is its last, and so is the 16th block.
//! - Kelp grows 14 times in 100, the vines ten times, up to age 25. Eleven in
//!   100 new cave vines carry berries.
//!
//! Done: everything above.
//! TODO: plain vines.

use super::crops::GROWTH_LIGHT;
use super::{Pos, number, older, up};
use crate::server::game::Game;
use crate::server::game::falling::split_state;

/// The oldest age of a cane or cactus, after which it gets higher.
const FULL_AGE: u8 = 15;
/// Blocks a cane or cactus gets high.
const HIGHEST: i32 = 3;
const FLOWER_AGE: u8 = 8;
const FLOWER_CHANCE: u32 = 10;
const HIGH_FLOWER_CHANCE: u32 = 4;
const BAMBOO_CHANCE: u32 = 3;
pub(super) const HIGHEST_BAMBOO: i32 = 16;
/// From this height on, bamboo may stop.
const BAMBOO_MAY_STOP: i32 = 12;
const BAMBOO_STOP_CHANCE: u32 = 4;
/// From this height on, bamboo is thick.
const THICK_BAMBOO: i32 = 4;

/// A plant whose tip moves on and leaves a stem behind.
pub(super) struct Climber {
    tip: &'static str,
    /// What the tip leaves behind.
    stem: &'static str,
    /// Times it grows in 100 random ticks.
    chance: u32,
    /// Up or down.
    dy: i32,
    /// What the tip grows into.
    into_water: bool,
    /// Times in 100 that a new tip carries berries.
    berries: u32,
}

impl Climber {
    /// The stem that the tip `key` turns into.
    fn stem_of(&self, key: &str) -> String {
        match super::value(key, "berries") {
            Some(berries) => format!("{}[berries={berries}]", self.stem),
            None => self.stem.to_owned(),
        }
    }
}

pub(super) const KELP: Climber = Climber {
    tip: "minecraft:kelp",
    stem: "minecraft:kelp_plant",
    chance: 14,
    dy: 1,
    into_water: true,
    berries: 0,
};
pub(super) const CAVE_VINES: Climber = Climber {
    tip: "minecraft:cave_vines",
    stem: "minecraft:cave_vines_plant",
    chance: 10,
    dy: -1,
    into_water: false,
    berries: 11,
};
pub(super) const WEEPING_VINES: Climber = Climber {
    tip: "minecraft:weeping_vines",
    stem: "minecraft:weeping_vines_plant",
    chance: 10,
    dy: -1,
    into_water: false,
    berries: 0,
};
pub(super) const TWISTING_VINES: Climber = Climber {
    tip: "minecraft:twisting_vines",
    stem: "minecraft:twisting_vines_plant",
    dy: 1,
    ..WEEPING_VINES
};

const CLIMBERS: [&Climber; 4] = [&KELP, &CAVE_VINES, &WEEPING_VINES, &TWISTING_VINES];
/// A new tip starts with any age below this, so that not all get as long.
const TIP_AGES: u32 = 25;

/// The leaves of the bamboo block `from_top` blocks below the top of a stalk
/// of `height` blocks.
fn bamboo_leaves(height: i32, from_top: i32) -> &'static str {
    match (height, from_top) {
        (1, _) => "none",
        (2 | 3, _) if from_top < height - 1 => "small",
        (4, 0) => "large",
        (4, 1 | 2) => "small",
        (5.., 0 | 1) => "large",
        (5.., 2) => "small",
        _ => "none",
    }
}

impl Game {
    /// How many blocks named `name` stand under `pos`, at most `most`.
    fn count_below(&self, pos: Pos, name: &str, most: i32) -> i32 {
        (0..most)
            .take_while(|n| self.name_at((pos.0, pos.1 - n - 1, pos.2)) == name)
            .count() as i32
    }

    pub(super) fn grow_cane(&mut self, pos: Pos, key: &str) {
        if !self.is_air_at(up(pos))
            || self.count_below(pos, "minecraft:sugar_cane", HIGHEST) + 1 >= HIGHEST
        {
            return;
        }
        self.age_or_rise(pos, key);
    }

    /// One step older, or at the full age one block higher.
    fn age_or_rise(&mut self, pos: Pos, key: &str) {
        if number(key, "age").is_some_and(|age| age < FULL_AGE) {
            if let Some(grown) = older(key, 1) {
                self.put(pos, &grown);
            }
            return;
        }
        let young = super::changed(key, &[("age", "0")]);
        self.put(up(pos), &young);
        self.put(pos, &young);
    }

    pub(super) fn grow_cactus(&mut self, pos: Pos, key: &str) {
        if !self.is_air_at(up(pos)) {
            return;
        }
        let height = self.count_below(pos, "minecraft:cactus", HIGHEST) + 1;
        if number(key, "age") == Some(FLOWER_AGE) {
            let times = if height >= HIGHEST {
                HIGH_FLOWER_CHANCE
            } else {
                FLOWER_CHANCE
            };
            if self.once_in(times) {
                self.put(up(pos), "minecraft:cactus_flower");
                if let Some(grown) = older(key, 1) {
                    self.put(pos, &grown);
                }
                return;
            }
        }
        if height < HIGHEST {
            self.age_or_rise(pos, key);
        } else if number(key, "age").is_some_and(|age| age < FULL_AGE)
            && let Some(grown) = older(key, 1)
        {
            self.put(pos, &grown);
        }
    }

    pub(super) fn grow_bamboo_shoot(&mut self, pos: Pos) {
        if self.bamboo_may_grow(pos) {
            self.raise_bamboo(pos, 1);
        }
    }

    fn bamboo_may_grow(&mut self, top: Pos) -> bool {
        self.once_in(BAMBOO_CHANCE) && self.is_air_at(up(top)) && self.is_lit(up(top), GROWTH_LIGHT)
    }

    pub(super) fn grow_bamboo(&mut self, pos: Pos) {
        let height = self.count_below(pos, "minecraft:bamboo", HIGHEST_BAMBOO) + 1;
        if height < HIGHEST_BAMBOO && self.bamboo_may_grow(pos) {
            self.raise_bamboo(pos, height);
        }
    }

    /// The top of the stalk that `pos` is part of, and its height.
    pub(super) fn bamboo_around(&self, pos: Pos) -> (Pos, i32) {
        let mut top = pos;
        while top.1 < pos.1 + HIGHEST_BAMBOO && self.name_at(up(top)) == "minecraft:bamboo" {
            top = up(top);
        }
        let below = self.count_below(top, "minecraft:bamboo", HIGHEST_BAMBOO);
        (top, below + 1)
    }

    /// Puts one more block on the stalk of `height` blocks whose top is at
    /// `top`, and gives those below the leaves of the new height.
    pub(super) fn raise_bamboo(&mut self, top: Pos, height: i32) {
        let height = height + 1;
        let stops = height >= HIGHEST_BAMBOO
            || height >= BAMBOO_MAY_STOP && self.once_in(BAMBOO_STOP_CHANCE);
        let thick = u8::from(height >= THICK_BAMBOO);
        let state = |from_top: i32, stage: u8| {
            format!(
                "minecraft:bamboo[age={thick},leaves={},stage={stage}]",
                bamboo_leaves(height, from_top)
            )
        };
        if !self.put(up(top), &state(0, u8::from(stops))) {
            return;
        }
        // Further down nothing changes, but for the height where it gets
        // thick, which is just as many blocks.
        for from_top in 1..height.min(THICK_BAMBOO) {
            let at = (top.0, top.1 + 1 - from_top, top.2);
            let wanted = state(from_top, 0);
            if self.key_at(at) != Some(wanted.as_str()) {
                self.put(at, &wanted);
            }
        }
    }

    /// Gives the kelp or vine just planted at `pos` the age it starts with.
    pub(in crate::server::game) fn start_tip(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos) else { return };
        let base = split_state(key).0;
        if CLIMBERS.iter().any(|climber| climber.tip == base) {
            let key = key.to_owned();
            let age = self.random.next_int_bounded(TIP_AGES).to_string();
            self.put(pos, &super::changed(&key, &[("age", &age)]));
        }
    }

    /// Gives the plant at `pos` a new tip if it has lost the one it had, and turns a tip into a
    /// stem once more of the plant follows it.
    pub(super) fn mend_tip(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos) else { return };
        let (base, _) = split_state(key);
        if let Some(climber) = CLIMBERS.iter().find(|climber| climber.tip == base) {
            let next = self.name_at((pos.0, pos.1 + climber.dy, pos.2));
            if next == climber.stem || next == climber.tip {
                let stem = climber.stem_of(key);
                self.put(pos, &stem);
            }
            return;
        }
        let Some(climber) = CLIMBERS.iter().find(|climber| climber.stem == base) else {
            return;
        };
        let next = self.name_at((pos.0, pos.1 + climber.dy, pos.2));
        if next.is_empty() || next == climber.stem || next == climber.tip {
            return;
        }
        let berries = super::value(key, "berries").map(|berries| format!(",berries={berries}"));
        let age = self.random.next_int_bounded(TIP_AGES);
        let tip = format!("{}[age={age}{}]", climber.tip, berries.unwrap_or_default());
        self.put(pos, &tip);
    }

    /// The tip `key` at `pos` moves on by chance.
    pub(super) fn lengthen(&mut self, pos: Pos, key: &str, climber: &Climber) {
        if self.random.next_int_bounded(100) < climber.chance {
            self.move_tip(pos, key, climber);
        }
    }

    /// The tip `key` at `pos` moves on by one block, if there is room.
    pub(super) fn move_tip(&mut self, pos: Pos, key: &str, climber: &Climber) -> bool {
        let next = (pos.0, pos.1 + climber.dy, pos.2);
        // Only still water: kelp does not grow into a stream.
        let free = if climber.into_water {
            self.is_still_water(next)
        } else {
            self.is_air_at(next)
        };
        let Some(tip) = older(key, 1).filter(|_| free) else {
            return false;
        };
        let berries = climber.berries > 0 && self.random.next_int_bounded(100) < climber.berries;
        let tip = super::changed(&tip, &[("berries", if berries { "true" } else { "false" })]);
        let stem = climber.stem_of(key);
        let has_grown = self.put(next, &tip);
        if has_grown {
            self.put(pos, &stem);
        }
        has_grown
    }
}
