//! Monsters appearing by themselves.
//!
//! Why: the dark has to be dangerous everywhere, in caves and around every
//! player, but not where somebody put up a torch.
//!
//! Measured on the official Java 26.3 server
//! (docs/provenance/natural-spawning.md): every tick, each chunk around a player
//! gets one try at a random place between the bottom of the world and its highest
//! block. From there, three groups set out, each of one kind, and each monster is a
//! few steps from the one before. A chunk gets at most four at once. When there
//! are 70 monsters around a player, no more come.
//!
//! Done: the kinds and groups of each biome (`lists`), the ground, room and light
//! they need (`place`), the distances to players and to the spawn of the world, and
//! the limits.
//! Phantoms come by a rule of their own: `sleepless`.
//! TODO: patrols, spawners; animals still appear by
//! their own rule (`animals.rs`).
//!
//! Sources: measurements on the official Java 26.3 server; minecraft.wiki
//! `Mob spawning` (oldid 3936841: distances and limits).

pub mod lists;
pub(in crate::server::game) mod place;
mod slimes;
mod start;

use rustc_hash::FxHashMap;

use super::MonsterKind;
use super::despawn::stays_for_good;
use crate::server::game::Game;
use crate::server::game::game_rules::GameRule;
use crate::server::game::growing::{Span, covered};
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;

/// The most monsters around one player.
const MOST_AROUND: usize = 70;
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

/// A player with the monsters around them.
struct Haunted {
    position: [f64; 3],
    chunk: (i32, i32),
    monsters: usize,
}

impl Game {
    /// Lets monsters appear around the players.
    pub(super) fn spawn_natural_monsters(&mut self) {
        if self.spawn_lists.is_none()
            || !self.game_rules.is_on(GameRule::SpawnMobs)
            || !self.game_rules.is_on(GameRule::SpawnMonsters)
        {
            return;
        }
        let mut players: Vec<Haunted> = self
            .players
            .values()
            .filter(|player| player.game_mode != GameMode::Spectator)
            .map(|player| Haunted {
                position: player.position,
                chunk: chunk_of(player.position[0], player.position[2]),
                monsters: 0,
            })
            .collect();
        if players.is_empty() {
            return;
        }
        let centers: Vec<_> = players.iter().map(|player| player.chunk).collect();
        let limit = MOST_AROUND * chunks_around(&centers) / SQUARE as usize;
        // By chunk, so that not every monster is compared with every player.
        let mut in_chunk: FxHashMap<(i32, i32), usize> = FxHashMap::default();
        let mut count = 0;
        for mob in self.monsters.values().filter(|mob| !stays_for_good(mob)) {
            count += 1;
            *in_chunk
                .entry(chunk_of(mob.position[0], mob.position[2]))
                .or_default() += 1;
        }
        for player in &mut players {
            let position = player.position;
            player.monsters = square(player.chunk)
                .filter(|chunk| is_chunk_near(*chunk, position))
                .filter_map(|chunk| in_chunk.get(&chunk))
                .sum();
        }
        // Every chunk belongs to the first player with room for more around it.
        for index in 0..players.len() {
            if count >= limit || players[index].monsters >= MOST_AROUND {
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
            let turn = (self.tick % u64::from(TURNS)) as i32;
            let first = self.random.next_int_bounded(SQUARE as u32) as usize;
            // Beginning anywhere, so that no side comes first.
            let mut chunks: Vec<_> = square(center)
                .cycle()
                .skip(first)
                .take(SQUARE as usize)
                .collect();
            chunks.retain(|chunk| {
                let served = |other: &Haunted| {
                    other.monsters < MOST_AROUND && is_chunk_near(*chunk, other.position)
                };
                chunk.1.rem_euclid(TURNS as i32) == turn
                    && is_chunk_near(*chunk, players[index].position)
                    && !players[..index]
                        .iter()
                        .any(|other| is_near(other) && served(other))
            });
            for (chunk, start) in self.starts(center, &chunks) {
                if count >= limit || players[index].monsters >= MOST_AROUND {
                    break;
                }
                let new = self.spawn_from(start, &near);
                if new == 0 {
                    continue;
                }
                count += new;
                for player in &mut players {
                    if is_chunk_near(chunk, player.position) {
                        player.monsters += new;
                    }
                }
            }
        }
    }

    /// Three groups that set out from a place. Returns how many monsters appeared.
    fn spawn_from(&mut self, (x, y, z): (i32, i32, i32), players: &[[f64; 3]]) -> usize {
        let mut new = 0;
        for _ in 0..GROUPS {
            let mut at = (x, z);
            let mut kind = None;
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
                        let Some((drawn, size)) = lists.draw(biome, &mut self.random) else {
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
                    && self.appears(drawn, pos)
                {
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

    /// Makes a `kind` appear at `pos` if it can.
    fn appears(&mut self, kind: MonsterKind, pos: (i32, i32, i32)) -> bool {
        let (x, y, z) = pos;
        let place = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
        self.can_appear(kind, pos) && self.spawn_monster(kind, place).is_some()
    }
}

#[cfg(test)]
mod tests;
