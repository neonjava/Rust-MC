//! Whom a mob fights: a player, an animal or a monster.
//!
//! Why: wolves bite all three, and what they bite may turn on them; each of them is
//! kept and hurt in its own way.
//! Done: finding a foe by its entity, where it is, blows at it, and throws by horns.
//! TODO: golems, which will fight monsters in the same way.
//!
//! Sources: wolves among ten kinds of monsters on the official 26.3 server
//! (docs/provenance/wolves.md).

use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::blocks::PLAYER_HEIGHT;
use crate::server::game::combat::Push;
use crate::server::game::dying::{Beast, Cause, How, Who};
use crate::server::game::harm::Striker;
use crate::server::game::health::takes_damage;

/// Half the width of a player.
pub(in crate::server::game) const PLAYER_HALF_WIDTH: f64 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Foe {
    Player(ConnectionId),
    Animal(i32),
    Monster(i32),
}

/// The push of the blow that comes before a throw, and the share of it that is left.
const BLOW: f64 = 0.4;
const HALF: f64 = 0.5;
/// How fast a throw goes up.
const HIGHEST_THROW: f64 = 0.4;

/// How high the face is, as a part of the height.
const FACE: f64 = 0.85;

/// Where a foe stands, and how large it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct FoeBody {
    pub feet: [f64; 3],
    pub half_width: f64,
    pub height: f64,
}

impl FoeBody {
    /// Where others look at it.
    pub fn face(&self) -> [f64; 3] {
        let [x, y, z] = self.feet;
        [x, y + self.height * FACE, z]
    }

    /// Its lowest and its highest corner.
    fn corners(&self) -> [[f64; 3]; 2] {
        let ([x, y, z], half) = (self.feet, self.half_width);
        [
            [x - half, y, z - half],
            [x + half, y + self.height, z + half],
        ]
    }

    /// How far the nearest part of it is from `point`.
    pub fn away_from(&self, point: [f64; 3]) -> f64 {
        let [low, high] = self.corners();
        let nearest = (0..3).map(|axis| point[axis].clamp(low[axis], high[axis]));
        let squares = nearest.zip(point).map(|(near, part)| (near - part).powi(2));
        squares.sum::<f64>().sqrt()
    }

    /// Whether its feet are within `reach` of `point`.
    pub fn is_within(&self, point: [f64; 3], reach: f64) -> bool {
        let squares = (0..3).map(|axis| (self.feet[axis] - point[axis]).powi(2));
        squares.sum::<f64>() < reach * reach
    }

    /// Whether it touches `other` with `more` room on each side of it.
    pub fn touches(&self, other: &Self, more: [f64; 3]) -> bool {
        let ([low, high], [other_low, other_high]) = (self.corners(), other.corners());
        (0..3).all(|axis| {
            low[axis] < other_high[axis] + more[axis] && high[axis] > other_low[axis] - more[axis]
        })
    }
}

impl Game {
    /// The body of a foe that lives and can be hurt.
    pub(in crate::server::game) fn body_of(&self, foe: Foe) -> Option<FoeBody> {
        if let Foe::Player(id) = foe {
            let player = self.players.get(&id)?;
            takes_damage(player.game_mode).then_some(())?;
        }
        self.room_of(foe)
    }

    /// The body of a foe that lives, also of a player whom nothing hurts.
    pub(in crate::server::game) fn room_of(&self, foe: Foe) -> Option<FoeBody> {
        let (feet, (half_width, height)) = match foe {
            Foe::Player(id) => {
                let player = self.players.get(&id).filter(|one| !one.health.dead)?;
                (player.position, (PLAYER_HALF_WIDTH, PLAYER_HEIGHT))
            }
            Foe::Animal(id) => {
                let animal = self.animals.get(&id).filter(|animal| animal.is_alive())?;
                (animal.position, animal.bounds())
            }
            Foe::Monster(id) => {
                let mob = self.monsters.get(&id).filter(|mob| mob.is_alive())?;
                (mob.position, mob.bounds())
            }
        };
        Some(FoeBody {
            feet,
            half_width,
            height,
        })
    }

    /// Who the entity `id` is, if somebody can fight it.
    pub(in crate::server::game) fn foe_called(&self, id: i32) -> Option<Foe> {
        if self.animals.contains_key(&id) {
            return Some(Foe::Animal(id));
        }
        if self.monsters.contains_key(&id) {
            return Some(Foe::Monster(id));
        }
        let mut players = self.players.iter();
        let (id, _) = players.find(|(_, player)| player.entity_id == id)?;
        Some(Foe::Player(*id))
    }

    /// Hurts a foe by the horns of a `goat`, which throws it back by `push`
    /// along x and z.
    pub(in crate::server::game) fn ram_foe(
        &mut self,
        foe: Foe,
        damage: f32,
        (goat, who): (Striker, Beast),
        push: [f64; 2],
    ) {
        if let Foe::Player(id) = foe {
            let thrown = Push::Thrown([push[0], HIGHEST_THROW, push[1]]);
            let cause = Cause::By(How::Blow, Who::Mob(who));
            self.damage_player_from_entity(id, damage, goat, thrown, cause);
            return;
        }
        if !self.strike_foe(foe, damage, (goat, who), BLOW) {
            return;
        }
        let body = match foe {
            Foe::Animal(id) => self.animals.get_mut(&id).map(|animal| {
                animal.mind.jolted = true;
                &mut animal.velocity
            }),
            Foe::Monster(id) => self.monsters.get_mut(&id).map(|mob| {
                mob.mind.jolted = true;
                &mut mob.velocity
            }),
            Foe::Player(_) => None,
        };
        if let Some(velocity) = body {
            *velocity = [
                velocity[0] * HALF + push[0],
                HIGHEST_THROW,
                velocity[2] * HALF + push[1],
            ];
        }
    }

    /// Hurts a foe by a blow from the mob `striker`, which is `who` and
    /// pushes with `force`. A monster may turn on it.
    pub(in crate::server::game) fn strike_foe(
        &mut self,
        foe: Foe,
        damage: f32,
        (striker, who): (Striker, Beast),
        force: f64,
    ) -> bool {
        match foe {
            Foe::Player(id) => {
                let cause = Cause::By(How::Blow, Who::Mob(who));
                self.damage_player_from_entity(id, damage, striker, Push::ByMob, cause)
            }
            Foe::Animal(id) => self.strike_animal(id, damage, striker, force, false),
            Foe::Monster(id) => {
                let hurts = self.strike_monster(id, damage, striker, force, false);
                // An animal that strikes is not kept among the others meanwhile.
                let is_monster = self.monsters.contains_key(&striker.id);
                let biter = if is_monster {
                    Foe::Monster
                } else {
                    Foe::Animal
                };
                if hurts && let Some(mob) = self.monsters.get_mut(&id) {
                    mob.turn_on(biter(striker.id));
                }
                hurts
            }
        }
    }
}
