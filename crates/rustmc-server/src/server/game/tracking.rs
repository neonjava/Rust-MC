//! From how far away players are shown the entities of the world.
//!
//! Why: every entity costs packets, and the chunks a client has reach much farther than
//! anybody can see an arrow.
//! Done: the range of each kind that RustMC has, and the view distance as a circle.
//! TODO: players, whom viewers see as far as their chunks reach.
//!
//! Sources: entities put up every 4 blocks on the official Java 26.3 server
//! (docs/provenance/entity-ranges.md).

use super::Player;
use super::animals::AnimalKind;
use super::monsters::MonsterKind;
use crate::server::world::view::chunk_of;

/// Blocks in a chunk, along one axis.
const CHUNK: f64 = 16.0;

/// How far away an entity is shown at most, in blocks.
pub(super) const FARTHEST: f64 = 160.0;
const FAR: f64 = 128.0;
/// Items and experience, and what flies.
pub(super) const LYING: f64 = 96.0;
pub(super) const FLYING: f64 = 64.0;

/// How far away an animal is shown.
pub(super) fn range_of_animal(kind: AnimalKind) -> f64 {
    match kind {
        AnimalKind::Cat | AnimalKind::Rabbit | AnimalKind::Fox => FAR,
        _ => FARTHEST,
    }
}

/// How far away a monster is shown.
pub(super) fn range_of_monster(kind: MonsterKind) -> f64 {
    match kind {
        MonsterKind::Slime => FARTHEST,
        _ => FAR,
    }
}

/// Whether what is at `position` is within `range` of a viewer who has `chunks` to each side.
/// The height does not count.
fn is_within(viewer: [f64; 3], position: [f64; 3], range: f64, chunks: u8) -> bool {
    let range = range.min(f64::from(chunks) * CHUNK);
    let [dx, dz] = [0, 2].map(|axis| position[axis] - viewer[axis]);
    dx * dx + dz * dz <= range * range
}

impl Player {
    /// Whether they are shown an entity at `position` that is seen from `range` blocks away.
    pub(super) fn is_shown(&self, position: [f64; 3], range: f64) -> bool {
        is_within(self.position, position, range, self.view.distance())
            && !self.is_gone()
            && self.view.has_sent(chunk_of(position[0], position[2]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_ends_a_circle_that_the_view_distance_can_make_smaller() {
        let me = [10.0, 64.0, -20.0];
        let shown = |dx: f64, dz: f64, range, chunks| {
            is_within(me, [10.0 + dx, 200.0, -20.0 + dz], range, chunks)
        };
        assert!(shown(64.0, 0.0, FLYING, 8) && !shown(64.1, 0.0, FLYING, 8));
        assert!(shown(-96.0, 0.0, LYING, 8) && !shown(70.0, 70.0, LYING, 8));
        // Of 4 chunks no more than 64 blocks.
        assert!(shown(0.0, 64.0, FARTHEST, 4) && !shown(0.0, -64.1, FARTHEST, 4));
    }

    #[test]
    fn big_animals_and_slimes_are_seen_farther_than_the_rest() {
        assert_eq!(range_of_animal(AnimalKind::Cow), 160.0);
        assert_eq!(range_of_animal(AnimalKind::Cat), 128.0);
        assert_eq!(range_of_monster(MonsterKind::Slime), 160.0);
        assert_eq!(range_of_monster(MonsterKind::Zombie), 128.0);
    }
}
