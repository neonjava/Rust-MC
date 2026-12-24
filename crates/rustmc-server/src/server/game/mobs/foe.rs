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
use crate::server::game::health::{Cause, takes_damage};
use crate::server::game::stride::kept;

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
/// How fast a throw goes up, and what a player still has of that after a tick.
const HIGHEST_THROW: f64 = 0.4;
const THROWN_UP: f64 = 0.314;

/// Where a foe stands, and how large it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct FoeBody {
    pub feet: [f64; 3],
    pub half_width: f64,
    pub height: f64,
}

impl Game {
    /// The body of a foe that lives and can be hurt.
    pub(in crate::server::game) fn body_of(&self, foe: Foe) -> Option<FoeBody> {
        let (feet, (half_width, height)) = match foe {
            Foe::Player(id) => {
                let player = self.players.get(&id)?;
                let can_hurt = !player.health.dead && takes_damage(player.game_mode);
                can_hurt.then_some((player.position, (PLAYER_HALF_WIDTH, PLAYER_HEIGHT)))?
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

    /// Hurts a foe by the horns of the animal `attacker`, which throws it back by `push`
    /// along x and z.
    pub(in crate::server::game) fn ram_foe(
        &mut self,
        foe: Foe,
        damage: f32,
        (attacker, name): ((i32, [f64; 3]), &'static str),
        push: [f64; 2],
    ) {
        if let Foe::Player(id) = foe {
            // Clients are told how fast they still are after a tick on the ground.
            let [x, z] = push.map(|part| part * kept(true));
            let thrown = Some([x, THROWN_UP, z]);
            let ((entity_id, from), cause) = (attacker, Cause::Mob(name));
            self.damage_player_from_entity(id, damage, entity_id, from, thrown, cause);
            return;
        }
        if !self.strike_foe(foe, damage, (attacker, name), BLOW) {
            return;
        }
        let body = match foe {
            Foe::Animal(id) => self.animals.get_mut(&id).map(|animal| {
                animal.mind.jolted = true;
                (&mut animal.velocity, &mut animal.on_ground)
            }),
            Foe::Monster(id) => self.monsters.get_mut(&id).map(|mob| {
                mob.mind.jolted = true;
                (&mut mob.velocity, &mut mob.on_ground)
            }),
            Foe::Player(_) => None,
        };
        if let Some((velocity, on_ground)) = body {
            *velocity = [
                velocity[0] * HALF + push[0],
                HIGHEST_THROW,
                velocity[2] * HALF + push[1],
            ];
            *on_ground = false;
        }
    }

    /// Hurts a foe by a blow from the animal `attacker`, which is called `name` and
    /// pushes with `force`. A monster may turn on it.
    pub(in crate::server::game) fn strike_foe(
        &mut self,
        foe: Foe,
        damage: f32,
        (attacker, name): ((i32, [f64; 3]), &'static str),
        force: f64,
    ) -> bool {
        match foe {
            Foe::Player(id) => {
                let (entity_id, from) = attacker;
                let cause = Cause::Mob(name);
                self.damage_player_from_entity(id, damage, entity_id, from, None, cause)
            }
            Foe::Animal(id) => self.strike_animal(id, damage, attacker, force, false),
            Foe::Monster(id) => {
                let hurts = self.strike_monster(id, damage, attacker, force, false);
                if hurts && let Some(mob) = self.monsters.get_mut(&id) {
                    mob.turn_on(attacker.0);
                }
                hurts
            }
        }
    }
}
