//! Where a monster can appear: the ground, the room and the light.
//!
//! Why: players keep monsters away with torches, slabs and glass, and count on
//! them in dark caves.
//!
//! Measured on the official Java 26.3 server with 1,108 blocks as the ground and
//! at the feet of a monster (docs/provenance/natural-spawning.md).
//!
//! Done: whole tops except glass, leaves and a few others; no wires, rails and
//! plates at the feet; no light from blocks; the light of the sky by chance;
//! open sky for husks, strays and parched; water for drowned. Slimes: `slimes`.

use rustc_hash::FxHashMap;

use super::super::MonsterKind;
use crate::chunk_adapter::RegistryTables;
use crate::server::game::Game;
use crate::server::game::growing::light::Lamp;
use crate::server::game::movement::WorldBlocks;
use crate::server::game::movement::room::{Room, walls_in};
use crate::server::placement::surfaces::{Grip, holds};
use crate::server::placement::{Face, parse_state_key};
use crate::vanilla::feature::BlockTags;

pub(super) type Pos = (i32, i32, i32);

/// The light under the open sky by day.
pub(super) const FULL: u8 = 15;
/// What is left of it in a thunderstorm, at any hour.
const STORMY: u8 = 5;
/// The light from above has to stay below one of this many, by chance.
const SKY_CHANCES: u32 = 32;
/// The light that counts at this hour has to be at most one of 0 to 7, by chance:
/// `monster_spawn_light_level` of the Overworld.
const LIGHT_CHANCES: u32 = 8;

/// The size of the largest slimes that appear by themselves.
const LARGE_SLIME: f64 = 4.0;

/// Drowned appear in rivers once in this many tries, and elsewhere more rarely and
/// only this far below the sea level.
const RIVER_ODDS: u32 = 15;
const SEA_ODDS: u32 = 40;
const BELOW_SEA: i32 = 5;

/// What a block means to a monster that wants to appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Spot {
    /// It can stand on it.
    pub carries: bool,
    /// Its body can be in it, as far as the shape of the block allows.
    pub is_open: bool,
    /// The block fills its whole place.
    pub is_whole: bool,
}

impl Spot {
    pub(super) fn of(state_key: &str, tags: &BlockTags) -> Self {
        let (block, _) = parse_state_key(state_key);
        let name = block.strip_prefix("minecraft:").unwrap_or(block);
        let has_top = holds(state_key, Face::Up, Grip::Whole, tags);
        let refuses = name.ends_with("glass")
            || name.ends_with("copper_grate")
            || matches!(
                name,
                "bedrock" | "barrier" | "frosted_ice" | "ice" | "scaffolding"
            )
            || tags.contains("minecraft:leaves", block);
        let is_wired = matches!(
            name,
            "redstone_wire"
                | "repeater"
                | "comparator"
                | "lever"
                | "tripwire_hook"
                | "wither_rose"
                | "powder_snow"
        );
        let is_wired = is_wired
            || ["buttons", "pressure_plates", "rails", "fire"]
                .iter()
                .any(|tag| tags.contains(&format!("minecraft:{tag}"), block));
        Self {
            carries: has_top && !refuses,
            is_open: !is_wired,
            is_whole: has_top && holds(state_key, Face::Down, Grip::Whole, tags),
        }
    }
}

/// The spots of the states looked at so far.
#[derive(Debug, Default)]
pub(in crate::server::game) struct Spots(FxHashMap<u32, Spot>);

impl Spots {
    pub(super) fn of(
        &mut self,
        state: u32,
        tables: &RegistryTables,
        tags: &BlockTags,
    ) -> Option<Spot> {
        if let Some(spot) = self.0.get(&state) {
            return Some(*spot);
        }
        let spot = Spot::of(tables.state_name(state)?, tags);
        self.0.insert(state, spot);
        Some(spot)
    }
}

impl Game {
    /// What the block at `pos` means to a monster; `None` where nothing is loaded.
    pub(super) fn spot(&mut self, (x, y, z): Pos) -> Option<Spot> {
        let state = self.store.block(x, y, z)?;
        self.spawn_spots
            .of(state, &self.source.tables, &self.block_tags)
    }

