//! Snow and ice that melt near torches and other lights.
//!
//! Why: a lit path stays free of snow, and a lamp keeps a pond open.
//!
//! Measured on the official Java 26.3 server (docs/provenance/weather.md):
//! snow melts with a random tick where blocks give it light of level 12, and
//! ice, which takes one level itself, where 11 are left in it. Sunlight melts
//! neither.

use super::Pos;
use super::kinds::Grower;
use crate::server::game::Game;

const SNOW_MELTS: u8 = 12;
const ICE_MELTS: u8 = 11;

impl Game {
    pub(super) fn melt(&mut self, pos: Pos, what: Grower) {
        let (light, left) = if what == Grower::Ice {
            (ICE_MELTS, "minecraft:water[level=0]")
        } else {
            (SNOW_MELTS, "minecraft:air")
        };
        if self.is_lit_by_blocks(pos, light) {
            self.put(pos, left);
        }
    }
}
