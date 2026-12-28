//! Herds that come with new land.
//!
//! Why: animals are the first food of a new player. They live where nobody has
//! been yet, each kind in its own biome, and do not come out of nothing beside a
//! player.
//!
//! Measured on the official Java 26.3 server in six new worlds
//! (docs/provenance/natural-spawning.md): about one chunk in ten gets a herd of a
//! kind of its biome. All of it stands on the highest blocks of that chunk, each
//! animal a few steps from the one before. The herd ends where the next has no room.
//!
//! Done: the kinds, sizes and chances of each biome, the ground they need, their
//! room, and the young among them. The few that come later: `monsters::spawning`.
//! What a chunk gets follows from the seed of the world, since land that nobody
//! changed is not saved and is made again. A chunk with a herd is saved.
//! TODO: the animals RustMC does not have yet (horses, donkeys, llamas and others)
//! are drawn and left out; cats belong to villages.
//!
//! Sources: measurements on the official Java 26.3 server; its block tags
//! `*_spawnable_on` and biome files.

use super::AnimalKind;
use crate::server::game::Game;
use crate::server::game::entity_files::ChunkPos;
use crate::server::game::game_rules::GameRule;
use crate::server::game::growing::light::Lamp;
use crate::server::game::harm::fluid_in;
use crate::server::game::monsters::spawning::lists::{Category, Newcomer};
use crate::server::placement::parse_state_key;
use crate::server::world::column::MAX_Y;
use crate::vanilla::random::RandomSource;

type Pos = (i32, i32, i32);

const CHUNK: i32 = 16;
/// Keeps the random numbers of herds apart from those of the land.
const STREAM: &str = "rustmc:herds";
/// No chunk gets more, whatever a biome file says.
const MOST_HERDS: usize = 16;
/// Places where a herd may begin before it is given up.
const STARTS: u32 = 2;
/// Each step is the difference of two numbers below this.
const STEP: u32 = 5;

/// One in this many is young, after the first of a group.
const YOUNG_ODDS: u32 = 20;
/// The first of a group of foxes that are grown.
const GROWN_FOXES: u32 = 2;

/// Newcomers in old land need this much light.
const LEAST_LIGHT: u8 = 9;

/// Whether the next of a group is young, after so many `others`.
pub(in crate::server::game) fn is_young(
    kind: AnimalKind,
    others: u32,
    random: &mut RandomSource,
) -> bool {
    match kind {
        _ if others == 0 => false,
        AnimalKind::Rabbit => true,
        AnimalKind::Fox => others >= GROWN_FOXES,
        AnimalKind::Wolf => false,
        _ => random.next_int_bounded(YOUNG_ODDS) == 0,
    }
}

/// The tag of the blocks a `kind` appears on.
fn ground_of(kind: AnimalKind) -> &'static str {
    match kind {
        AnimalKind::Wolf => "minecraft:wolves_spawnable_on",
        AnimalKind::Rabbit => "minecraft:rabbits_spawnable_on",
        AnimalKind::Fox => "minecraft:foxes_spawnable_on",
        AnimalKind::Goat => "minecraft:goats_spawnable_on",
        AnimalKind::Armadillo => "minecraft:armadillo_spawnable_on",
        _ => "minecraft:animals_spawnable_on",
    }
}

/// A step from `at` that stays in the chunk.
fn step(at: (i32, i32), random: &mut RandomSource) -> (i32, i32) {
    let mut part = |from: i32| {
        let mut number = || random.next_int_bounded(STEP) as i32;
        from + number() - number()
    };
    loop {
        let to = (part(at.0), part(at.1));
        if (0..CHUNK).contains(&to.0) && (0..CHUNK).contains(&to.1) {
            return to;
        }
    }
}

