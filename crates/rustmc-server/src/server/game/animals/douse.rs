//! Which water a burning animal runs to.
//!
//! Why: one that burns near a pond lives, on the official server.
//! Done: how far it looks, which of several places it takes, and that it goes right in.
//! TODO: some rabbits hop past the water.
//!
//! Sources: cows dropped into a fire beside one or two blocks of water at 40 places, six of
//! them at each, on the official Java 26.3 server (docs/provenance/mob-behaviour.md).

use super::{Animal, is_there};
use crate::server::game::Game;
use crate::server::game::fluids::FluidKind;

/// How far it looks to each side, and up and down.
const ASIDE: i32 = 5;
const UP_AND_DOWN: i32 = 1;
/// How near the middle of the water it is when it has arrived.
const IN_WATER: f64 = 0.5;

/// The blocks around, in the order in which it takes them: by the steps along the axes, then
/// from the west, from below and from the south.
fn places() -> impl Iterator<Item = [i32; 3]> {
    const FARTHEST: i32 = 2 * ASIDE + UP_AND_DOWN;
    let columns =
        || (-ASIDE..=ASIDE).flat_map(|x| (-UP_AND_DOWN..=UP_AND_DOWN).map(move |y| [x, y]));
    (0..=FARTHEST).flat_map(move |steps| {
        columns().flat_map(move |[x, y]| {
            let z = steps - x.abs() - y.abs();
            let south = (0..=ASIDE).contains(&z).then_some(z);
            let north = south.filter(|z| *z > 0).map(|z| -z);
            [south, north].into_iter().flatten().map(move |z| [x, y, z])
        })
    })
}

impl Animal {
    /// Whether it is at the end of a leg of its flight; at water only once it is in it.
    pub(super) fn arrived(&self, place: [f64; 2]) -> bool {
        let [x, y, z] = self.position;
        match self.douses_at {
            Some(bottom) => (place[0] - x).hypot(place[1] - z) < IN_WATER && y < bottom + 1.0,
            None => is_there(self.position, place),
        }
    }
}

impl Game {
    /// The middle of the bottom of the water that a burning animal at `position` runs to, also
    /// if it cannot get there.
    pub(super) fn water_to_douse_in(&self, position: [f64; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = position.map(|part| part.floor() as i32);
        let is_water = |[dx, dy, dz]: &[i32; 3]| {
            let fluid = self.fluid_at((x + dx, y + dy, z + dz));
            fluid.is_some_and(|fluid| fluid.kind == FluidKind::Water)
        };
        let [dx, dy, dz] = places().find(is_water)?;
        let [x, z] = [x + dx, z + dz].map(|part| f64::from(part) + 0.5);
        Some([x, f64::from(y + dy), z])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::game::animals::AnimalKind;
    use crate::server::game::animals::cats::tests::{FEET, end, with_one};
    use crate::server::game::falling::tests::add_player;
    use crate::server::game::fluids::tests::set_named;
    use crate::server::game::harm::{Hazard, Source};

    #[test]
    fn it_looks_at_every_block_around_once() {
        let mut seen: Vec<_> = places().collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 11 * 11 * 3);
        assert_eq!(places().count(), seen.len());
    }

    #[test]
    fn it_takes_the_water_that_the_official_server_takes() {
        // The one that all six cows took, and the one that none did.
        for (taken, left) in [
            ([-3, -1, 0], [4, -1, 0]),
            ([-3, -1, 0], [2, -1, 2]),
            ([-4, -1, 0], [4, -1, 0]),
            ([-4, -1, 0], [0, -1, 4]),
            ([-4, -1, 0], [0, -1, -4]),
            ([0, -1, 4], [4, -1, 0]),
            ([0, -1, -4], [4, -1, 0]),
            ([0, -1, 4], [0, -1, -4]),
            ([1, -1, 3], [3, -1, 1]),
            ([-3, -1, 1], [4, -1, 0]),
            ([-4, -1, 0], [3, -1, 1]),
            ([0, -1, 4], [2, -1, 2]),
            ([2, -1, 2], [4, -1, 0]),
            ([2, -1, 2], [2, -1, -2]),
            ([1, -1, 3], [1, -1, -3]),
            ([2, -1, 1], [2, -1, -1]),
            ([3, 0, 0], [-3, -1, 0]),
            ([-3, -1, 0], [4, 0, 0]),
            ([3, -1, 0], [3, 0, 1]),
            ([3, -1, 0], [3, 0, -1]),
            ([0, -1, -3], [0, 0, 4]),
        ] {
            let first = places().find(|place| *place == taken || *place == left);
            assert_eq!(first, Some(taken), "not {left:?}");
        }
        assert!(places().all(|[x, y, z]| x.abs() <= 5 && z.abs() <= 5 && y.abs() <= 1));
    }

    /// Whether one of a `kind` that burns gets into water four blocks away, and whether it
    /// runs at all.
    fn burns_beside_water(kind: AnimalKind) -> (bool, bool) {
        const LONG: usize = 60;
        let (mut game, dir, _) = with_one(kind);
        let _told = add_player(&mut game, 1, [40.5, FEET, 40.5]);
        let start = [20.5, FEET, 20.5];
        let id = game.spawn_animal(kind, start, false, None).expect("one");
        let ground = FEET as i32 - 1;
        set_named(&mut game, (24, ground - 1, 20), "minecraft:stone");
        set_named(&mut game, (24, ground, 20), "minecraft:water[level=0]");
        game.animals.get_mut(&id).expect("one").exposure.fire = 200;
        game.hurt_animal(id, 1.0, Source::World(Hazard::Burning));
        let (mut douses, mut runs) = (false, false);
        for _ in 0..LONG {
            game.tick += 1;
            game.tick_animals();
            let at = game.animals.get(&id).expect("one").position;
            douses |= game.is_wet_at(at);
            runs |= (at[0] - start[0]).hypot(at[2] - start[2]) > 1.0;
        }
        end(game, dir);
        (douses, runs)
    }

    #[test]
    fn who_burns_runs_into_the_water_but_ocelots_stay() {
        for kind in [AnimalKind::Cow, AnimalKind::Chicken, AnimalKind::Goat] {
            assert_eq!(burns_beside_water(kind), (true, true), "{kind:?}");
        }
        assert_eq!(burns_beside_water(AnimalKind::Ocelot), (false, false));
    }
}
