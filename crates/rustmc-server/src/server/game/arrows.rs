//! Arrows, whoever shot them.
//!
//! Why: skeletons and players shoot the same arrows, which hit whatever is in
//! their way.
//! Done: flight through air and water, hits on players, animals and monsters with
//! damage, push and critical hits, bouncing off those who cannot be hurt, sticking
//! in blocks, falling when the block is gone, picking up, vanishing after a minute
//! in a block, and arrows in the entity files.
//! TODO: the effects of tipped and spectral arrows; fire; targets, buttons and
//! bells that arrows ring; arrows that show in the body they hit; monsters that
//! fight back when another one shot them.
//!
//! Sources: shots at cows, zombies and players, and arrows followed tick by tick,
//! on the official Java 26.3 server (docs/provenance/bows.md).

pub(super) mod bow;
pub(super) mod flight;
pub(super) mod show;

use super::block_sounds::Faller;
use super::game_rules::GameRule;
use super::splashes::Dip;
use std::collections::BTreeMap;

use super::Game;
use super::combat::{Push, SoundSource};
use super::dying::{Beast, Cause, How, Who};
use super::effects::{Effect, EffectKind};
use super::entity_files::{ChunkPos, Kept};
use super::explosion::blast::damage_to_player;
use super::harm::Striker;
use super::health::is_in_void;
use super::movement::room::Room;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::storage::arrows::{Pickup, SavedArrow, new_arrow_tags};
use crate::storage::entities::Placed;
use crate::storage::nbt::Tag;

/// Ticks an arrow stays in a block before it vanishes.
const STAYS: i16 = 1_200;
/// Ticks it trembles after it hit a block; it cannot be taken so long.
const SHAKE: u8 = 7;
/// How it pushes who it hits, the same at any speed.
const PUSH: f64 = 0.4;
/// Half the width, and half the height, of an arrow.
const HALF_SIZE: f64 = 0.25;
/// How far from its shooter an arrow has to be before it can hit them.
const LEFT_BEHIND: f64 = 1.0;
/// Ticks between two updates of one that flies; clients move it in between.
const UPDATE_INTERVAL: u32 = 20;
/// `Game Event` that lets the shooter hear that they hit a player.
const HIT_PLAYER_EVENT: u8 = 6;

/// Who shot an arrow.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Shooter {
    pub entity_id: i32,
    pub uuid: [u8; 16],
    /// For the message when somebody dies of it.
    pub who: Who,
    pub is_player: bool,
}

/// An arrow as it leaves the bow.
#[derive(Debug, Clone)]
pub(super) struct Shot {
    pub shooter: Shooter,
    pub from: [f64; 3],
    pub velocity: [f64; 3],
    /// Damage for each block per tick of its speed.
    pub damage: f64,
    pub is_critical: bool,
    /// What it does to a player besides hurting, for how many ticks.
    pub effect: Option<(EffectKind, u32)>,
    pub stack: ItemStack,
    pub pickup: Pickup,
}

/// One arrow in the world.
#[derive(Debug, Clone)]
pub(super) struct Arrow {
    entity_id: i32,
    is: SavedArrow,
    /// Not known for one from a file.
    shooter: Option<Shooter>,
    /// What it does to a player besides hurting, for how many ticks.
    effect: Option<(EffectKind, u32)>,
    /// Whether it was far enough from its shooter to hit them.
    left_shooter: bool,
    /// Ticks it flew since it was shot or loaded.
    flown: u32,
    /// It waits for one tick, as what appears while the mobs move does.
    waits: bool,
    /// Its place or speed is news to those who see it.
    moved: bool,
    /// Its look is.
    changed: bool,
    saved_in: Option<ChunkPos>,
}

impl Kept for Arrow {
    fn uuid(&self) -> [u8; 16] {
        self.is.placed.uuid
    }

    fn position(&self) -> [f64; 3] {
        self.is.placed.position
    }

    fn saved_in(&mut self) -> &mut Option<ChunkPos> {
        &mut self.saved_in
    }

    fn tag(&self) -> Option<Tag> {
        Some(self.is.tag())
    }
}

impl Arrow {
    /// What it takes from who it hits, in whole points: more the faster it is.
    fn damage(&self, critical_part: impl FnOnce(u32) -> u32) -> f32 {
        let speed = self.is.placed.velocity.iter().map(|v| v * v).sum::<f64>();
        let damage = (speed.sqrt() * self.is.damage).ceil() as u32;
        let more = if self.is.is_critical {
            critical_part(damage / 2 + 2)
        } else {
            0
        };
        (damage + more) as f32
    }

    fn turn(&mut self) {
        (self.is.yaw, self.is.pitch) = flight::angles(self.is.placed.velocity);
    }