impl Game {
    /// Puts herds on the new land of `chunk`.
    pub(in crate::server::game) fn settle_herds(&mut self, chunk: ChunkPos) {
        if !self.game_rules.is_on(GameRule::SpawnMobs) {
            return;
        }
        let (x, z) = (chunk.0 * CHUNK, chunk.1 * CHUNK);
        // The biome at its corner is the one that counts: that of the chunk itself,
        // since the neighbours may not be there yet.
        let column = self.store.column(chunk);
        let Some(biome) = column.and_then(|column| column.biome_at(x, MAX_Y - 1, z)) else {
            return;
        };
        let mut random = RandomSource::from_world_seed(self.seed as u64)
            .fork_positional()
            .from_hash_of(STREAM)
            .fork_positional()
            .at(x, 0, z);
        let mut has_any = false;
        for _ in 0..MOST_HERDS {
            let Some(lists) = &self.spawn_lists else {
                return;
            };
            if random.next_double() >= lists.herd_chance(biome) {
                break;
            }
            let Some((kind, size)) = lists.draw(Category::Animals, biome, &mut random) else {
                break;
            };
            if let Some(Newcomer::Animal(kind)) = kind {
                has_any |= self.settle_herd(kind, size, chunk, &mut random);
            }
        }
        if has_any {
            self.store.mark_chunk_dirty(chunk);
        }
    }

    /// Puts up to `size` animals into `chunk`. Returns whether there are any.
    fn settle_herd(
        &mut self,
        kind: AnimalKind,
        size: u32,
        chunk: ChunkPos,
        random: &mut RandomSource,
    ) -> bool {
        let mut inside = || random.next_int_bounded(CHUNK as u32) as i32;
        let mut at = (inside(), inside());
        let mut first = None;
        for others in 0..size {
            let tries = if others == 0 { STARTS } else { 1 };
            let place = (0..tries).find_map(|_| {
                let here = at;
                at = step(at, random);
                self.herd_place(kind, chunk, here)
            });
            let Some(place) = place else {
                return others > 0;
            };
            let is_young = is_young(kind, others, random);
            let mut uuid = [0; 16];
            uuid[..8].copy_from_slice(&random.next_long().to_be_bytes());
            uuid[8..].copy_from_slice(&random.next_long().to_be_bytes());
            // After a crash it can be in the world while its chunk was never saved.
            if !self.is_in_world(&uuid)
                && let Some(id) = self.spawn_animal_as(uuid, kind, place, is_young, None)
            {
                self.take_coat_of(*first.get_or_insert(id), id);
            }
        }
        size > 0
    }

    /// Where a `kind` stands on the highest block at `x`, `z` inside `chunk`, if it can.
    fn herd_place(
        &mut self,
        kind: AnimalKind,
        chunk: ChunkPos,
        (x, z): (i32, i32),
    ) -> Option<[f64; 3]> {
        let (tables, tags) = (&self.source.tables, &self.block_tags);
        let column = self.store.column(chunk)?;
        let ground = column.highest(x as usize, z as usize, |state| {
            tables.state_name(state).is_some_and(|name| {
                !tags.contains("minecraft:leaves", parse_state_key(name).0)
                    && (!super::is_passable_block(name) || fluid_in(name).is_some())
            })
        })?;
        let (left, back) = (chunk.0 * CHUNK, chunk.1 * CHUNK);
        if !self.is_ground_of(kind, (left + x, ground, back + z)) {
            return None;
        }
        // On the corner of the block, but with its whole body inside the chunk.
        let (half_width, height) = kind.bounds(false);
        let width = 2.0 * half_width;
        let along = |start: i32, inside: i32| {
            f64::from(start) + f64::from(inside).clamp(width, f64::from(CHUNK) - width)
        };
        let feet = [along(left, x), f64::from(ground + 1), along(back, z)];
        self.is_free(feet, half_width, height, false)
            .then_some(feet)
    }

    fn is_ground_of(&self, kind: AnimalKind, (x, y, z): Pos) -> bool {
        let state = self.store.block(x, y, z);
        state
            .and_then(|state| self.source.tables.state_name(state))
            .is_some_and(|name| {
                self.block_tags
                    .contains(ground_of(kind), parse_state_key(name).0)
            })
    }

    /// Whether a `kind` can appear in old land with its feet at `pos`.
    pub(in crate::server::game) fn can_animal_appear(
        &mut self,
        kind: AnimalKind,
        pos: Pos,
    ) -> bool {
        let (x, y, z) = pos;
        let (half_width, height) = kind.bounds(false);
        let feet = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
        self.is_ground_of(kind, (x, y - 1, z))
            && [Lamp::Sky, Lamp::Block]
                .into_iter()
                .any(|lamp| self.is_reached(pos, LEAST_LIGHT, lamp))
            && self.is_free(feet, half_width, height, false)
    }
}

#[cfg(test)]
mod tests;
