//! What an explosion does to bodies: players, animals, monsters, items on the
//! ground and experience orbs.
//!
//! Why: a wall has to protect who stands behind it, also when the explosion
//! breaks that wall, so bodies are hit before any block goes.
//! Done: damage and push by distance and by how much of the body the explosion
//! reaches; damage to players by difficulty; items and orbs destroyed.
//! TODO: pushing arrows and falling blocks; the smaller body of a sneaking
//! player; no push for players who fly in Creative.
//!
//! Sources: minecraft.wiki `Explosion` (damage and exposure); damage and push of
//! 365 bodies on the official 26.3 server (docs/provenance/explosions.md).

use crate::server::game::combat::Push;
use crate::server::game::harm::Striker;
use std::collections::HashMap;

use super::shapes::Shapes;
use super::{BlockPos, Game};
use crate::server::connection::ConnectionId;
use crate::server::game::blocks::{PLAYER_HEIGHT, PLAYER_WIDTH};
use crate::server::game::combat::Difficulty;
use crate::server::game::drops::{ITEM_EYE_HEIGHT, ITEM_HALF_SIZE};
use crate::server::game::dying::{Beast, Cause, How, Who};
use crate::server::game::movement::room::Room;
use crate::server::game::reach::eye_height;
use crate::server::game::xp::{ORB_EYE_HEIGHT, ORB_SIZE};
use crate::server::join::GameMode;

/// Full damage is this for each block of the reach, and one more.
const DAMAGE_PER_BLOCK: f64 = 7.0;
/// Items that explosions push but do not destroy.
const BLAST_PROOF_ITEM: &str = "minecraft:nether_star";

/// An explosion, as bodies feel it.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) struct Blast {
    pub center: [f64; 3],
    pub power: f32,
    /// The entity that exploded, and how messages name it.
    pub source: i32,
    pub who: Beast,
}

/// The room a body takes up.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) struct Body {
    pub feet: [f64; 3],
    pub width: f64,
    pub height: f64,
    /// Above the feet; the push goes from the explosion to here.
    pub eye_height: f64,
}

/// What a body takes from an explosion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Hit {
    pub damage: f32,
    pub push: [f64; 3],
}

impl Body {
    /// The points of the body the explosion may reach: a grid with at least two
    /// for every block of its size.
    fn points(&self) -> Vec<[f64; 3]> {
        let grid = |size: f64| {
            let step = 1.0 / (2.0 * size + 1.0);
            let last = (1.0 / step).floor() as u32;
            (0..=last).map(move |i| f64::from(i) * step)
        };
        let step = 1.0 / (2.0 * self.width + 1.0);
        // The grid seldom ends at the far side, so it is moved to the middle.
        let shift = (1.0 - (1.0 / step).floor() * step) / 2.0;
        let side = |middle: f64, along: f64| middle + (along - 0.5) * self.width + shift;
        let mut points = Vec::new();
        for x in grid(self.width) {
            for y in grid(self.height) {
                for z in grid(self.width) {
                    points.push([
                        side(self.feet[0], x),
                        self.feet[1] + y * self.height,
                        side(self.feet[2], z),
                    ]);
                }
            }
        }
        points
    }

    /// The share of the points that are not `blocked`.
    fn exposure(&self, mut blocked: impl FnMut([f64; 3]) -> bool) -> f64 {
        let points = self.points();
        let free = points.iter().filter(|point| !blocked(**point)).count();
        free as f64 / points.len() as f64
    }
}

impl Blast {
    /// How far the explosion reaches bodies.
    fn reach(&self) -> f64 {
        f64::from(self.power) * 2.0
    }

