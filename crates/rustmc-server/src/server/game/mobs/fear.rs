//! Running away from somebody: strays from players, creepers from cats,
//! skeletons from wolves.
//!
//! Why: a mob that flees must end up farther away, not just somewhere else, and
//! a farm of creepers must not ask each of them about every cat.
//! Done: places away from what is feared; cats and wolves found through the square they are in.
//! TODO: spiders and armadillos, rabbits.
//!
//! Sources: strays beside a player, creepers and phantoms beside a cat on the
//! official 26.3 server (docs/provenance/cats.md).

use std::collections::HashMap;

use crate::vanilla::random::RandomSource;

/// How far away the next place is at most, along each axis.
const FAR: f64 = 16.0;
/// How often it looks for one in a tick.
const TRIES: usize = 10;
/// Nearer than this it runs as fast as it can.
pub(in crate::server::game) const CLOSE: f64 = 7.0;
/// The width of a square of `Feared`.
const SQUARE: f64 = 16.0;

/// Where a mob at `position` runs that is afraid of somebody at `feared`.
pub(in crate::server::game) fn away_from(
    position: [f64; 3],
    feared: [f64; 3],
    random: &mut RandomSource,
) -> Option<[f64; 2]> {
    let [x, _, z] = position;
    let far = |x: f64, z: f64| (x - feared[0]).hypot(z - feared[2]);
    let now = far(x, z);
    (0..TRIES).find_map(|_| {
        let mut near = |at: f64| (at + (random.next_double() * 2.0 - 1.0) * FAR).floor() + 0.5;
        let place = [near(x), near(z)];
        let along = (place[0] - x) * (x - feared[0]) + (place[1] - z) * (z - feared[2]);
        (along >= 0.0 && far(place[0], place[1]) > now).then_some(place)
    })
}

/// Where those are that others fear, by squares.
#[derive(Debug, Default)]
pub(in crate::server::game) struct Feared(HashMap<[i32; 2], Vec<[f64; 3]>>);

fn square(x: f64, z: f64) -> [i32; 2] {
    [x, z].map(|part| (part / SQUARE).floor() as i32)
}

impl Feared {
    pub fn add(&mut self, position: [f64; 3]) {
        let there = self.0.entry(square(position[0], position[2])).or_default();
        there.push(position);
    }

    /// The nearest of them within `range` to the sides, up and down of `position`.
    pub fn nearest(&self, position: [f64; 3], range: [f64; 2]) -> Option<[f64; 3]> {
        if self.0.is_empty() {
            return None;
        }
        let [sideways, up] = range;
        let [x, y, z] = position;
        let [from, to] = [-sideways, sideways].map(|by| square(x + by, z + by));
        let away = |at: &[f64; 3]| {
            let [dx, dy, dz] = [at[0] - x, at[1] - y, at[2] - z];
            let is_near = dx.abs() <= sideways && dz.abs() <= sideways && dy.abs() <= up;
            is_near.then_some(dx * dx + dy * dy + dz * dz)
        };
        (from[0]..=to[0])
            .flat_map(|x| (from[1]..=to[1]).map(move |z| [x, z]))
            .filter_map(|square| self.0.get(&square))
            .flatten()
            .filter_map(|at| away(at).map(|away| (*at, away)))
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(at, _)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_flees_ends_up_farther_away() {
        let mut random = RandomSource::from_world_seed(4);
        let (here, cat) = ([3.0, 70.0, 0.0], [0.0, 70.0, 0.0]);
        for _ in 0..500 {
            let [x, z] = away_from(here, cat, &mut random).expect("a place");
            assert!(x.hypot(z) > 3.0 && x >= 2.5, "{x} {z}");
            assert!((x - 3.0).abs() <= FAR + 0.5 && z.abs() <= FAR + 0.5);
        }
    }

    #[test]
    fn only_the_nearest_within_reach_is_feared() {
        let mut feared = Feared::default();
        assert_eq!(feared.nearest([0.0; 3], [6.0, 3.0]), None);
        feared.add([5.0, 0.0, 0.0]);
        feared.add([-4.0, 0.0, 0.0]);
        feared.add([0.0, 4.0, 0.0]);
        let nearest = |x| feared.nearest([x, 0.0, 0.0], [6.0, 3.0]);
        assert_eq!(nearest(0.0), Some([-4.0, 0.0, 0.0]));
        assert_eq!(nearest(1.0), Some([5.0, 0.0, 0.0]));
        assert_eq!(nearest(12.0), None);
    }
}
