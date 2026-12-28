//! Bottles that fly and break: what a splash does to those around it.
//!
//! Why: witches fight with them only, and a splash that ends at a wall of air would
//! make standing back useless.
//! Done: the flight, what a bottle breaks on, effects by the distance between the
//! bodies, healing, harm with its push, poison for mobs, and the packets.
//! TODO: bottles thrown by players and dispensers, lingering ones, bottles of water;
//! the other lasting effects on mobs, and the swirls and saved time of their poison;
//! bottles in the world's files.
//!
//! Sources: bottles followed tick by tick and dropped at known distances on the
//! official Java 26.3 server (docs/provenance/witches.md).

use std::collections::BTreeMap;
use std::sync::Arc;

use super::Game;
use super::arrows::flight::{angles, hits, point_on, wider_by};
use super::arrows::{Body, Victim};
use super::combat::entity_motion_packet;
use super::dying::Beast;
use super::effects::{Effect, EffectKind};
use super::entity_files::ChunkPos;
use super::explosion::blast::damage_to_player;
use super::harm::Culprit;
use super::harm::mobs::Striker;
use super::health::{is_in_void, takes_damage};
use super::movement::room::Room;
use super::potions::{Potion, bottle_of};
use super::tracking::FLYING;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::{
    EntitySpawnFields, METADATA_TERMINATOR, RemoveEntitiesPacket, SpawnEntityPacket, angle_to_byte,
};
use crate::protocol::slot::encode_slot;
use crate::server::connection::Outgoing;
use crate::server::world::view::chunk_of;

const SPLASH: &str = "minecraft:splash_potion";
/// What a bottle loses of its height each tick, and what it keeps of its speed.
const GRAVITY: f64 = 0.05;
const IN_AIR: f64 = 0.99;
const IN_WATER: f64 = 0.8;
/// Half its width, and its height.
const HALF_WIDTH: f64 = 0.125;
const HEIGHT: f64 = 0.25;
/// How far a splash goes to the sides, and up and down.
const REACH: f64 = 4.0;
const REACH_UP: f64 = 2.0;
/// An effect that would not last longer than this is none.
const TOO_SHORT: u32 = 20;
/// What the instant potions do from close by.
const HEALING: f32 = 4.0;
const HARM: f32 = 6.0;
/// How hard harm from a bottle pushes mobs away from where it broke.
const PUSH: f64 = 0.4;
/// How far from its thrower it has to be before it can hit them.
const LEFT_BEHIND: f64 = 1.0;
/// Ticks between two updates; clients move it in between.
const UPDATE_INTERVAL: u32 = 10;
/// Level events: swirls, those of instant effects, and the sound for both.
const EVENT_SWIRLS: i32 = 2002;
const EVENT_INSTANT_SWIRLS: i32 = 2007;
const EVENT_BREAKS: i32 = 1053;
const EVENT_INSTANT_BREAKS: i32 = 1054;
/// Entity data: the item it shows.
const META_ITEM: u8 = 8;
const TYPE_ITEM: u8 = 7;

/// Who threw a bottle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Thrower {
    pub entity_id: i32,
    pub who: Beast,
}

/// One bottle in the air.
#[derive(Debug, Clone)]
pub(super) struct Bottle {
    entity_id: i32,
    uuid: [u8; 16],
    position: [f64; 3],
    velocity: [f64; 3],
    potion: Potion,
    thrower: Thrower,
    left_thrower: bool,
    flown: u32,
    /// It waits for one tick, as what appears while the mobs move does.
    waits: bool,
}

impl Bottle {
    fn chunk(&self) -> ChunkPos {
        chunk_of(self.position[0], self.position[2])
    }
}

/// How much of a splash gets to `body` from a bottle that broke in `room` after
/// `flown` ticks: 1 at the body, and nothing at the end of its reach.
fn share(room: &Room, body: &Room, flown: u32) -> f64 {
    let gap = |axis: usize, wider: f64| {
        let below = room.from[axis] - body.to[axis];
        let above = body.from[axis] - room.to[axis];
        (below.max(above) - wider).max(0.0)
    };
    let is_in_reach = [REACH, REACH_UP, REACH]
        .into_iter()
        .enumerate()
        .all(|(axis, reach)| gap(axis, 0.0) < reach);
    if !is_in_reach {
        return 0.0;
    }
    let away = (0..3)
        .map(|axis| gap(axis, wider_by(flown)).powi(2))
        .sum::<f64>();
    (1.0 - away.sqrt() / REACH).max(0.0)
}

/// A `whole` amount from a share of a splash, in full points.
fn part_of(whole: f32, share: f64) -> f32 {
    (share * f64::from(whole) + 0.5).floor() as f32
}

