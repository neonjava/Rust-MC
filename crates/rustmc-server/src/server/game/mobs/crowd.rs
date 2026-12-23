//! Mobs that stand in each other, or in a player, push themselves apart.
//!
//! Why: without it a herd becomes a single cow with many heads, and a zombie
//! stands inside the player it hits.
//! Done: pushes between mobs and by players, a limit for dense crowds.
//! Players are not pushed here: their own clients do that.
//! TODO: harm in a crowd that is too dense (game rule `max_entity_cramming`).
//!
//! Sources: six cows put into one place, and zombies at a player who stands
//! still, on the official 26.3 server (docs/provenance/mob-behaviour.md).

use std::collections::{BTreeMap, HashMap};

use super::super::Game;
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;

/// What a push adds to the speed of a mob.
const PUSH: f64 = 0.05;
/// Length of the sides of the cells that bodies are sorted into, wider than any
/// of these mobs.
const CELL: f64 = 2.0;
/// How many others push one mob at most in a tick.
const MOST: usize = 8;
/// Nearer than this, two bodies have no direction to each other.
const SAME_PLACE: f64 = 0.01;
/// Half the width and the height of a player.
const PLAYER: (f64, f64) = (0.3, 1.8);

/// Someone who takes up room.
#[derive(Debug, Clone, Copy)]
struct Body {
    id: i32,
    feet: [f64; 3],
    half_width: f64,
    height: f64,
    /// Players push, but are not pushed.
    is_mob: bool,
}

type Cells = HashMap<[i32; 2], Vec<Body>>;

fn cell_of(feet: [f64; 3]) -> [i32; 2] {
    [feet[0], feet[2]].map(|part| (part / CELL).floor() as i32)
}

impl Body {
    /// How `other` pushes this body, if they are in each other.
    fn pushed_by(&self, other: &Self) -> Option<[f64; 2]> {
        let [dx, dy, dz] = [0, 1, 2].map(|axis| self.feet[axis] - other.feet[axis]);
        let width = self.half_width + other.half_width;
        if dx.abs() >= width || dz.abs() >= width || dy >= other.height || -dy >= self.height {
            return None;
        }
        let away = dx.hypot(dz);
        if away < SAME_PLACE {
            // One goes this way and the other that way.
            let side = if self.id < other.id { PUSH } else { -PUSH };
            return Some([side, 0.0]);
        }
        Some([dx / away * PUSH, dz / away * PUSH])
    }
}

/// How each mob is pushed.
fn pushes(cells: &Cells) -> Vec<(i32, [f64; 2])> {
    let mut all = Vec::new();
    for ([x, z], bodies) in cells {
        for body in bodies.iter().filter(|body| body.is_mob) {
            let mut near = (x - 1..=x + 1)
                .flat_map(|x| (z - 1..=z + 1).map(move |z| [x, z]))
                .filter_map(|cell| cells.get(&cell))
                .flatten()
                .filter(|other| other.id != body.id)
                .filter_map(|other| body.pushed_by(other))
                .take(MOST)
                .peekable();
            if near.peek().is_some() {
                let sum = near.fold([0.0; 2], |sum, by| [sum[0] + by[0], sum[1] + by[1]]);
                all.push((body.id, sum));
            }
        }
    }
    all
}

impl Game {
    /// Pushes the mobs that players see apart.
    pub(in crate::server::game) fn push_mobs_apart(&mut self) {
        let mut watched = BTreeMap::new();
        let mut cells = Cells::new();
        let mut add = |body: Body| cells.entry(cell_of(body.feet)).or_default().push(body);
        let animals = self.animals.values().filter(|animal| animal.is_alive());
        let animals = animals.map(|animal| (animal.entity_id, animal.position, animal.bounds()));
        let monsters = self.monsters.values().filter(|mob| mob.is_alive());
        let monsters = monsters.map(|mob| (mob.entity_id, mob.position, mob.kind.bounds()));
        for (id, feet, (half_width, height)) in animals.chain(monsters) {
            if self.is_watched(chunk_of(feet[0], feet[2]), &mut watched) {
                add(Body {
                    id,
                    feet,
                    half_width,
                    height,
                    is_mob: true,
                });
            }
        }
        if cells.is_empty() {
            return;
        }
        let mut add = |body: Body| cells.entry(cell_of(body.feet)).or_default().push(body);
        for player in self.players.values() {
            if !player.health.dead && player.game_mode != GameMode::Spectator {
                add(Body {
                    id: player.entity_id,
                    feet: player.position,
                    half_width: PLAYER.0,
                    height: PLAYER.1,
                    is_mob: false,
                });
            }
        }
        for (id, [x, z]) in pushes(&cells) {
            let velocity = match self.animals.get_mut(&id) {
                Some(animal) => &mut animal.velocity,
                None => match self.monsters.get_mut(&id) {
                    Some(mob) => &mut mob.velocity,
                    None => continue,
                },
            };
            velocity[0] += x;
            velocity[2] += z;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cow(id: i32, x: f64) -> Body {
        Body {
            id,
            feet: [x, 0.0, 0.0],
            half_width: 0.45,
            height: 1.4,
            is_mob: true,
        }
    }

    fn sorted(bodies: &[Body]) -> Cells {
        let mut cells = Cells::new();
        for body in bodies {
            cells.entry(cell_of(body.feet)).or_default().push(*body);
        }
        cells
    }

    #[test]
    fn who_is_in_another_goes_away_from_it() {
        // On both sides of the border of a cell.
        let mut pushed = pushes(&sorted(&[cow(1, 1.8), cow(2, 2.2)]));
        pushed.sort_by_key(|(id, _)| *id);
        assert_eq!(pushed, [(1, [-PUSH, 0.0]), (2, [PUSH, 0.0])]);
        assert!(pushes(&sorted(&[cow(1, 1.0), cow(2, 1.95)])).is_empty());
        let above = Body {
            feet: [1.0, 1.4, 0.0],
            ..cow(2, 1.0)
        };
        assert!(pushes(&sorted(&[cow(1, 1.0), above])).is_empty());
    }

    #[test]
    fn mobs_in_the_same_place_part_and_players_stay() {
        let pushed = pushes(&sorted(&[cow(1, 0.0), cow(2, 0.0)]));
        assert_eq!(pushed.iter().map(|(_, by)| by[0]).sum::<f64>(), 0.0);
        let player = Body {
            is_mob: false,
            ..cow(3, 0.3)
        };
        assert_eq!(pushes(&sorted(&[cow(1, 0.0), player])).len(), 1);
    }

    #[test]
    fn a_dense_crowd_pushes_no_harder_than_a_few() {
        let bodies: Vec<_> = (0..200).map(|id| cow(id, 0.001 * f64::from(id))).collect();
        let most = MOST as f64 * PUSH + 1e-9;
        for (_, [x, z]) in pushes(&sorted(&bodies)) {
            assert!(x.hypot(z) <= most);
        }
    }
}