    /// Whether a `kind` can appear with its feet at `pos`.
    pub(super) fn can_appear(&mut self, kind: MonsterKind, pos: Pos) -> bool {
        let (x, y, z) = pos;
        let has_place = if kind == MonsterKind::Drowned {
            self.is_drowned_water(pos)
        } else {
            let is_open = |spot: Option<Spot>| spot.is_some_and(|spot| spot.is_open);
            self.spot((x, y - 1, z)).is_some_and(|spot| spot.carries)
                && is_open(self.spot(pos))
                && is_open(self.spot((x, y + 1, z)))
        };
        has_place
            && self.has_room(kind, pos)
            && (!needs_sky(kind) || self.is_under_sky(pos))
            && if kind == MonsterKind::Slime {
                self.is_slime_place(pos)
            } else {
                self.is_dark_this_time(pos)
            }
    }

    fn is_drowned_water(&mut self, (x, y, z): Pos) -> bool {
        let is_water = |y: i32| self.is_wet_at([x, y, z].map(f64::from));
        if !is_water(y) || !is_water(y + 1) {
            return false;
        }
        let biome = self.store.biome((x, y, z));
        let name = biome.and_then(|biome| self.source.tables.biome_name(biome));
        if name.is_some_and(|name| name.ends_with("river")) {
            self.random.next_int_bounded(RIVER_ODDS) == 0
        } else {
            y < self.store.sea_level() - BELOW_SEA && self.random.next_int_bounded(SEA_ODDS) == 0
        }
    }

    /// Whether nothing is where the body would be: no wall and, unless it lives
    /// there, no water or lava.
    pub(in crate::server::game::monsters) fn has_room(
        &mut self,
        kind: MonsterKind,
        (x, y, z): Pos,
    ) -> bool {
        let (half_width, height, _) = kind.size(false);
        let feet = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
        // A slime needs the room of a large one, whatever its size will be.
        let times = if kind == MonsterKind::Slime {
            LARGE_SLIME
        } else {
            1.0
        };
        let is_swimmer = kind == MonsterKind::Drowned;
        self.is_free(feet, half_width * times, height * times, is_swimmer)
    }

    /// Whether no wall is where a body with its `feet` there would be and, unless
    /// it is a swimmer, no water or lava.
    pub(in crate::server::game) fn is_free(
        &mut self,
        feet: [f64; 3],
        half_width: f64,
        height: f64,
        is_swimmer: bool,
    ) -> bool {
        let room = Room::of_body(feet, half_width, height);
        let cells = |from: f64, to: f64| (from.floor() as i32)..=(to.floor() as i32);
        let is_wet = !is_swimmer
            && cells(feet[0] - half_width, feet[0] + half_width).any(|x| {
                cells(feet[2] - half_width, feet[2] + half_width).any(|z| {
                    cells(feet[1], feet[1] + height).any(|y| self.fluid_at((x, y, z)).is_some())
                })
            });
        if is_wet {
            return false;
        }
        let mut blocks = WorldBlocks {
            store: &self.store,
            tables: &self.source.tables,
            tags: &self.block_tags,
            shapes: &mut self.mob_walls,
        };
        // It is nowhere yet, so no block lets it out.
        let nowhere = Room::of_body([0.0, f64::MAX, 0.0], 0.0, 0.0);
        !walls_in(&room, &nowhere, &mut blocks)
            .iter()
            .any(|wall| wall.overlaps(&room))
    }

    /// The light under the open sky as it counts for monsters.
    pub(super) fn light_now(&self) -> u8 {
        if self.weather.is_thundering() {
            STORMY
        } else {
            self.sky_light()
        }
    }

    /// Whether it is dark enough at `pos` this time.
    fn is_dark_this_time(&mut self, pos: Pos) -> bool {
        let now = self.light_now();
        // Both chances ask for the light of the sky at `pos` before the hour takes
        // its part away; the stricter one decides.
        let by_sky = self.random.next_int_bounded(SKY_CHANCES) as u8;
        let by_hour = self.random.next_int_bounded(LIGHT_CHANCES) as u8 + (FULL - now);
        let too_much = by_sky.min(by_hour) + 1;
        !self.is_reached(pos, 1, Lamp::Block)
            && (too_much > FULL || !self.is_reached(pos, too_much, Lamp::Sky))
    }
}

/// Whether `kind` only appears under the open sky.
fn needs_sky(kind: MonsterKind) -> bool {
    matches!(
        kind,
        MonsterKind::Husk | MonsterKind::Stray | MonsterKind::Parched
    )
}