    /// Whether a player with their feet at `feet` can reach it.
    fn is_in_reach(&self, feet: [f64; 3]) -> bool {
        use super::drops::{PICKUP_REACH_HORIZONTAL, PICKUP_REACH_VERTICAL};
        let sideways = super::blocks::PLAYER_WIDTH / 2.0 + PICKUP_REACH_HORIZONTAL + HALF_SIZE;
        let [x, y, z]: [f64; 3] = std::array::from_fn(|axis| self.position()[axis] - feet[axis]);
        let top = super::blocks::PLAYER_HEIGHT + PICKUP_REACH_VERTICAL;
        x.abs() <= sideways
            && z.abs() <= sideways
            && (-(PICKUP_REACH_VERTICAL + HALF_SIZE * 2.0)..=top).contains(&y)
    }
}

/// Somebody an arrow or a bottle can hit.
#[derive(Debug, Clone, Copy)]
pub(super) enum Victim {
    Player(ConnectionId),
    Animal(i32),
    Monster(i32),
}

pub(super) struct Body {
    pub who: Victim,
    pub entity_id: i32,
    pub room: Room,
}

impl Body {
    pub fn is_near(&self, point: [f64; 3], reach: f64) -> bool {
        is_near(&self.room, point, reach)
    }
}

/// What became of an arrow in a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    Stays,
    Vanishes,
}

impl Game {
    /// Lets an arrow fly. Returns its entity number.
    pub(super) fn shoot_arrow(&mut self, shot: Shot) -> Option<i32> {
        self.arrow_type(shot.stack.item())?;
        let mut uuid = [0u8; 16];
        random_bytes(&mut uuid).ok()?;
        let (yaw, pitch) = flight::angles(shot.velocity);
        let arrow = SavedArrow {
            placed: Placed {
                uuid,
                position: shot.from,
                velocity: shot.velocity,
                on_ground: false,
            },
            yaw,
            pitch,
            stack: shot.stack,
            damage: shot.damage,
            is_critical: shot.is_critical,
            is_stuck: false,
            shake: 0,
            pickup: shot.pickup,
            life: 0,
            other: new_arrow_tags(Some(shot.shooter.uuid)),
        };
        let entity_id = self.add_arrow(arrow, None);
        let mut arrow = self.arrows.remove(&entity_id)?;
        arrow.waits = !shot.shooter.is_player;
        arrow.shooter = Some(shot.shooter);
        arrow.effect = shot.effect;
        arrow.left_shooter = false;
        self.entity_work.note(entity_id, arrow.chunk());
        // Everybody sees it where it leaves the bow.
        self.show_arrow(&mut arrow);
        self.arrows.insert(entity_id, arrow);
        Some(entity_id)
    }

    /// Puts an arrow into the world, for example from a file.
    pub(super) fn add_arrow(&mut self, arrow: SavedArrow, saved_in: Option<ChunkPos>) -> i32 {
        let entity_id = self.take_entity_id();
        let arrow = Arrow {
            entity_id,
            is: arrow,
            shooter: None,
            effect: None,
            left_shooter: true,
            flown: 0,
            waits: false,
            moved: false,
            changed: false,
            saved_in,
        };
        self.arrows.insert(entity_id, arrow);
        entity_id
    }

    /// Everybody an arrow can hit now.
    pub(super) fn arrow_victims(&self) -> Vec<Body> {
        let players = self.players.iter().filter_map(|(id, player)| {
            let there = !player.health.dead && player.game_mode != GameMode::Spectator;
            let half_width = super::blocks::PLAYER_WIDTH / 2.0;
            there.then(|| Body {
                who: Victim::Player(*id),
                entity_id: player.entity_id,
                room: Room::of_body(player.position, half_width, player.health.body.height()),
            })
        });
        let animals = self.animals.iter().filter(|(_, animal)| animal.is_alive());
        let animals = animals.map(|(id, animal)| {
            let (half_width, height) = animal.bounds();
            Body {
                who: Victim::Animal(*id),
                entity_id: *id,
                room: Room::of_body(animal.position, half_width, height),
            }
        });
        let monsters = self.monsters.iter().filter(|(_, mob)| mob.is_alive());
        let monsters = monsters.map(|(id, mob)| {
            let (half_width, height) = mob.bounds();
            Body {
                who: Victim::Monster(*id),
                entity_id: *id,
                room: Room::of_body(mob.position, half_width, height),
            }
        });
        players.chain(animals).chain(monsters).collect()
    }

