//! Where the groups of a chunk set out this tick.
//!
//! Why: every chunk gets a try every tick, but most of them begin in the air or
//! deep in rock, where nothing can come of them. To see that is much cheaper than
//! to send three groups on their way: with 60 players far from each other there
//! are some 12,000 tries a tick.
//!
//! Done: a random column and height of each chunk, and the places left out from
//! which no group reaches any ground.

use super::{CHUNK, CHUNKS_AWAY};
use crate::chunk_adapter::{OVERWORLD_MIN_Y, StateKind};
use crate::server::game::Game;
use crate::server::world::column::Column;
use crate::vanilla::random::RandomSource;

/// The chunks of a player with one more on each side, which groups can reach.
const REACH: i32 = CHUNKS_AWAY + 1;
const WIDTH: usize = 2 * REACH as usize + 1;

/// Draws from all heights of a chunk before its highest block is looked for.
const QUICK_DRAWS: usize = 8;

type Chunk = (i32, i32);

/// A height between the bottom of the world and the free block above the highest one
/// at local `x`, `z`, each as likely as any other.
///
/// To look for the highest block takes most of the time of a try. So this draws from
/// more heights and draws again after one that is too high, which only takes a look
/// at the blocks above it: in rock, at one.
fn height(
    column: &Column,
    x: usize,
    z: usize,
    is_air: impl Fn(u32) -> bool,
    random: &mut RandomSource,
) -> Option<i32> {
    let mut up_to = |top: i32| {
        let heights = (top + 1 - OVERWORLD_MIN_Y).unsigned_abs();
        OVERWORLD_MIN_Y + random.next_int_bounded(heights) as i32
    };
    let top = column.top_of_sections(&is_air)?;
    for _ in 0..QUICK_DRAWS {
        let y = up_to(top);
        let is_too_high = y > OVERWORLD_MIN_Y && column.is_open_above(x, y - 1, z, &is_air);
        if !is_too_high {
            return Some(y);
        }
    }
    let highest = column.highest(x, z, |state| !is_air(state))?;
    Some(up_to(highest + 1))
}

impl Game {
    /// The starting places worth trying in the `chunks` around `center` whose turn it
    /// is; each gets a try in every one of the `rounds`.
    pub(super) fn starts(
        &mut self,
        center: Chunk,
        chunks: &[Chunk],
        rounds: u32,
    ) -> Vec<(Chunk, (i32, i32, i32))> {
        let (store, tables, tags) = (&self.store, &self.source.tables, &self.block_tags);
        let is_air = |state| tables.kind(state) == Some(StateKind::Air);
        // Each column is looked up once.
        let mut looked_up: Vec<Option<Option<&Column>>> = vec![None; WIDTH * WIDTH];
        let mut column = |(x, z): Chunk| {
            let (x, z) = (x - center.0 + REACH, z - center.1 + REACH);
            let place = usize::try_from(z * WIDTH as i32 + x).ok()?;
            *looked_up
                .get_mut(place)?
                .get_or_insert_with(|| store.column((x + center.0 - REACH, z + center.1 - REACH)))
        };
        let mut starts = Vec::new();
        for try_number in 0..rounds as usize * chunks.len() {
            // All chunks once and then again, so that no chunk has its tries in a row.
            let chunk = chunks[try_number % chunks.len()];
            let Some(own) = column(chunk) else {
                continue;
            };
            let mut inside = || self.random.next_int_bounded(CHUNK as u32) as usize;
            let (x, z) = (inside(), inside());
            let Some(y) = height(own, x, z, is_air, &mut self.random) else {
                continue;
            };
            let start = own.get(x, y, z);
            let spot = start.and_then(|state| self.spawn_spots.of(state, tables, tags));
            if spot.is_none_or(|spot| spot.is_whole) {
                continue;
            }
            let is_empty = |column: &Column| {
                [y, y - 1]
                    .into_iter()
                    .all(|y| column.uniform_at(y).is_some_and(is_air))
            };
            // Its own chunk first, since most tries end there.
            let is_reachable = !is_empty(own)
                || (-1..=1).any(|dx| {
                    (-1..=1).any(|dz| {
                        column((chunk.0 + dx, chunk.1 + dz)).is_some_and(|near| !is_empty(near))
                    })
                });
            if is_reachable {
                let at = |chunk: i32, inside: usize| chunk * CHUNK + inside as i32;
                starts.push((chunk, (at(chunk.0, x), y, at(chunk.1, z))));
            }
        }
        starts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_height_up_to_the_free_block_above_the_highest_is_as_likely() {
        // Stone up to 9 blocks above the bottom, and a cave of two blocks in it.
        for highest in [2, 9, 20] {
            let mut column = Column::filled(0, 0, 0, 0);
            for up in (0..=highest).filter(|up| !(4..6).contains(up)) {
                column.set(3, OVERWORLD_MIN_Y + up, 5, 1);
            }
            let mut random = RandomSource::from_world_seed(3);
            let mut seen = vec![0; highest as usize + 2];
            let draws = 4_000 * seen.len() as i32;
            for _ in 0..draws {
                let y = height(&column, 3, 5, |state| state == 0, &mut random);
                seen[(y.expect("height") - OVERWORLD_MIN_Y) as usize] += 1;
            }
            let is_even = |count: &i32| (count - 4_000).abs() < 300;
            assert!(seen.iter().all(is_even), "{highest}: {seen:?}");
        }
        let empty = Column::filled(0, 0, 0, 0);
        let mut random = RandomSource::from_world_seed(3);
        assert_eq!(height(&empty, 0, 0, |state| state == 0, &mut random), None);
    }
}
