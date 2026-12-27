//! Mobs that stand in each other, or in a player, push themselves apart.
//!
//! Why: without it a herd becomes a single cow with many heads, and a zombie
//! stands inside the player it hits.
//! Done: pushes between mobs and by players, with the stronger one very near to a player,
//! and a limit for dense crowds.
//! Players are not pushed here: their own clients do that.
//! Who has too many others in the same place is hurt (`max_entity_cramming`).
//! TODO: why the official server pushes harder there is unknown, so where that ends is only
//! as exact as our measurements.
//!
//! Sources: 42 pairs of mobs at set distances, six cows put into one place, and zombies,
//! endermen, wolves, drowned and cave spiders at a player who stands still, on the official
//! 26.3 server (docs/provenance/mob-behaviour.md).

use crate::server::game::game_rules::GameRule;
use std::collections::{BTreeMap, HashMap};

use super::super::Game;
use super::super::harm::Hazard;
use super::super::harm::mobs::Source;
use super::super::health::takes_damage;
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;

/// How far a push moves a mob in its first tick, along the longer side of the gap.
/// It is weaker for bodies less than a block apart.
const PUSH: f64 = 0.05;
/// Two mobs push each other twice in a tick, once in the turn of each.
const MOB_PUSH: f64 = 2.0 * PUSH;
/// A player pushes a mob so much more, whatever the gap is, if that is smaller than this.
/// It is wider for cave spiders, whose half width is the smallest above `NARROW`.
const CLOSE_PUSH: f64 = 0.0394;
const CLOSE: f64 = 0.3;
const CLOSE_CRAWLER: f64 = 0.52;
const NARROW: f64 = 0.3;
const CRAWLER: f64 = 0.35;
/// Length of the sides of the cells that bodies are sorted into, wider than any
/// of these mobs.
const CELL: f64 = 2.0;
/// How many others push one mob at most in a tick.
const MOST: usize = 8;
/// What a crowd does to one that is squeezed, in one of how many ticks.
const SQUEEZE: f32 = 6.0;
const SQUEEZE_CHANCE: u32 = 4;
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

/// The bodies near `body` other than itself.
fn others<'a>(cells: &'a Cells, body: &'a Body) -> impl Iterator<Item = &'a Body> {
    let [x, z] = cell_of(body.feet);
    (x - 1..=x + 1)
        .flat_map(move |x| (z - 1..=z + 1).map(move |z| [x, z]))
        .filter_map(|cell| cells.get(&cell))
        .flatten()
        .filter(|other| other.id != body.id)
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
        let is_crawler = self.half_width > NARROW && self.half_width <= CRAWLER;
        let close = if is_crawler { CLOSE_CRAWLER } else { CLOSE };
        let more = if !other.is_mob && longer < close {
            CLOSE_PUSH
        } else {
            0.0
        };
        let push = (most * longer.sqrt().min(1.0) + more) / longer;
        Some([dx * push, dz * push])
    }
}