    /// One tick of every arrow.
    pub(super) fn tick_arrows(&mut self) {
        if self.arrows.is_empty() {
            return;
        }
        let mut victims = None;
        let mut watched = BTreeMap::new();
        let ids: Vec<i32> = self.arrows.keys().copied().collect();
        for id in ids {
            let Some(mut arrow) = self.arrows.remove(&id) else {
                continue;
            };
            let chunk = arrow.chunk();
            if !self.is_watched(chunk, &mut watched) {
                self.show_arrow(&mut arrow);
                self.arrows.insert(id, arrow);
                continue;
            }
            self.entity_work.note_age(chunk);
            let fate = if arrow.is.is_stuck {
                self.rest_arrow(&mut arrow)
            } else if std::mem::take(&mut arrow.waits) {
                Fate::Stays
            } else {
                let victims = victims.get_or_insert_with(|| self.arrow_victims());
                self.fly_arrow(&mut arrow, victims)
            };
            let next = arrow.chunk();
            if fate == Fate::Vanishes || is_in_void(arrow.position()[1]) {
                self.entity_work.note_gone(id, &mut arrow);
                self.hide_arrow(id);
                continue;
            }
            if next != chunk {
                self.entity_work.note_crossing(id, chunk, next);
            }
            self.show_arrow(&mut arrow);
            self.arrows.insert(id, arrow);
        }
    }

    /// One tick of an arrow that sticks in a block.
    fn rest_arrow(&mut self, arrow: &mut Arrow) -> Fate {
        arrow.is.shake = arrow.is.shake.saturating_sub(1);
        arrow.is.life = arrow.is.life.saturating_add(1);
        if arrow.is.life >= STAYS {
            return Fate::Vanishes;
        }
        if !self.has_hold(arrow.position()) {
            arrow.is.is_stuck = false;
            arrow.is.life = 0;
            arrow.is.placed.velocity = [0.0; 3];
            (arrow.moved, arrow.changed) = (true, true);
            self.entity_work.note(arrow.entity_id, arrow.chunk());
            return Fate::Stays;
        }
        if arrow.is.shake > 0 || arrow.is.pickup == Pickup::Nobody {
            return Fate::Stays;
        }
        let near: Vec<ConnectionId> = self
            .players
            .iter()
            .filter(|(_, player)| {
                !player.health.dead
                    && player.game_mode != GameMode::Spectator
                    && arrow.is_in_reach(player.position)
            })
            .map(|(id, _)| *id)
            .collect();
        if near.into_iter().any(|id| self.take_arrow(id, arrow)) {
            Fate::Vanishes
        } else {
            Fate::Stays
        }
    }

    /// Whether a block is still around an arrow that sticks at `position`.
    fn has_hold(&mut self, position: [f64; 3]) -> bool {
        /// A little more than the tip is outside its block.
        const NEAR: f64 = 0.06;
        let [x, y, z] = position;
        let around = Room {
            from: [x - NEAR, y - NEAR, z - NEAR],
            to: [x + NEAR, y + NEAR, z + NEAR],
        };
        self.has_block_in(&around)
    }

    /// Gives an arrow to a player. Returns whether they took it.
    fn take_arrow(&mut self, id: ConnectionId, arrow: &Arrow) -> bool {
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        let creative = player.game_mode == GameMode::Creative;
        if arrow.is.pickup == Pickup::Everybody {
            let before = player.slots();
            let left = player.inventory.grant_item(arrow.is.stack.clone());
            if left != Ok(0) && !creative {
                return false;
            }
            player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        } else if !creative {
            return false;
        }
        let taker = player.entity_id;
        self.show_taken(arrow.entity_id, taker, 1);
        true
    }