impl Game {
    /// Lets a bottle fly from `from`.
    pub(super) fn throw_bottle(
        &mut self,
        potion: Potion,
        thrower: Thrower,
        from: [f64; 3],
        velocity: [f64; 3],
    ) {
        let mut uuid = [0u8; 16];
        if self.ids.entity_type_id(SPLASH).is_none() || random_bytes(&mut uuid).is_err() {
            return;
        }
        let bottle = Bottle {
            entity_id: self.take_entity_id(),
            uuid,
            position: from,
            velocity,
            potion,
            thrower,
            left_thrower: false,
            flown: 0,
            waits: true,
        };
        self.show_bottle(&bottle, false);
        self.bottles.insert(bottle.entity_id, bottle);
    }

    /// One tick of every bottle.
    pub(super) fn tick_bottles(&mut self) {
        if self.bottles.is_empty() {
            return;
        }
        let bodies = self.arrow_victims();
        let mut watched = BTreeMap::new();
        for (id, mut bottle) in std::mem::take(&mut self.bottles) {
            if !self.is_watched(bottle.chunk(), &mut watched) {
                // Nobody is there whom it could reach, and it is in no file.
                self.hide_bottle(id);
                continue;
            }
            if std::mem::take(&mut bottle.waits) {
                self.show_bottle(&bottle, false);
                self.bottles.insert(id, bottle);
                continue;
            }
            let is_broken = self.fly_bottle(&mut bottle, &bodies);
            if is_broken {
                self.splash(&bottle, &bodies);
            }
            if is_broken || is_in_void(bottle.position[1]) {
                self.hide_bottle(id);
                continue;
            }
            self.show_bottle(&bottle, bottle.flown.is_multiple_of(UPDATE_INTERVAL));
            self.bottles.insert(id, bottle);
        }
    }

    /// Moves a bottle on. Returns whether it broke.
    fn fly_bottle(&mut self, bottle: &mut Bottle, bodies: &[Body]) -> bool {
        bottle.flown = bottle.flown.saturating_add(1);
        let start = bottle.position;
        let kept = if self.is_water_at(start) {
            IN_WATER
        } else {
            IN_AIR
        };
        bottle.velocity[1] -= GRAVITY;
        bottle.velocity = bottle.velocity.map(|part| part * kept);
        let mut end = std::array::from_fn(|axis| start[axis] + bottle.velocity[axis]);
        if !self.store.is_loaded(chunk_of(end[0], end[2])) {
            // It waits at the edge until there is something to fly into.
            return false;
        }
        let block = self.first_block_on_line(start, end);
        if let Some((_, behind)) = block {
            end = point_on(start, end, behind);
        }
        let own = bottle.thrower.entity_id;
        bottle.left_thrower |= !bodies
            .iter()
            .any(|body| body.entity_id == own && body.is_near(start, LEFT_BEHIND));
        let hit = bodies
            .iter()
            .filter(|body| bottle.left_thrower || body.entity_id != own)
            .filter_map(|body| hits(&body.room, start, end, bottle.flown))
            .min_by(f64::total_cmp);
        bottle.position = hit.map_or(end, |behind| point_on(start, end, behind));
        hit.is_some() || block.is_some()
    }

    /// What a broken bottle does to everybody around.
    fn splash(&mut self, bottle: &Bottle, bodies: &[Body]) {
        let room = Room::of_body(bottle.position, HALF_WIDTH, HEIGHT);
        for body in bodies {
            let share = share(&room, &body.room, bottle.flown);
            if share <= 0.0 {
                continue;
            }
            for &(effect, strength, ticks) in bottle.potion.effects() {
                if effect.is_instant() {
                    self.splash_at_once(bottle, body, (effect, strength), share);
                    continue;
                }
                let left = (share * f64::from(ticks) + 0.5) as u32;
                match body.who {
                    _ if left <= TOO_SHORT => {}
                    Victim::Player(id) => {
                        let effect_of = Effect {
                            strength,
                            ..Effect::plain(left)
                        };
                        self.give_effect(id, effect, effect_of);
                    }
                    Victim::Animal(id) | Victim::Monster(id) => {
                        // They have no other lasting effects yet.
                        if effect == EffectKind::Poison {
                            self.poison_mob(id, left);
                        }
                    }
                }
            }
        }
        let [x, y, z] = bottle.position.map(|part| part.floor() as i32);
        let is_instant = |(kind, ..): &(EffectKind, u8, u32)| kind.is_instant();
        let events = if bottle.potion.effects().iter().any(is_instant) {
            [EVENT_INSTANT_SWIRLS, EVENT_INSTANT_BREAKS]
        } else {
            [EVENT_SWIRLS, EVENT_BREAKS]
        };
        let color = bottle.potion.color() as i32;
        for (event, data) in events.into_iter().zip([color, 0]) {
            self.broadcast_level_event(event, (x, y, z), data, false);
        }
    }