/// How each mob is pushed.
fn pushes(cells: &Cells) -> Vec<(i32, [f64; 2])> {
    let mut all = Vec::new();
    for bodies in cells.values() {
        for body in bodies.iter().filter(|body| body.is_mob) {
            let mut near = others(cells, body)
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

/// Whether `most` others or more, without the `dead`, are in the same place as
/// `body`.
fn is_squeezed(cells: &Cells, body: &Body, most: usize, dead: &[i32]) -> bool {
    others(cells, body)
        .filter(|other| body.pushed_by(other).is_some() && !dead.contains(&other.id))
        .take(most)
        .count()
        >= most
}

impl Game {
    /// Hurts who has too many others in the same place.
    fn hurt_the_squeezed(&mut self, cells: &Cells) {
        let most = self.game_rules.count(GameRule::MaxEntityCramming) as usize;
        let all: usize = cells.values().map(Vec::len).sum();
        if most == 0 || all <= most {
            return;
        }
        // One after another: who dies makes room for the rest.
        let mut dead = Vec::new();
        for body in cells.values().flatten() {
            if self.random.next_int_bounded(SQUEEZE_CHANCE) == 0
                && is_squeezed(cells, body, most, &dead)
                && self.squeeze(body)
            {
                dead.push(body.id);
            }
        }
    }

    /// Hurts one of a crowd. Returns whether it died.
    fn squeeze(&mut self, body: &Body) -> bool {
        let source = Source::World(Hazard::Cramming);
        if self.animals.contains_key(&body.id) {
            return self.hurt_animal(body.id, SQUEEZE, source) == Some(true);
        }
        if self.monsters.contains_key(&body.id) {
            return self.hurt_monster(body.id, SQUEEZE, source) == Some(true);
        }
        let mut players = self.players.iter();
        let Some((&id, player)) = players.find(|(_, player)| player.entity_id == body.id) else {
            return false;
        };
        if takes_damage(player.game_mode) {
            self.hurt_by_world(id, SQUEEZE, Hazard::Cramming);
        }
        self.players
            .get(&id)
            .is_none_or(|player| player.health.dead)
    }

    /// Pushes the mobs that players see apart.
    pub(in crate::server::game) fn push_mobs_apart(&mut self) {
        let mut watched = BTreeMap::new();
        let mut cells = Cells::new();
        let mut add = |body: Body| cells.entry(cell_of(body.feet)).or_default().push(body);
        let animals = self.animals.values().filter(|animal| animal.is_alive());
        let animals = animals.map(|animal| (animal.entity_id, animal.position, animal.bounds()));
        let monsters = self.monsters.values().filter(|mob| mob.is_alive());
        let monsters = monsters.map(|mob| (mob.entity_id, mob.position, mob.bounds()));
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
        self.shove(&pushes(&cells));
        self.hurt_the_squeezed(&cells);
    }

    /// Gives mobs the speed of their pushes, which players are told at once.
    pub(in crate::server::game) fn shove(&mut self, pushes: &[(i32, [f64; 2])]) {
        for (id, [x, z]) in pushes {
            let (velocity, jolted) = match self.animals.get_mut(id) {
                Some(animal) => (&mut animal.velocity, &mut animal.mind.jolted),
                None => match self.monsters.get_mut(id) {
                    Some(mob) => (&mut mob.velocity, &mut mob.mind.jolted),
                    None => continue,
                },
            };
            velocity[0] += x;
            velocity[2] += z;
            *jolted = true;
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
    fn a_player_pushes_harder_from_very_near() {
        let push = |half_width, gap, is_mob| {
            let other = Body {
                is_mob,
                ..cow(2, 0.0)
            };
            let mob = Body {
                half_width,
                ..cow(1, gap)
            };
            mob.pushed_by(&other).expect("they overlap")[0]
        };
        let plain = |gap: f64| PUSH * gap.sqrt();
        // An enderman and a cave spider.
        for (half_width, near, far) in [(0.3, 0.25, 0.35), (0.35, 0.45, 0.6)] {
            assert!((push(half_width, near, false) - plain(near) - CLOSE_PUSH).abs() < 1e-9);
            assert!((push(half_width, far, false) - plain(far)).abs() < 1e-9);
            assert!((push(half_width, near, true) - MOB_PUSH * near.sqrt()).abs() < 1e-9);
        }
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

    #[test]
    fn a_crowd_squeezes_from_the_number_of_the_game_rule_on() {
        let four: Vec<Body> = (1..=4).map(|id| cow(id, 0.5)).collect();
        assert!(is_squeezed(&sorted(&four), &four[0], 3, &[]));
        assert!(!is_squeezed(&sorted(&four), &four[0], 3, &[2]));
        assert!(!is_squeezed(&sorted(&four[1..]), &four[1], 3, &[]));
        // Beside it, not in it.
        assert!(!is_squeezed(
            &sorted(&[cow(1, 0.0), cow(2, 1.5)]),
            &cow(1, 0.0),
            1,
            &[]
        ));
    }
}
