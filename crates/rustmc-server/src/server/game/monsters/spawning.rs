//! Monsters and animals appearing by themselves.
//!
//! Why: the dark has to be dangerous everywhere, in caves and around every
//! player, but not where somebody put up a torch. And land whose animals were all
//! eaten gets a few new ones.
//!
//! Measured on the official Java 26.3 server
//! (docs/provenance/natural-spawning.md): every tick, each chunk around a player
//! gets one try at a random place between the bottom of the world and its highest
//! block. From there, three groups set out, each of one kind, and each monster is a
//! few steps from the one before. A chunk gets at most four at once. When there
//! are 70 monsters around a player, no more come. Animals come by the same rule, but
//! rarely and only while there are hardly any; most come with new land
//! (`animals::herds`).
//!
//! Done: the kinds and groups of each biome (`lists`), the ground, room and light
//! they need (`place`), the distances to players and to the spawn of the world, and
//! the limits.
//! Phantoms come by a rule of their own: `sleepless`.
//! TODO: patrols, spawners.
//!
//! Sources: measurements on the official Java 26.3 server; minecraft.wiki
//! `Mob spawning` (oldid 3936841: distances and limits).

pub mod lists;
pub(in crate::server::game) mod place;
mod slimes;
mod start;

use rustc_hash::FxHashMap;

use lists::{Category, Newcomer};

use super::despawn::stays_for_good;
use crate::server::game::Game;
use crate::server::game::animals::herds::is_young;
use crate::server::game::game_rules::GameRule;
use crate::server::game::growing::{Span, covered};
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;

/// The most monsters, and the most animals, around one player.
const MOST_MONSTERS: usize = 70;
const MOST_ANIMALS: usize = 10;
/// Animals get their tries once in this many ticks.
const ANIMALS_EVERY: u64 = 400;
/// Chunks this far from a player get tries.
const CHUNKS_AWAY: i32 = 8;
const SIDE: i32 = 2 * CHUNKS_AWAY + 1;
const SQUARE: i32 = SIDE * SIDE;
/// The chunks of a square are taken in steps of this many. It has no divisor in
/// common with their number, so each comes once.
const SHUFFLE: i32 = 101;

/// Each chunk has its turn once in this many ticks and then gets as many tries: most
/// of the time of a try is spent on fetching the chunk. Rows of chunks take turns,
/// so that neighbours are fetched together.
const TURNS: u32 = 8;

/// Between these distances from the nearest player they appear.
const CLOSEST: f64 = 24.0;
const FURTHEST: f64 = 128.0;

const GROUPS: u32 = 3;
/// Tries a group has until its kind, and with it its size, is known.
const FIRST_TRIES: u32 = 4;
/// Each step is the difference of two numbers below this.
const STEP: u32 = 6;
/// The most that appear in a chunk at once.
const MOST_AT_ONCE: usize = 4;

const CHUNK: i32 = 16;

fn squared(from: [f64; 3], to: [f64; 3]) -> f64 {
    (0..3).map(|axis| (from[axis] - to[axis]).powi(2)).sum()
}

/// Whether the middle of `chunk` is near enough to `player` along the ground.
fn is_chunk_near(chunk: (i32, i32), player: [f64; 3]) -> bool {
    let middle = |chunk: i32| f64::from(chunk * CHUNK + CHUNK / 2);
    let (x, z) = (middle(chunk.0) - player[0], middle(chunk.1) - player[2]);
    x * x + z * z < FURTHEST * FURTHEST
}

/// The chunks around `center`, in an order in which neighbours are far apart.
fn square(center: (i32, i32)) -> impl Iterator<Item = (i32, i32)> + Clone {
    (0..SQUARE).map(move |turn| {
        let place = turn * SHUFFLE % SQUARE;
        (
            center.0 - CHUNKS_AWAY + place % SIDE,
            center.1 - CHUNKS_AWAY + place / SIDE,
        )
    })
}

/// How many chunks lie around the players, each counted once.
fn chunks_around(centers: &[(i32, i32)]) -> usize {
    covered(centers.iter().map(|center| (*center, CHUNKS_AWAY)))
        .iter()
        .map(Span::length)
        .sum()
}

/// A player with the mobs of a category around them.
struct Haunted {
    position: [f64; 3],
    chunk: (i32, i32),
    mobs: usize,
}

impl Category {
    fn most_around(self) -> usize {
        match self {
            Self::Monsters => MOST_MONSTERS,
            Self::Animals => MOST_ANIMALS,
        }
    }
}

impl Game {
    /// Lets monsters appear around the players.
    pub(super) fn spawn_natural_monsters(&mut self) {
        if self.game_rules.is_on(GameRule::SpawnMonsters) {
            self.spawn_natural(Category::Monsters);
        }
    }

    /// Lets animals appear around the players when it is time.
    pub(in crate::server::game) fn spawn_natural_animals(&mut self) {
        if self.tick.is_multiple_of(ANIMALS_EVERY) {
            self.spawn_natural(Category::Animals);
        }
    }

