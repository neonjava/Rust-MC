//! Where slimes appear: in swamps by the moon, and deep down in some chunks.
//!
//! Why: players look for the chunks with slimes to build farms, and the seed of a
//! world has to give the same ones as on the official server.
//!
//! Sources: the numbers in each chunk, height and phase of the moon on the official
//! Java 26.3 server (docs/provenance/slimes.md); minecraft.wiki `Slime` for how a
//! chunk is chosen.

use super::super::afflict::fullness_of_moon;
use super::place::{FULL, Pos};
use crate::server::game::Game;
use crate::server::game::growing::light::Lamp;
use crate::vanilla::random::LegacyRandom;

/// The heights at which slimes appear in swamps.
const SWAMP: std::ops::Range<i32> = 51..70;
/// The chance there at a full moon.
const SWAMP_CHANCE: f64 = 0.5;
/// The light in swamps has to be at most one of 0 to 7, by chance.
const LIGHT_CHANCES: u32 = 8;
/// Below this they appear in one of ten chunks, in one of ten tries, in any light.
const DEEP: i32 = 40;
const CHUNK_ODDS: i32 = 10;
const DEEP_ODDS: u32 = 10;

/// Numbers that spread the chunks with slimes over a world.
const X_SQUARED: i32 = 0x004c_1906;
const X: i32 = 0x005a_c0db;
const Z_SQUARED: i64 = 0x0043_07a7;
const Z: i32 = 0x0005_f24f;
const SLIMES: i64 = 0x3ad8_025f;

/// Whether slimes appear deep down in a chunk of the world with this seed.
fn is_slime_chunk(seed: i64, (x, z): (i32, i32)) -> bool {
    let sum = [
        i64::from(x.wrapping_mul(x).wrapping_mul(X_SQUARED)),
        i64::from(x.wrapping_mul(X)),
        i64::from(z.wrapping_mul(z)).wrapping_mul(Z_SQUARED),
        i64::from(z.wrapping_mul(Z)),
    ]
    .into_iter()
    .fold(seed, i64::wrapping_add);
    LegacyRandom::new(sum ^ SLIMES).next_int_bounded(CHUNK_ODDS) == 0
}

impl Game {
    /// Whether a slime can appear at `pos` this time, as far as the place goes.
    pub(super) fn is_slime_place(&mut self, pos: Pos) -> bool {
        let (x, y, z) = pos;
        let biome = self.store.biome(pos);
        let name = biome.and_then(|biome| self.source.tables.biome_name(biome));
        let is_swamp =
            name.is_some_and(|name| matches!(name, "minecraft:swamp" | "minecraft:mangrove_swamp"));
        if is_swamp && SWAMP.contains(&y) {
            let chance = SWAMP_CHANCE * fullness_of_moon(self.day_time);
            if self.random.next_double() < chance && self.is_dim_this_time(pos) {
                return true;
            }
        }
        y < DEEP
            && is_slime_chunk(self.seed, (x >> 4, z >> 4))
            && self.random.next_int_bounded(DEEP_ODDS) == 0
    }

    fn is_dim_this_time(&mut self, pos: Pos) -> bool {
        let too_much = self.random.next_int_bounded(LIGHT_CHANCES) as u8 + 1;
        let by_sky = too_much + (FULL - self.light_now());
        !self.is_reached(pos, too_much, Lamp::Block)
            && (by_sky > FULL || !self.is_reached(pos, by_sky, Lamp::Sky))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::falling::tests::test_game;
    use super::super::super::super::fluids::tests::fill_floor;
    use super::super::super::MonsterKind;
    use super::*;

    #[test]
    fn slimes_appear_only_where_a_large_one_has_room() {
        let (mut game, dir) = test_game(&[(0, 0)]);
        fill_floor(&mut game, 20, 0..16, 0..16);
        let has_room =
            |game: &mut Game| (0..500).any(|_| game.can_appear(MonsterKind::Slime, (8, 21, 8)));
        // A world in which this is a chunk with slimes.
        game.seed = (0..)
            .find(|seed| is_slime_chunk(*seed, (0, 0)))
            .expect("seed");
        assert!(has_room(&mut game));
        // A ceiling over two blocks of air, and over three.
        fill_floor(&mut game, 23, 0..16, 0..16);
        assert!(!has_room(&mut game));
        for x in 0..16 {
            for z in 0..16 {
                game.store.set_block(x, 23, z, 0).expect("air");
            }
        }
        fill_floor(&mut game, 24, 0..16, 0..16);
        assert!(has_room(&mut game));
        // Too high up for the chunk to matter.
        fill_floor(&mut game, 40, 0..16, 0..16);
        assert!((0..500).all(|_| !game.can_appear(MonsterKind::Slime, (8, 41, 8))));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn slime_chunks_are_those_of_the_official_server() {
        // All 81 chunks from 16 to 24 were watched there, with seed 2026.
        let found = [
            (20, 20),
            (20, 23),
            (22, 16),
            (23, 24),
            (24, 17),
            (24, 20),
            (24, 23),
            (24, 24),
        ];
        for x in 16..25 {
            for z in 16..25 {
                let is_one = is_slime_chunk(2026, (x, z));
                assert_eq!(is_one, found.contains(&(x, z)), "{x} {z}");
            }
        }
        // Far out, where the numbers do not fit any more.
        let far = (0..1_000).filter(|x| is_slime_chunk(-5, (i32::MAX - x, i32::MIN + x)));
        assert!((60..140).contains(&far.count()));
    }
}
