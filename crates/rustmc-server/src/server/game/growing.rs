//! Plants that grow: blocks that change by chance as time passes.
//!
//! Why: farms, forests and grass are half of what players do in Survival, and
//! a server where nothing grows cannot feed them.
//!
//! Every loaded chunk that a player's view covers gets three random blocks per
//! section and tick, as the official server does by default. RustMC goes to
//! each chunk only every fourth tick and picks four times as many there: a
//! plant grows just as fast, for a quarter of the way through memory.
//!
//! Done: crops, stems with their fruit, berries, cocoa, nether wart,
//! farmland ([`crops`]); sugar cane, cactus, bamboo, kelp, hanging and
//! twisting vines ([`tall`]); bone meal, hoes, shovels and trampling
//! ([`tools`]); grass, mycelium, mushrooms and leaves
//! ([`spread`]); saplings ([`trees`]); snow and ice that melt ([`melt`]); the
//! light they need ([`light`]).
//! TODO: plain vines, chorus, nylium, small and big dripleaves; copper that
//! weathers, amethyst, dripstone and turtle eggs; all that the largest
//! `random_tick_speed` asks for (`MOST_PICKS`).
//!
//! Sources: measurements on the official Java 26.3 server
//! (docs/provenance/growing.md); minecraft.wiki `Tick#Random tick`.

mod crops;
mod kinds;
pub(super) mod light;
mod melt;
mod spread;
mod tall;
mod tools;
mod trees;

use super::game_rules::GameRule;
use kinds::Grower;
pub(in crate::server) use kinds::Growers;
pub(in crate::server) use trees::tree_names;

use super::Game;
use super::falling::split_state;
use super::ticks::NEIGHBORS;
use super::use_block::with_props;

type Pos = (i32, i32, i32);

/// Random blocks per section and tick that are looked at in any case, as many
/// as the game rule `random_tick_speed` asks for unless it was changed.
const FEWEST_PICKS: u32 = 3;
/// Random blocks looked at in a tick at most if the rule asks for more. The
/// official server stands still for minutes at the highest speed.
const MOST_PICKS: u32 = 4_000_000;
/// How many sections of a chunk have something that grows, about.
const SECTIONS: u32 = 6;
/// A chunk's turn comes every this many ticks, with as many times the picks.
pub(super) const TURNS: u32 = 4;
/// How much lower than a full block farmland is, and a little more.
const FARMLAND_DEPTH: f64 = 0.1;
/// Ticks between looks at which chunks the players' views cover.
const LOOK_INTERVAL: u64 = 20;

/// The chunks from `from` to `to` (inclusive) in the row `z`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Span {
    z: i32,
    from: i32,
    to: i32,
}

impl Span {
    pub(super) fn length(&self) -> usize {
        (self.to - self.from + 1) as usize
    }
}

/// Which chunks grow at the moment.
#[derive(Debug, Default)]
pub(super) struct Growing {
    spans: Vec<Span>,
}

impl Growing {
    /// The covered chunks whose turn it is in this tick.
    pub(super) fn chunks_in_turn(&self, tick: u64) -> impl Iterator<Item = (i32, i32)> {
        let turns = TURNS as i32;
        let turn = (tick % u64::from(TURNS)) as i32;
        self.spans.iter().flat_map(move |span| {
            let first = span.from + (turn - span.from - span.z).rem_euclid(turns);
            (first..=span.to)
                .step_by(TURNS as usize)
                .map(|x| (x, span.z))
        })
    }

    /// The covered chunk with this number, if there are as many.
    pub(super) fn chunk(&self, mut number: usize) -> Option<(i32, i32)> {
        for span in &self.spans {
            let length = span.length();
            if number < length {
                return Some((span.from + number as i32, span.z));
            }
            number -= length;
        }
        None
    }
}

/// Joins squares of chunks, each a centre and a radius, into rows in which no
/// chunk appears twice.
pub(super) fn covered(views: impl Iterator<Item = ((i32, i32), i32)>) -> Vec<Span> {
    let mut rows: Vec<Span> = views
        .flat_map(|((x, z), radius)| {
            (z - radius..=z + radius).map(move |z| Span {
                z,
                from: x - radius,
                to: x + radius,
            })
        })
        .collect();
    rows.sort_unstable_by_key(|span| (span.z, span.from));
    rows.dedup_by(|next, last| {
        let joins = next.z == last.z && next.from <= last.to + 1;
        if joins {
            last.to = last.to.max(next.to);
        }
        joins
    });
    rows
}

/// The base name and the value of `property` of a state key.
fn value<'a>(key: &'a str, property: &str) -> Option<&'a str> {
    super::falling::property(split_state(key).1, property)
}

/// The number in `property` of a state key.
pub(super) fn number(key: &str, property: &str) -> Option<u8> {
    value(key, property)?.parse().ok()
}

/// `key` with some properties changed.
pub(super) fn changed(key: &str, updates: &[(&str, &str)]) -> String {
    let (base, props) = split_state(key);
    with_props(base, props, updates)
}

/// `key` one step older.
fn older(key: &str, by: u8) -> Option<String> {
    let age = number(key, "age")?.checked_add(by)?;
    Some(changed(key, &[("age", &age.to_string())]))
}

