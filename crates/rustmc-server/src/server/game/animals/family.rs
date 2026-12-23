//! Which grown animal a young one runs to.
//!
//! Why: a calf stays with its herd, and a farm with hundreds of animals must not
//! compare each of them with all others.
//! Done: the nearest grown animal of its kind, found through the square it is in.
//!
//! Sources: 32 young animals beside a grown one on the official 26.3 server
//! (docs/provenance/mob-behaviour.md).

use std::collections::HashMap;

use super::{AnimalKind, FAMILY_NEAR, FAMILY_RANGE};
use crate::server::game::Game;

/// Grown animals by kind and by squares as wide as the young ones see.
#[derive(Debug, Default)]
pub(super) struct Herds(HashMap<(AnimalKind, [i32; 2]), Vec<[f64; 3]>>);

fn square([x, _, z]: [f64; 3]) -> [i32; 2] {
    [x, z].map(|part| (part / FAMILY_RANGE[0]).floor() as i32)
}

impl Herds {
    fn add(&mut self, kind: AnimalKind, position: [f64; 3]) {
        let herd = self.0.entry((kind, square(position))).or_default();
        herd.push(position);
    }

    /// The grown animal that a young one at `position` runs to, unless it is
    /// near one already or sees none.
    pub(super) fn nearest(&self, kind: AnimalKind, position: [f64; 3]) -> Option<[f64; 3]> {
        let [x, z] = square(position);
        let [sideways, up] = FAMILY_RANGE;
        let away = |grown: &[f64; 3]| {
            let [dx, dy, dz] = [0, 1, 2].map(|axis| grown[axis] - position[axis]);
            let sees = dx.abs() <= sideways && dz.abs() <= sideways && dy.abs() <= up;
            sees.then(|| (dx * dx + dy * dy + dz * dz).sqrt())
        };
        (x - 1..=x + 1)
            .flat_map(|x| (z - 1..=z + 1).map(move |z| [x, z]))
            .filter_map(|square| self.0.get(&(kind, square)))
            .flatten()
            .filter_map(|grown| away(grown).map(|away| (*grown, away)))
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .filter(|(_, away)| *away > FAMILY_NEAR)
            .map(|(grown, _)| grown)
    }
}

impl Game {
    /// Where grown animals are, if there are young ones at all.
    pub(super) fn herds(&self) -> Herds {
        let mut herds = Herds::default();
        if self.animals.values().any(|animal| animal.is_baby()) {
            let grown = self.animals.values();
            for animal in grown.filter(|animal| animal.is_alive() && !animal.is_baby()) {
                herds.add(animal.kind, animal.position);
            }
        }
        herds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calf_runs_to_the_nearest_cow_it_sees() {
        let mut herds = Herds::default();
        herds.add(AnimalKind::Cow, [7.0, 0.0, 0.0]);
        herds.add(AnimalKind::Cow, [-6.0, 0.0, 0.0]);
        herds.add(AnimalKind::Pig, [4.0, 0.0, 0.0]);
        let nearest = |position| herds.nearest(AnimalKind::Cow, position);
        assert_eq!(nearest([0.0; 3]), Some([-6.0, 0.0, 0.0]));
        assert_eq!(nearest([5.0, 0.0, 0.0]), None, "near enough");
        assert_eq!(nearest([0.0, 5.0, 0.0]), None, "too high");
        assert_eq!(nearest([20.0, 0.0, 0.0]), None, "too far");
    }
}