    /// One tick of an arrow in the air.
    fn fly_arrow(&mut self, arrow: &mut Arrow, victims: &[Body]) -> Fate {
        arrow.flown = arrow.flown.saturating_add(1);
        let start = arrow.position();
        let speed = arrow.is.placed.velocity;
        let mut end: [f64; 3] = std::array::from_fn(|axis| start[axis] + speed[axis]);
        let block = self.first_block_on_line(start, end);
        if let Some((_, behind)) = block {
            end = flight::point_on(start, end, behind);
        }
        if !arrow.left_shooter {
            let shooter = arrow.shooter.as_ref().map(|shooter| shooter.entity_id);
            arrow.left_shooter = !victims
                .iter()
                .any(|body| Some(body.entity_id) == shooter && body.is_near(start, LEFT_BEHIND));
        }
        let own = arrow.shooter.as_ref().map(|shooter| shooter.entity_id);
        let hit = victims
            .iter()
            .filter(|body| arrow.left_shooter || Some(body.entity_id) != own)
            .filter_map(|body| Some((body, flight::hits(&body.room, start, end, arrow.flown)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        // Endermen get out of the way, and it flies on.
        let hit = hit.filter(|(body, _)| match body.who {
            Victim::Monster(id) => self.dodges(id) != Some(true),
            _ => true,
        });
        if let Some((body, behind)) = hit {
            arrow.is.placed.position = flight::point_on(start, end, behind);
            if self.strike(arrow, body) {
                return Fate::Vanishes;
            }
            arrow.is.placed.velocity = flight::slowed(flight::bounced(speed), false);
            arrow.turn();
            arrow.moved = true;
            return Fate::Stays;
        }
        if block.is_some() {
            arrow.is.placed.position = flight::stuck_at(end, speed);
            arrow.is.placed.velocity = [0.0; 3];
            arrow.is.is_stuck = true;
            arrow.is.is_critical = false;
            arrow.is.shake = SHAKE;
            (arrow.moved, arrow.changed) = (true, true);
            self.entity_work.note(arrow.entity_id, arrow.chunk());
            self.play_arrow_hit(end);
            return Fate::Stays;
        }
        let [x, _, z] = end;
        if !self
            .store
            .is_loaded(crate::server::world::view::chunk_of(x, z))
        {
            // It waits at the edge until there is something to fly into.
            return Fate::Stays;
        }
        arrow.is.placed.position = end;
        let was_in = self.is_water_at(start);
        if !was_in && self.is_water_at(end) {
            let dip = Dip {
                speed: flight::slowed(speed, false),
                is_in: true,
                enters: true,
            };
            self.play_splash(Faller::Arrow, end, &dip);
        }
        arrow.is.placed.velocity = flight::slowed(speed, was_in);
        arrow.turn();
        arrow.moved = arrow.flown.is_multiple_of(UPDATE_INTERVAL);
        Fate::Stays
    }

    /// Lets an arrow hit somebody. Returns whether that hurt them.
    fn strike(&mut self, arrow: &Arrow, body: &Body) -> bool {
        let damage = arrow.damage(|most| self.random.next_int_bounded(most));
        let shooter = arrow.shooter.as_ref();
        let by_player = shooter.is_some_and(|shooter| shooter.is_player);
        let attacker = shooter.map_or(arrow.entity_id, |shooter| shooter.entity_id);
        // It pushes away from where it came from.
        let speed = arrow.is.placed.velocity;
        let at = arrow.position();
        let from = std::array::from_fn(|axis| at[axis] - speed[axis]);
        let striker = Striker::archer(attacker, arrow.entity_id, from);
        let hurt = match body.who {
            Victim::Player(_) if by_player && !self.game_rules.is_on(GameRule::Pvp) => false,
            Victim::Player(id) => {
                let damage = if by_player {
                    damage
                } else {
                    damage_to_player(damage, self.difficulty)
                };
                // An arrow of nobody is to blame itself.
                let itself = || {
                    Who::Mob(Beast {
                        kind: "minecraft:arrow",
                        uuid: arrow.is.placed.uuid,
                    })
                };
                let who = shooter.map_or_else(itself, |shooter| shooter.who.clone());
                let cause = Cause::By(How::Arrow, who);
                self.damage_player_from_entity(id, damage, striker, Push::ByMob, cause)
            }
            Victim::Animal(id) => self.strike_animal(id, damage, striker, PUSH, by_player),
            Victim::Monster(id) if self.is_enderman(id) => false,
            Victim::Monster(id) => self.strike_monster(id, damage, striker, PUSH, by_player),
        };
        if !hurt {
            return false;
        }
        if by_player && matches!(body.who, Victim::Player(_)) && attacker != body.entity_id {
            self.tell_hit_player(attacker);
        }
        if let (Victim::Player(id), Some((effect, ticks))) = (body.who, arrow.effect) {
            self.give_effect(id, effect, Effect::plain(ticks));
        }
        self.play_arrow_hit(at);
        true
    }

    /// Lets a shooter hear that they hit a player.
    fn tell_hit_player(&self, shooter: i32) {
        let mut body = vec![HIT_PLAYER_EVENT];
        body.extend(0.0_f32.to_be_bytes());
        if let Some(player) = self.players.values().find(|p| p.entity_id == shooter) {
            player.handle.send(Outgoing::Packet(Packet {
                id: clientbound::GAME_EVENT,
                body,
            }));
        }
    }

    fn play_arrow_hit(&mut self, at: [f64; 3]) {
        let pitch = 1.2 / (self.random.next_float() * 0.2 + 0.9);
        let sound = "minecraft:entity.arrow.hit";
        self.play_sound(SoundSource::Neutral, at, sound, 1.0, pitch);
    }
}

/// Whether `point` is no farther than `reach` from `room` on any axis.
fn is_near(room: &Room, point: [f64; 3], reach: f64) -> bool {
    (0..3).all(|axis| (room.from[axis] - reach..=room.to[axis] + reach).contains(&point[axis]))
}