    /// Heals or hurts somebody by their share of a splash; for the undead it is the
    /// other way round.
    fn splash_at_once(
        &mut self,
        bottle: &Bottle,
        body: &Body,
        (effect, strength): (EffectKind, u8),
        share: f64,
    ) {
        let doubled = f32::from(1u8 << strength);
        let is_undead = match body.who {
            Victim::Monster(id) => {
                let mob = self.monsters.get(&id);
                mob.is_some_and(|mob| mob.kind.is_undead())
            }
            _ => false,
        };
        let heals = (effect == EffectKind::InstantHealth) != is_undead;
        if heals {
            let amount = part_of(HEALING * doubled, share);
            match body.who {
                Victim::Player(id) => {
                    if let Some(player) = self.players.get_mut(&id) {
                        player.health.heal(amount);
                        if player.health.needs_health_sync() {
                            self.send_health(id);
                        }
                    }
                }
                Victim::Animal(id) => self.heal_animal(id, amount),
                Victim::Monster(id) => self.heal_monster(id, amount),
            }
            return;
        }
        let amount = part_of(HARM * doubled, share);
        let Thrower { entity_id, .. } = bottle.thrower;
        let striker = Striker::splasher(entity_id, bottle.entity_id, bottle.position);
        match body.who {
            Victim::Player(id) => {
                let player = self.players.get(&id);
                if player.is_some_and(|player| takes_damage(player.game_mode)) {
                    let culprit = Culprit {
                        who: bottle.thrower.who,
                        entity_id: bottle.thrower.entity_id,
                        missile_id: bottle.entity_id,
                        from: bottle.position,
                    };
                    let amount = damage_to_player(amount, self.difficulty);
                    self.hurt_by_spell(id, amount, &culprit);
                }
            }
            Victim::Animal(id) => {
                self.strike_animal(id, amount, striker, PUSH, false);
            }
            Victim::Monster(id) => {
                // A witch takes no harm from her own bottles.
                let amount = if id == entity_id { 0.0 } else { amount };
                self.strike_monster(id, amount, striker, PUSH, false);
            }
        }
    }

    /// The packets that show a bottle to somebody new.
    fn bottle_packets(&self, bottle: &Bottle) -> Option<[Packet; 2]> {
        let (yaw, pitch) = angles(bottle.velocity);
        let spawn = SpawnEntityPacket::new(EntitySpawnFields {
            entity_id: bottle.entity_id,
            uuid: bottle.uuid,
            entity_type: self.ids.entity_type_id(SPLASH)?.try_into().ok()?,
            position: bottle.position,
            pitch: angle_to_byte(f64::from(pitch)),
            yaw: angle_to_byte(f64::from(yaw)),
            head_yaw: 0,
            data: bottle.thrower.entity_id,
        })
        .ok()?
        .with_velocity(bottle.velocity);
        let mut body = Vec::new();
        spawn.encode_payload(&mut body);
        let mut data = Vec::with_capacity(16);
        put_varint(bottle.entity_id as u32, &mut data);
        data.extend([META_ITEM, TYPE_ITEM]);
        let stack = bottle_of(&self.items, SPLASH, bottle.potion)?;
        encode_slot(&Some(stack), &self.ids, &self.dynamic_ids, &mut data).ok()?;
        data.push(METADATA_TERMINATOR);
        Some([
            Packet {
                id: clientbound::ADD_ENTITY,
                body,
            },
            Packet {
                id: clientbound::SET_ENTITY_DATA,
                body: data,
            },
        ])
    }

    /// Shows a bottle to those who begin to see it, and where it is if that `is_due`.
    fn show_bottle(&mut self, bottle: &Bottle, is_due: bool) {
        let id = bottle.entity_id;
        let spawn = self.bottle_packets(bottle);
        let spawn = spawn.map(|packets| packets.map(Arc::new));
        let (yaw, pitch) = angles(bottle.velocity);
        let news = is_due.then(|| {
            [
                super::arrows::show::position_packet(id, bottle.position, (yaw, pitch)),
                entity_motion_packet(id, bottle.velocity),
            ]
            .map(Arc::new)
        });
        for viewer in self.players.values_mut() {
            let visible = viewer.is_shown(bottle.position, FLYING);
            let known = viewer.seen.contains(&id);
            if visible && !known {
                if let Some(packets) = &spawn {
                    viewer.handle.send(Outgoing::Together(packets.to_vec()));
                }
                viewer.seen.insert(id);
            } else if !visible && known {
                viewer.seen.remove(&id);
                viewer.handle.send(Outgoing::Packet(removal(id)));
            } else if visible {
                for packet in news.iter().flatten() {
                    viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
                }
            }
        }
    }

    fn hide_bottle(&mut self, id: i32) {
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&id) {
                viewer.handle.send(Outgoing::Packet(removal(id)));
            }
        }
    }
}

fn removal(entity_id: i32) -> Packet {
    let mut body = Vec::new();
    RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
    Packet {
        id: clientbound::REMOVE_ENTITIES,
        body,
    }
}

#[cfg(test)]
mod tests;