    /// What `body` takes, unless it is too far away. `blocked` says whether a
    /// block is in the line from a point to the middle of the explosion.
    pub(super) fn hit(&self, body: &Body, blocked: impl FnMut([f64; 3]) -> bool) -> Option<Hit> {
        let nearness = 1.0 - distance(body.feet, self.center) / self.reach();
        if nearness < 0.0 {
            return None;
        }
        let force = nearness * body.exposure(blocked);
        let damage = (force * force + force) / 2.0 * DAMAGE_PER_BLOCK * self.reach() + 1.0;
        let eyes = [body.feet[0], body.feet[1] + body.eye_height, body.feet[2]];
        let away = distance(eyes, self.center);
        let push = if away > 0.0 {
            std::array::from_fn(|axis| (eyes[axis] - self.center[axis]) / away * force)
        } else {
            [0.0; 3]
        };
        Some(Hit {
            damage: damage as f32,
            push,
        })
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let square: f64 = a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum();
    square.sqrt()
}

/// What `find` gives for the first cell on the line from `start` to `end` where
/// it gives something. It is given a cell and both ends as seen from its corner.
pub(super) fn first_on_line<T>(
    start: [f64; 3],
    end: [f64; 3],
    mut find: impl FnMut(BlockPos, [f64; 3], [f64; 3]) -> Option<T>,
) -> Option<T> {
    let mut cell = start.map(|part| part.floor() as i32);
    let last = end.map(|part| part.floor() as i32);
    let along: [f64; 3] = std::array::from_fn(|axis| end[axis] - start[axis]);
    // How much of the line is behind when it next enters a cell on each axis.
    let mut next: [f64; 3] = std::array::from_fn(|axis| {
        let edge = f64::from(cell[axis]) + if along[axis] > 0.0 { 1.0 } else { 0.0 };
        if along[axis] == 0.0 {
            f64::INFINITY
        } else {
            (edge - start[axis]) / along[axis]
        }
    });
    loop {
        let seen =
            |point: [f64; 3]| std::array::from_fn(|axis| point[axis] - f64::from(cell[axis]));
        let found = find((cell[0], cell[1], cell[2]), seen(start), seen(end));
        if found.is_some() {
            return found;
        }
        // Through an edge it goes along z first, as on the official server.
        let axis = (0..3).fold(0, |least, axis| {
            if next[axis] <= next[least] {
                axis
            } else {
                least
            }
        });
        if cell == last || next[axis] > 1.0 {
            return None;
        }
        cell[axis] += if along[axis] > 0.0 { 1 } else { -1 };
        next[axis] += 1.0 / along[axis].abs();
    }
}

/// Damage to players follows the difficulty.
pub(in crate::server::game) fn damage_to_player(damage: f32, difficulty: Difficulty) -> f32 {
    match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => (damage / 2.0 + 1.0).min(damage),
        Difficulty::Normal => damage,
        Difficulty::Hard => damage * 1.5,
    }
}

/// Who or what is hit.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) enum Target {
    Player(ConnectionId),
    Animal(i32),
    Monster(i32),
    Item(i32),
    Orb(i32),
}

impl Game {
    /// Everything an explosion or lightning can hit.
    pub(in crate::server::game) fn bodies(&self) -> Vec<(Target, Body)> {
        let players = self.players.iter().filter_map(|(id, player)| {
            let body = Body {
                feet: player.position,
                width: PLAYER_WIDTH,
                height: PLAYER_HEIGHT,
                eye_height: eye_height(player.sneaking),
            };
            let there = !player.health.dead && player.game_mode != GameMode::Spectator;
            there.then_some((Target::Player(*id), body))
        });
        let animals = self.animals.iter().map(|(id, animal)| {
            let (half_width, height) = animal.bounds();
            let body = Body {
                feet: animal.position,
                width: half_width * 2.0,
                height,
                eye_height: animal.eye_height(),
            };
            (Target::Animal(*id), body)
        });
        let monsters = self.monsters.iter().map(|(id, monster)| {
            let (half_width, height) = monster.bounds();
            let body = Body {
                feet: monster.position,
                width: half_width * 2.0,
                height,
                eye_height: monster.eye_height(),
            };
            (Target::Monster(*id), body)
        });
        let items = self.drops.iter().map(|(id, item)| {
            let body = Body {
                feet: item.item.position,
                width: ITEM_HALF_SIZE * 2.0,
                height: ITEM_HALF_SIZE * 2.0,
                eye_height: ITEM_EYE_HEIGHT,
            };
            (Target::Item(*id), body)
        });
        let orbs = self.xp_orbs.iter().map(|(id, orb)| {
            let body = Body {
                feet: orb.position,
                width: ORB_SIZE,
                height: ORB_SIZE,
                eye_height: ORB_EYE_HEIGHT,
            };
            (Target::Orb(*id), body)
        });
        players
            .chain(animals)
            .chain(monsters)
            .chain(items)
            .chain(orbs)
            .collect()
    }

