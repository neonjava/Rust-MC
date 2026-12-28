//! Which blocks can be climbed.
//!
//! Why: who climbs falls slowly, is not hurt by a fall and makes other sounds, and the
//! server moves mobs itself.
//! Done: the blocks that the game data calls climbable, and an open trapdoor that goes on
//! where a ladder ends; mobs that hop up beside a ladder or an open trapdoor when they set
//! off there, which is how zombies come out of a pit.
//!
//! Sources: the tag `climbable` of the game data; mobs in shafts on the official Java 26.3
//! server (docs/provenance/climbing.md); minecraft.wiki `Trapdoor`.

use super::Game;
use super::falling::{property, split_state};
use super::movement::room::Blocks;
use super::stride::JUMP;
use crate::vanilla::feature::BlockTags;

const LADDER: &str = "minecraft:ladder";

/// The block that somebody with their feet in `cell` climbs, such as a ladder. `state_at`
/// gives the name of the block in a cell.
pub(super) fn climbed<'a>(
    [x, y, z]: [i32; 3],
    tags: &BlockTags,
    state_at: impl Fn([i32; 3]) -> Option<&'a str>,
) -> Option<&'a str> {
    let (block, properties) = split_state(state_at([x, y, z])?);
    if tags.contains("minecraft:climbable", block) {
        return Some(block);
    }
    let is_open =
        tags.contains("minecraft:trapdoors", block) && property(properties, "open") == Some("true");
    if !is_open {
        return None;
    }
    let (below, its_properties) = split_state(state_at([x, y - 1, z])?);
    let goes_on = property(properties, "facing") == property(its_properties, "facing");
    (below == LADDER && goes_on).then_some(below)
}

impl Game {
    /// The block that somebody with their feet at `at` climbs.
    pub(super) fn climbed_at(&self, at: [f64; 3]) -> Option<&str> {
        let cell = at.map(|part| part.floor() as i32);
        climbed(cell, &self.block_tags, |[x, y, z]| {
            self.state_name_at((x, y, z))
        })
    }

    /// Lets a mob on the ground that is about to go along `way` hop if a ladder or an open
    /// trapdoor stands beside its feet. It gets the speed upwards and keeps the way.
    pub(super) fn may_hop(
        &mut self,
        hop: &mut Option<[f64; 2]>,
        (at, velocity): ([f64; 3], &mut [f64; 3]),
        way: [f64; 2],
    ) {
        if way != [0.0; 2] && self.is_beside_ladder(at) {
            velocity[1] = JUMP;
            *hop = Some(way);
        }
    }

    /// Whether the block at the feet of who is at `at` is a ladder or a trapdoor that is
    /// higher than the feet.
    fn is_beside_ladder(&mut self, at: [f64; 3]) -> bool {
        let cell = at.map(|part| part.floor() as i32);
        let [x, y, z] = cell;
        let Some(block) = self
            .state_name_at((x, y, z))
            .map(|state| split_state(state).0)
        else {
            return false;
        };
        if block != LADDER && !self.block_tags.contains("minecraft:trapdoors", block) {
            return false;
        }
        let feet = at[1] - at[1].floor();
        let mut is_higher = false;
        self.walls()
            .each_box(cell, &mut |part| is_higher |= part.corners().1[1] > feet);
        is_higher
    }
}

/// The way of a mob in the air that hopped, which it cannot change until it lands.
pub(super) fn hops_on(hop: &mut Option<[f64; 2]>, on_ground: bool) -> Option<[f64; 2]> {
    if on_ground {
        *hop = None;
    }
    *hop
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::game::falling::tests::test_game;

    #[test]
    fn an_open_trapdoor_goes_on_where_a_ladder_ends() {
        let tags = BlockTags::from_pairs(&[
            ("minecraft:climbable", &[LADDER, "minecraft:vine"]),
            ("minecraft:trapdoors", &["minecraft:oak_trapdoor"]),
        ]);
        let climbed = |above: &'static str, below: &'static str| {
            let state_at = |[_, y, _]: [i32; 3]| Some(if y == 1 { above } else { below });
            super::climbed([0, 1, 0], &tags, state_at)
        };
        let ladder = "minecraft:ladder[facing=south,waterlogged=false]";
        let door = "minecraft:oak_trapdoor[facing=south,half=bottom,open=true]";
        assert_eq!(climbed(ladder, "minecraft:air"), Some(LADDER));
        assert_eq!(
            climbed("minecraft:vine[north=true]", "minecraft:air"),
            Some("minecraft:vine")
        );
        assert_eq!(climbed(door, ladder), Some(LADDER));
        assert_eq!(climbed(door, "minecraft:vine[south=true]"), None);
        assert_eq!(
            climbed(
                "minecraft:oak_trapdoor[facing=east,half=bottom,open=true]",
                ladder
            ),
            None
        );
        assert_eq!(
            climbed(
                "minecraft:oak_trapdoor[facing=south,half=bottom,open=false]",
                ladder
            ),
            None
        );
        assert_eq!(climbed("minecraft:stone", ladder), None);
    }

    #[test]
    fn who_sets_off_beside_a_ladder_hops_and_goes_straight_on_until_it_lands() {
        const FEET: i32 = 71;
        let (mut game, dir) = test_game(&[(0, 0)]);
        let at = [4.5, f64::from(FEET), 4.5];
        let set_off = |game: &mut Game, way| {
            let (mut hop, mut velocity) = (None, [0.0; 3]);
            game.may_hop(&mut hop, (at, &mut velocity), way);
            (hop, velocity[1])
        };
        let way = [0.0, 0.1];
        assert_eq!(set_off(&mut game, way), (None, 0.0), "nothing there");
        let ladder = "minecraft:ladder[facing=north,waterlogged=false]";
        let ladder = game.source.tables.state(ladder).expect("a ladder").id;
        assert!(game.set_block((4, FEET, 4), ladder));
        assert_eq!(set_off(&mut game, way), (Some(way), JUMP));
        assert_eq!(set_off(&mut game, [0.0; 2]), (None, 0.0), "it stands");

        let mut hop = Some(way);
        assert_eq!(hops_on(&mut hop, false), Some(way));
        assert_eq!(hops_on(&mut hop, true), None);
        assert_eq!(hops_on(&mut hop, false), None);
        drop(game);
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}