/// How many blocks of a section are looked at in its chunk's turn, at this
/// `speed` and with as many `chunks` in the same tick.
fn picks(speed: u32, chunks: u32) -> usize {
    let most = MOST_PICKS / chunks.saturating_mul(SECTIONS).max(1);
    speed.min(most.max(FEWEST_PICKS * TURNS) / TURNS) as usize * TURNS as usize
}

fn up((x, y, z): Pos) -> Pos {
    (x, y + 1, z)
}

fn down((x, y, z): Pos) -> Pos {
    (x, y - 1, z)
}

impl Game {
    /// Lets the blocks of this tick's chunks grow.
    pub(super) fn tick_growing(&mut self) {
        if self.growing.spans.is_empty() || self.tick.is_multiple_of(LOOK_INTERVAL) {
            self.growing.spans = covered(
                self.players
                    .values()
                    .map(|player| (player.view.center(), i32::from(player.view.distance()))),
            );
        }
        let mut picked = Vec::new();
        let speed = self.game_rules.count(GameRule::RandomTickSpeed);
        let chunks = self.growing.chunks_in_turn(self.tick).count() as u32;
        let picks = picks(speed, chunks);
        for chunk in self.growing.chunks_in_turn(self.tick) {
            self.store
                .pick_growing(chunk, &self.growers, picks, &mut self.random, &mut picked);
        }
        for pos in picked {
            // An earlier one may have changed it.
            if let Some(state) = self.store.block(pos.0, pos.1, pos.2) {
                self.grow(pos, state);
            }
        }
    }

    /// Lets the plants around the changed block at `pos` make up for what they
    /// lost there: a tip or a fruit.
    pub(super) fn mend_plants(&mut self, (x, y, z): Pos) {
        for (dx, dy, dz) in NEIGHBORS {
            let near = (x + dx, y + dy, z + dz);
            if dy == 0 {
                self.mend_stem(near);
            } else {
                self.mend_tip(near);
            }
        }
    }

    /// The random tick of the block `state` at `pos`.
    fn grow(&mut self, pos: Pos, state: u32) {
        let Some(grower) = self.growers.of(state) else {
            return;
        };
        let Some(key) = self.source.tables.state_name(state).map(str::to_owned) else {
            return;
        };
        match grower {
            Grower::Crop | Grower::SlowCrop | Grower::Pitcher => self.grow_crop(pos, &key, grower),
            Grower::Stem => self.grow_stem(pos, &key),
            Grower::Wart => self.grow_by_chance(pos, &key, crops::WART_CHANCE),
            Grower::Cocoa => self.grow_by_chance(pos, &key, crops::COCOA_CHANCE),
            Grower::Berries => self.grow_berries(pos, &key),
            Grower::Farmland => self.tick_farmland(pos, &key),
            Grower::Cane => self.grow_cane(pos, &key),
            Grower::Cactus => self.grow_cactus(pos, &key),
            Grower::BambooShoot => self.grow_bamboo_shoot(pos),
            Grower::Bamboo => self.grow_bamboo(pos),
            Grower::Kelp => self.lengthen(pos, &key, &tall::KELP),
            Grower::CaveVines => self.lengthen(pos, &key, &tall::CAVE_VINES),
            Grower::WeepingVines => self.lengthen(pos, &key, &tall::WEEPING_VINES),
            Grower::TwistingVines => self.lengthen(pos, &key, &tall::TWISTING_VINES),
            Grower::Sapling => self.grow_sapling(pos, &key),
            Grower::Hanging => self.grow_by_chance(pos, &key, trees::HANGING_CHANCE),
            Grower::Turf => self.spread_turf(pos, &key),
            Grower::Mushroom => self.spread_mushroom(pos, &key),
            Grower::Leaves => self.rot_leaves(pos, state),
            Grower::Snow | Grower::Ice => self.melt(pos, grower),
            Grower::Lava => self.light_by_lava(pos),
            Grower::LitOre => {
                self.put(pos, &changed(&key, &[("lit", "false")]));
            }
        }
    }

    /// The state key at `pos`, if its chunk is loaded.
    pub(super) fn key_at(&self, pos: Pos) -> Option<&str> {
        let state = self.store.block(pos.0, pos.1, pos.2)?;
        self.source.tables.state_name(state)
    }

    /// The name without properties at `pos`; empty where nothing is loaded.
    fn name_at(&self, pos: Pos) -> &str {
        self.key_at(pos).map_or("", |key| split_state(key).0)
    }

    /// What is left at `pos` when the plant there goes.
    fn cleared(&self, pos: Pos) -> &'static str {
        if self.has_water(pos) {
            "minecraft:water[level=0]"
        } else {
            "minecraft:air"
        }
    }

    pub(super) fn is_air_at(&self, pos: Pos) -> bool {
        self.name_at(pos) == "minecraft:air"
    }

    /// Whether a source block of water is at `pos`, and nothing else.
    pub(super) fn is_still_water(&self, pos: Pos) -> bool {
        self.key_at(pos).is_some_and(|key| {
            split_state(key).0 == "minecraft:water" && number(key, "level") == Some(0)
        })
    }

    /// Changes the block at `pos` to the state called `key`.
    pub(super) fn put(&mut self, pos: Pos, key: &str) -> bool {
        match self.source.tables.state(key) {
            Ok(entry) => self.set_block(pos, entry.id),
            Err(_) => false,
        }
    }

    /// Whether something that happens once in `times` happens now.
    fn once_in(&mut self, times: u32) -> bool {
        self.random.next_int_bounded(times) == 0
    }
}

#[cfg(test)]
mod tests;
