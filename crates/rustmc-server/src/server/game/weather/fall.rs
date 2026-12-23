//! What falls from the sky onto the ground: snow that settles, water that
//! freezes, and cauldrons that fill.
//!
//! Why: cold places stay white after players dug there, and a cauldron outside
//! is a source of water and powder snow.
//!
//! Measured on the official Java 26.3 server (docs/provenance/weather.md):
//! - Once in 16 ticks, a random column of each chunk gets its turn, at the
//!   highest block that stops movement or holds a fluid.
//! - Still water in the cold freezes in any weather, from its edges inwards,
//!   where blocks give it light of level 9 at most.
//! - While it snows, one layer settles where one can lie and the light of
//!   blocks is 9 at most.
//! - A cauldron gets a level with a chance of 5% in rain, and of powder snow
//!   with 10% in snow.
//!
//! Done: everything above.
//! TODO: dripstone.

use super::Pos;
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::server::game::game_rules::GameRule;
use crate::server::placement::surfaces::holds_snow;

/// A chunk's turn comes once in this many ticks on average.
const TURN: u32 = 16;
/// Light of blocks from this level on keeps snow and ice away.
const WARM_LIGHT: u8 = 10;
/// Chances to fill a cauldron by one level.
const RAIN_FILLS: f32 = 0.05;
const SNOW_FILLS: f32 = 0.1;
const SNOW: &str = "minecraft:snow";
const FULL_CAULDRON: u8 = 3;

/// What a cauldron holds after one more level of water or powder snow.
pub(super) fn filled(key: &str, by_snow: bool) -> Option<String> {
    let content = if by_snow { "powder_snow" } else { "water" };
    let (base, _) = split_state(key);
    if base == "minecraft:cauldron" {
        return Some(format!("minecraft:{content}_cauldron[level=1]"));
    }
    let level = crate::server::game::growing::number(key, "level")?;
    (base == format!("minecraft:{content}_cauldron") && level < FULL_CAULDRON)
        .then(|| format!("{base}[level={}]", level + 1))
}

impl Game {
    /// Lets snow, ice and rain do their work in the chunks players see.
    pub(super) fn tick_fall(&mut self) {
        let mut columns = Vec::new();
        for (chunk_x, chunk_z) in self.growing.chunks_in_turn(self.tick) {
            if self
                .random
                .next_int_bounded(TURN / crate::server::game::growing::TURNS)
                != 0
            {
                continue;
            }
            let mut place = |chunk: i32| chunk * 16 + self.random.next_int_bounded(16) as i32;
            let (x, z) = (place(chunk_x), place(chunk_z));
            if self.store.is_surrounded((chunk_x, chunk_z)) {
                columns.push((x, z));
            }
        }
        for (x, z) in columns {
            if let Some(y) = self.store.highest(x, z, |state| self.stops_rain(state)) {
                self.fall_on((x, y, z));
            }
        }
    }

    /// One turn of the column whose highest block is at `ground`.
    pub(super) fn fall_on(&mut self, ground: Pos) {
        let (x, y, z) = ground;
        let above = (x, y + 1, z);
        // The climate takes longest to find out, so it is asked last.
        let is_freezing = |pos| self.store.climate(pos).is_some_and(|air| air.is_freezing());
        if self.is_still_water(ground) && is_freezing(ground) && self.freezes(ground) {
            self.put(ground, "minecraft:ice");
        }
        if !self.weather.is_raining() {
            return;
        }
        let Some(air) = self.store.climate(above).filter(|air| air.precipitation) else {
            return;
        };
        if air.is_freezing()
            && let Some(layers) = self.next_snow(above, ground)
        {
            self.put(above, &format!("{SNOW}[layers={layers}]"));
        }
        let Some(key) = self.key_at(ground).filter(|key| key.contains("cauldron")) else {
            return;
        };
        let by_snow = self
            .store
            .climate(ground)
            .is_some_and(|air| air.is_freezing());
        if let Some(fuller) = filled(key, by_snow)
            && self.random.next_float() < if by_snow { SNOW_FILLS } else { RAIN_FILLS }
        {
            self.put(ground, &fuller);
        }
    }

    /// Whether the still water at `pos` turns to ice in the cold.
    fn freezes(&self, pos: Pos) -> bool {
        let (x, y, z) = pos;
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .any(|(dx, dz)| !self.has_water((x + dx, y, z + dz)))
            && !self.is_lit_by_blocks(pos, WARM_LIGHT)
    }

    /// The layers of snow at `pos`, on the block at `ground`, after one more
    /// fell; none if it does not stay or the game rule wants no more.
    fn next_snow(&self, pos: Pos, ground: Pos) -> Option<u32> {
        let most = self.game_rules.count(GameRule::MaxSnowAccumulationHeight);
        let layers = if self.is_air_at(pos) {
            0
        } else {
            let key = self.key_at(pos)?;
            let layers = crate::server::game::growing::number(key, "layers");
            u32::from(layers.filter(|_| split_state(key).0 == SNOW)?)
        };
        let settles = layers < most
            && self
                .key_at(ground)
                .is_some_and(|key| holds_snow(key, &self.block_tags))
            && !self.is_lit_by_blocks(pos, WARM_LIGHT);
        settles.then_some(layers + 1)
    }
}
