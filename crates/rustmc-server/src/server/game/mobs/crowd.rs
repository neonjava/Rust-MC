//! Mobs that stand in each other, or in a player, push themselves apart.
//!
//! Why: without it a herd becomes a single cow with many heads, and a zombie
//! stands inside the player it hits.
//! Done: pushes between mobs and by players, a limit for dense crowds.
//! Players are not pushed here: their own clients do that.
//! TODO: harm in a crowd that is too dense (game rule `max_entity_cramming`).
//!
//! Sources: 42 pairs of mobs at set distances, six cows put into one place, and
//! zombies at a player who stands still, on the official 26.3 server (docs/provenance/mob-behaviour.md).

use std::collections::{BTreeMap, HashMap};

use super::super::Game;
use super::super::stride::kept;
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;

/// How far a push moves a mob in its first tick, along the longer side of the gap.
/// It is weaker for bodies less than a block apart.
const PUSH: f64 = 0.05;
/// Two mobs push each other twice in a tick, once in the turn of each.
const MOB_PUSH: f64 = 2.0 * PUSH;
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
        let most = if other.is_mob { MOB_PUSH } else { PUSH };
        let longer = dx.abs().max(dz.abs());
        if longer < SAME_PLACE {
            // One goes this way and the other that way.
            let side = if self.id < other.id { most } else { -most };
            return Some([side, 0.0]);
        }
        let push = most * longer.sqrt().min(1.0) / longer;
        Some([dx * push, dz * push])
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
            let (velocity, on_ground) = match self.animals.get_mut(&id) {
                Some(animal) => (&mut animal.velocity, animal.on_ground),
                None => match self.monsters.get_mut(&id) {
                    Some(mob) => (&mut mob.velocity, mob.on_ground),
                    None => continue,
                },
            };
            // Its next stride slows it down first, which a push does not feel.
            let kept = kept(on_ground);
            velocity[0] += x / kept;
            velocity[2] += z / kept;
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
        let [(1, [left, _]), (2, [right, _])] = pushed[..] else {
            panic!("both are pushed: {pushed:?}");
        };
        // 0.1 times the root of the gap of 0.4.
        assert!((left + 0.0632).abs() < 0.0001 && (right - 0.0632).abs() < 0.0001);
        assert!(pushes(&sorted(&[cow(1, 1.0), cow(2, 1.95)])).is_empty());
        let above = Body {
            feet: [1.0, 1.4, 0.0],
            ..cow(2, 1.0)
        };
        assert!(pushes(&sorted(&[cow(1, 1.0), above])).is_empty());
    }

    #[test]
    fn a_push_goes_along_both_sides_and_grows_up_to_a_block() {
        let spider = |id, [x, z]: [f64; 2]| Body {
            half_width: 0.7,
            feet: [x, 0.0, z],
            ..cow(id, 0.0)
        };
        let push = |gap| spider(1, gap).pushed_by(&spider(2, [0.0; 2])).unwrap();
        let is = |[x, z]: [f64; 2], [a, b]: [f64; 2]| {
            assert!((x - a).abs() < 0.0001 && (z - b).abs() < 0.0001, "{x} {z}");
        };
        is(push([0.8, 0.2]), [0.0894, 0.0224]);
        is(push([-0.5, 0.5]), [-0.0707, 0.0707]);
        is(push([1.2, 0.6]), [MOB_PUSH, PUSH]);
        let player = Body {
            is_mob: false,
            ..spider(2, [0.0; 2])
        };
        is(
            spider(1, [1.2, 0.0]).pushed_by(&player).unwrap(),
            [PUSH, 0.0],
        );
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
        let most = MOST as f64 * MOB_PUSH + 1e-9;
        for (_, [x, z]) in pushes(&sorted(&bodies)) {
            assert!(x.hypot(z) <= most);
        }
    }
}