    /// Whether no block is in the line between two points, with the shape that
    /// each block has.
    pub(in crate::server::game) fn is_line_free(&mut self, start: [f64; 3], end: [f64; 3]) -> bool {
        self.first_block_on_line(start, end).is_none()
    }

    /// Whether a block reaches into `room`.
    pub(in crate::server::game) fn has_block_in(&mut self, room: &Room) -> bool {
        let (store, tables, tags) = (&self.store, &self.source.tables, &self.block_tags);
        let shapes: &mut Shapes = &mut self.block_shapes;
        let cells = |axis: usize| (room.from[axis].floor() as i32)..=(room.to[axis].floor() as i32);
        // Fences and walls reach half a block into the cell above them.
        let heights = cells(1).start() - 1..=*cells(1).end();
        heights.into_iter().any(|y| {
            cells(0).any(|x| {
                cells(2).any(|z| {
                    let Some(state) = store.block(x, y, z) else {
                        return false;
                    };
                    let Some(key) = tables.state_name(state) else {
                        return false;
                    };
                    let boxes = shapes.of(state, key, tags);
                    boxes
                        .iter()
                        .any(|cuboid| Room::of_block([x, y, z], cuboid).overlaps(room))
                })
            })
        })
    }

    /// The first block in the line between two points, with the shape that each
    /// block has, and how much of the line is behind there, from 0 to 1.
    pub(in crate::server::game) fn first_block_on_line(
        &mut self,
        start: [f64; 3],
        end: [f64; 3],
    ) -> Option<(BlockPos, f64)> {
        let (store, tables, tags) = (&self.store, &self.source.tables, &self.block_tags);
        let shapes: &mut Shapes = &mut self.block_shapes;
        first_on_line(start, end, |cell: BlockPos, start, end| {
            let state = store.block(cell.0, cell.1, cell.2)?;
            let boxes = shapes.of(state, tables.state_name(state)?, tags);
            let met = boxes
                .iter()
                .filter_map(|cuboid| cuboid.met_after(start, end));
            met.min_by(f64::total_cmp).map(|behind| (cell, behind))
        })
    }

    /// Hurts and pushes everything the explosion reaches, as the blocks stand
    /// now. Returns how players are pushed, which their clients are told.
    pub(super) fn blast_bodies(&mut self, blast: &Blast) -> HashMap<ConnectionId, [f64; 3]> {
        let bodies = self.bodies();
        let hits: Vec<(Target, Hit)> = bodies
            .into_iter()
            .filter_map(|(target, body)| {
                let hit = blast.hit(&body, |point| !self.is_line_free(point, blast.center))?;
                Some((target, hit))
            })
            .collect();
        let mut pushed = HashMap::new();
        for (target, Hit { damage, push }) in hits {
            match target {
                Target::Player(id) => {
                    pushed.insert(id, push);
                    let _ = self.damage_player_from_entity(
                        id,
                        damage_to_player(damage, self.difficulty),
                        Striker::explosion(blast.source, blast.center),
                        Push::ByBlast(push),
                        Cause::By(How::Explosion, Who::Mob(blast.who)),
                    );
                }
                Target::Animal(id) => self.blast_animal(id, damage, push, blast),
                Target::Monster(id) => self.blast_monster(id, damage, push, blast),
                Target::Item(id) => {
                    let item = self.drops.get(&id).map(|item| item.item.stack.item());
                    let proof = item == Some(BLAST_PROOF_ITEM);
                    self.blast_item(id, if proof { 0.0 } else { damage }, push);
                }
                Target::Orb(id) => self.blast_orb(id, damage, push),
            }
        }
        pushed
    }
}