    fn spawn_natural(&mut self, category: Category) {
        if self.spawn_lists.is_none() || !self.game_rules.is_on(GameRule::SpawnMobs) {
            return;
        }
        let mut players: Vec<Haunted> = self
            .players
            .values()
            .filter(|player| player.game_mode != GameMode::Spectator)
            .map(|player| Haunted {
                position: player.position,
                chunk: chunk_of(player.position[0], player.position[2]),
                mobs: 0,
            })
            .collect();
        if players.is_empty() {
            return;
        }
        let centers: Vec<_> = players.iter().map(|player| player.chunk).collect();
        let most_around = category.most_around();
        let limit = most_around * chunks_around(&centers) / SQUARE as usize;
        // By chunk, so that not every monster is compared with every player.
        let mut in_chunk: FxHashMap<(i32, i32), usize> = FxHashMap::default();
        let mut count = 0;
        let mut add = |position: [f64; 3]| {
            count += 1;
            *in_chunk
                .entry(chunk_of(position[0], position[2]))
                .or_default() += 1;
        };
        match category {
            Category::Monsters => self
                .monsters
                .values()
                .filter(|mob| !stays_for_good(mob))
                .for_each(|mob| add(mob.position)),
            Category::Animals => self.animals.values().for_each(|mob| add(mob.position)),
        }
        for player in &mut players {
            let position = player.position;
            player.mobs = square(player.chunk)
                .filter(|chunk| is_chunk_near(*chunk, position))
                .filter_map(|chunk| in_chunk.get(&chunk))
                .sum();
        }
        // Every chunk belongs to the first player with room for more around it.
        for index in 0..players.len() {
            if count >= limit || players[index].mobs >= most_around {
                continue;
            }
            let center = players[index].chunk;
            let is_near = |other: &Haunted| {
                let reach = 2 * CHUNKS_AWAY + 2;
                (other.chunk.0 - center.0).abs() <= reach
                    && (other.chunk.1 - center.1).abs() <= reach
            };
            let positions = |players: &[Haunted]| -> Vec<[f64; 3]> {
                let near = players.iter().filter(|other| is_near(other));
                near.map(|other| other.position).collect()
            };
            let near = positions(&players);
            // The tries of all chunks at once are too much work for every tick.
            let (turn, rounds) = match category {
                Category::Monsters => (Some((self.tick % u64::from(TURNS)) as i32), TURNS),
                Category::Animals => (None, 1),
            };
            let first = self.random.next_int_bounded(SQUARE as u32) as usize;
            // Beginning anywhere, so that no side comes first.
            let mut chunks: Vec<_> = square(center)
                .cycle()
                .skip(first)
                .take(SQUARE as usize)
                .collect();
            chunks.retain(|chunk| {
                let served = |other: &Haunted| {
                    other.mobs < most_around && is_chunk_near(*chunk, other.position)
                };
                turn.is_none_or(|turn| chunk.1.rem_euclid(TURNS as i32) == turn)
                    && is_chunk_near(*chunk, players[index].position)
                    && !players[..index]
                        .iter()
                        .any(|other| is_near(other) && served(other))
            });
            for (chunk, start) in self.starts(center, &chunks, rounds) {
                if count >= limit || players[index].mobs >= most_around {
                    break;
                }
                let new = self.spawn_from(category, start, &near);
                if new == 0 {
                    continue;
                }
                count += new;
                for player in &mut players {
                    if is_chunk_near(chunk, player.position) {
                        player.mobs += new;
                    }
                }
            }
        }
    }

    /// Three groups that set out from a place. Returns how many mobs appeared.
    fn spawn_from(
        &mut self,
        category: Category,
        (x, y, z): (i32, i32, i32),
        players: &[[f64; 3]],
    ) -> usize {
        let mut new = 0;
        for _ in 0..GROUPS {
            let mut at = (x, z);
            let mut kind = None;
            let (mut members, mut first) = (0, None);
            let mut tries = 1 + self.random.next_int_bounded(FIRST_TRIES);
            while tries > 0 {
                tries -= 1;
                let mut step = || {
                    let mut part = || self.random.next_int_bounded(STEP) as i32;
                    part() - part()
                };
                at = (at.0 + step(), at.1 + step());
                let pos = (at.0, y, at.1);
                if !self.is_right_distance(pos, players) {
                    continue;
                }
                let Some(biome) = self.store.biome(pos) else {
                    continue;
                };
                let Some(lists) = &self.spawn_lists else {
                    return new;
                };
                let drawn = match kind {
                    Some(kind) => kind,
                    None => {
                        let Some((drawn, size)) = lists.draw(category, biome, &mut self.random)
                        else {
                            break;
                        };
                        tries = size.saturating_sub(1);
                        kind = Some(drawn);
                        drawn
                    }
                };
                // A kind RustMC does not have uses up its tries.
                if let Some(drawn) = drawn
                    && lists.has(biome, drawn)
                    && let Some(id) = self.appears(drawn, pos, members)
                {
                    members += 1;
                    self.take_coat_of(*first.get_or_insert(id), id);
                    new += 1;
                    if new >= MOST_AT_ONCE {
                        return new;
                    }
                }
            }
        }
        new
    }

    /// Whether `pos` is far enough from the players and the spawn of the world, and
    /// near enough to somebody.
    fn is_right_distance(&self, (x, y, z): (i32, i32, i32), players: &[[f64; 3]]) -> bool {
        let place = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
        let nearest = players
            .iter()
            .map(|player| squared(place, *player))
            .fold(f64::INFINITY, f64::min);
        nearest > CLOSEST * CLOSEST
            && nearest < FURTHEST * FURTHEST
            && squared(place, self.spawn) >= CLOSEST * CLOSEST
    }

    /// Makes a mob appear at `pos` if it can, after so many `others` of its group.
    /// Returns its entity id.
    fn appears(&mut self, newcomer: Newcomer, pos: (i32, i32, i32), others: u32) -> Option<i32> {
        let (x, y, z) = pos;
        let place = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
        match newcomer {
            Newcomer::Monster(kind) => self
                .can_appear(kind, pos)
                .then(|| self.spawn_monster(kind, place))?,
            Newcomer::Animal(kind) => {
                let is_young = is_young(kind, others, &mut self.random);
                self.can_animal_appear(kind, pos)
                    .then(|| self.spawn_animal(kind, place, is_young, None))?
            }
        }
    }
}

#[cfg(test)]
mod tests;
