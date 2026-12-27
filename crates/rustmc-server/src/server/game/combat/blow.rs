//! The blows of players: how strong they are, whom they hit, and what others see and
//! hear of them.
//!
//! Why: a weapon that hits as hard ten times a second as once makes every fight a
//! question of who clicks faster.
//! Done: the time a weapon needs between two blows, critical hits, sweeps of swords, the
//! push of sprinting players, their sounds and marks, and how blows wear weapons.
//! TODO: enchantments of weapons; maces, spears and tridents.
//!
//! Sources: blows with a fist, a sword and an axe after different times on the official
//! 26.3 server (docs/provenance/fights.md).

use super::super::animals::decode_attack;
use super::super::attributes::Attribute;
use super::super::dying::{Cause, How, Who};
use super::super::harm::Striker;
use super::super::health::takes_damage;
use super::super::mobs::knocked;
use super::super::mobs::{Foe, FoeBody};
use super::super::particles::{Puff, particles_packet};
use super::super::{Game, GameMode, Player};
use super::{Push, SoundSource, entity_motion_packet};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::server::connection::ConnectionId;
use crate::server::game::blocks::MALFORMED;
use crate::server::game::game_rules::GameRule;
use crate::server::game::reach::eye_position;

/// How a blow pushes, and how much more that of somebody who sprints.
const PUSH: f64 = 0.4;
const SPRINT_PUSH: f64 = 0.5;
/// The share of its damage that a blow right after another one does.
const WEAKEST: f32 = 0.2;
/// The middle of a tick, at which the time between two blows is taken.
const HALF_TICK: f32 = 0.5;
const TICKS_PER_SECOND: f64 = 20.0;
/// Only after more than this part of its time a weapon can do more than hurt.
const STRONG: f32 = 0.9;
const CRITICAL: f32 = 1.5;
/// What a sweep does to those beside the one who is hit.
const SWEEP_DAMAGE: f32 = 1.0;
/// How far around the one who is hit a sweep goes, and how far from who strikes.
const SWEEP_AROUND: [f64; 3] = [1.0, 0.25, 1.0];
const SWEEP_REACH: f64 = 3.0;
/// Who moves faster than this many times their speed does not sweep.
const SWEEP_PACE: f64 = 2.5;
const EXHAUSTION: f32 = 0.1;
/// Marks appear for damage above this, half as many as the damage.
const MARKS_FROM: f32 = 2.0;
const MARKS_SPREAD: [f32; 3] = [0.1, 0.0, 0.1];
const MARKS_SPEED: [f32; 3] = [0.2; 3];
/// Blows at mobs in one tick of which viewers are told at once; of more they are told
/// when the mobs have moved.
const STRUCK_MOBS: usize = 1_024;
/// Blows and swings of one player in one tick that count. Nobody clicks as fast, and
/// each is told to all around.
const MOST_BLOWS: u8 = 10;
/// Clicks on blocks of one player in one tick that count. Three seconds of the fastest building
/// may arrive at once after a hitch; more is a flood, and each is told to all around.
const MOST_TOUCHES: u8 = 60;
/// The action of `Animate` that shows a critical hit.
const ANIMATE_CRITICAL: u8 = 1;

/// What one blow is like.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Swing {
    damage: f32,
    /// How ready the weapon was, from 0 to 1.
    charge: f32,
    is_critical: bool,
    sweeps: bool,
    /// Whether who strikes sprints and so pushes more.
    rams: bool,
}

/// How ready a weapon that strikes `speed` times a second is again `ticks` after its last
/// blow.
fn charge(ticks: u64, speed: f64) -> f32 {
    let whole = (TICKS_PER_SECOND / speed.max(f64::MIN_POSITIVE)) as f32;
    ((ticks as f32 + HALF_TICK) / whole).clamp(0.0, 1.0)
}

/// The share of its damage that a blow does.
fn share(charge: f32) -> f32 {
    WEAKEST + charge * charge * (1.0 - WEAKEST)
}

/// Where somebody with this yaw looks, along x and z.
fn ahead(yaw: f32) -> [f64; 2] {
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    [-sin, cos]
}

/// Counts one more in the tick `now`, unless there were `most` in it already.
fn one_more((tick, count): &mut (u64, u8), now: u64, most: u8) -> bool {
    if *tick != now {
        (*tick, *count) = (now, 0);
    }
    let may = *count < most;
    *count += u8::from(may);
    may
}

impl Player {
    /// Whether one more blow or swing in the tick `now` counts.
    pub(in crate::server::game) fn may_strike(&mut self, now: u64) -> bool {
        one_more(&mut self.blows, now, MOST_BLOWS)
    }

    /// Whether one more click on a block in the tick `now` counts, to use it or to dig.
    pub(in crate::server::game) fn may_touch(&mut self, now: u64) -> bool {
        one_more(&mut self.touches, now, MOST_TOUCHES)
    }

    /// How this player would strike now, in the tick `now`. `falls_freely` says that
    /// nothing around holds them.
    fn swing(&self, now: u64, falls_freely: bool) -> Swing {
        let value = |attribute| self.attributes.value(attribute);
        let charge = charge(
            now.saturating_sub(self.struck_at),
            value(Attribute::AttackSpeed),
        );
        let is_strong = charge > STRONG;
        let falls = self.health.exposure.fall_distance(self.position[1]) > 0.0;
        let is_critical = is_strong && falls && falls_freely && !self.on_ground && !self.sprinting;
        let rams = is_strong && self.sprinting;
        let is_slow = self.pace.way() < value(Attribute::MovementSpeed) * SWEEP_PACE;
        let held = self.inventory.held_item();
        let has_sword = held.is_some_and(|stack| stack.item().ends_with("_sword"));
        let damage = self.blow_damage() * share(charge);
        Swing {
            damage: damage * if is_critical { CRITICAL } else { 1.0 },
            charge,
            is_critical,
            sweeps: is_strong && !is_critical && !rams && self.on_ground && is_slow && has_sword,
            rams,
        }
    }
}

impl Game {
    /// Handles `serverbound::ATTACK`: a blow at the entity a player clicked.
    pub(in crate::server::game) fn attack_entity(
        &mut self,
        id: ConnectionId,
        body: &[u8],
    ) -> Result<(), &'static str> {
        let target = decode_attack(body).ok_or(MALFORMED)?;
        let now = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return Ok(());
        };
        if player.health.dead || player.game_mode == GameMode::Spectator || !player.may_strike(now)
        {
            return Ok(());
        }
        let Some(foe) = self
            .foe_called(target)
            .filter(|foe| *foe != Foe::Player(id))
        else {
            return Ok(());
        };
        let Some(room) = self.room_of(foe) else {
            return Ok(());
        };
        let Some(player) = self.players.get(&id) else {
            return Ok(());
        };
        let eye = eye_position(player.position, player.sneaking);
        if room.away_from(eye) > player.blow_reach() {
            return Ok(());
        }
        let falls_freely = self.falls_freely(player);
        let swing = player.swing(now, falls_freely);
        self.land_blow(id, (target, foe, room), swing);
        Ok(())
    }

    /// Whether nothing holds a player who falls, as ladders and water do.
    fn falls_freely(&self, player: &Player) -> bool {
        let [x, y, z] = player.position.map(|part| part.floor() as i32);
        let feet = self.state_name_at((x, y, z));
        let climbs = feet.is_some_and(|state| {
            let name = super::super::digging::base_block_name(state);
            self.block_tags.contains("minecraft:climbable", name)
        });
        let is_blind = player
            .effects
            .has(super::super::effects::EffectKind::Blindness);
        !climbs && !is_blind && !self.player_in_water(player.position)
    }

    /// Lets a player strike a foe that is near enough.
    fn land_blow(&mut self, id: ConnectionId, target: (i32, Foe, FoeBody), swing: Swing) {
        let (entity_id, foe, _) = target;
        let now = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.struck_at = now;
        let (at, who) = (player.position, player.blamed());
        let striker = Striker::player(player.entity_id, at);
        let forward = ahead(player.yaw);
        if swing.rams {
            self.play_blow(at, "knockback");
        }
        let had = self.health_of(foe);
        let further = swing.rams.then_some((forward, SPRINT_PUSH));
        let hurts = match foe {
            Foe::Animal(id) => self.strike_animal(id, swing.damage, striker, PUSH, true),
            Foe::Monster(id) => self.strike_monster(id, swing.damage, striker, PUSH, true),
            Foe::Player(other) => {
                let push = Push::ByPlayer { further };
                self.game_rules.is_on(GameRule::Pvp)
                    && self.damage_player_from_entity(
                        other,
                        swing.damage,
                        striker,
                        push,
                        Cause::By(How::Blow, who.clone()),
                    )
            }
        };
        if !hurts {
            self.play_blow(at, "nodamage");
            return;
        }
        self.note_push(target.0);
        if swing.rams {
            self.push_on(foe, forward, SPRINT_PUSH);
            if let Some(player) = self.players.get_mut(&id) {
                player.sprinting = false;
            }
        }
        if swing.is_critical {
            self.play_blow(at, "crit");
            self.show_critical(entity_id);
        } else if swing.sweeps {
            self.sweep(id, target, (striker, who), swing.charge);
        } else {
            let is_strong = swing.charge > STRONG;
            self.play_blow(at, if is_strong { "strong" } else { "weak" });
        }
        self.tire(id);
        let lost = had - self.health_of(foe);
        if lost > MARKS_FROM {
            self.show_marks(target.2, lost);
        }
    }

    /// Lets a blow cost a player food and wear their weapon.
    fn tire(&mut self, id: ConnectionId) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if !takes_damage(player.game_mode) {
            return;
        }
        player.health.add_exhaustion(EXHAUSTION);
        let held = player.inventory.held_item();
        let wear = held.map_or(0, |weapon| self.items.wear_of_blow(weapon.item()));
        let slot = player.inventory.held_slot();
        self.wear_item(id, slot, wear);
    }

    /// Hurts and pushes those who stand beside the one that a sword hits.
    fn sweep(
        &mut self,
        id: ConnectionId,
        (_, struck, room): (i32, Foe, FoeBody),
        (striker, who): (Striker, Who),
        charge: f32,
    ) {
        self.play_blow(striker.from, "sweep");
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let forward = ahead(player.yaw);
        let players = self.players.iter();
        let players = players.map(|(other, player)| (player.entity_id, Foe::Player(*other)));
        let animals = self
            .animals
            .keys()
            .map(|other| (*other, Foe::Animal(*other)));
        let monsters = self
            .monsters
            .keys()
            .map(|other| (*other, Foe::Monster(*other)));
        let beside: Vec<(i32, Foe)> = players
            .chain(animals)
            .chain(monsters)
            .filter(|(_, foe)| *foe != struck && *foe != Foe::Player(id))
            .filter(|(_, foe)| {
                self.body_of(*foe).is_some_and(|other| {
                    other.touches(&room, SWEEP_AROUND) && other.is_within(striker.from, SWEEP_REACH)
                })
            })
            .collect();
        let damage = SWEEP_DAMAGE * charge;
        for (entity_id, foe) in beside {
            let hurts = match foe {
                Foe::Animal(id) => self.strike_animal(id, damage, striker, PUSH, true),
                Foe::Monster(id) => self.strike_monster(id, damage, striker, PUSH, true),
                Foe::Player(other) => {
                    let push = Push::ByPlayer {
                        further: Some((forward, PUSH)),
                    };
                    self.game_rules.is_on(GameRule::Pvp)
                        && self.damage_player_from_entity(
                            other,
                            damage,
                            striker,
                            push,
                            Cause::By(How::Blow, who.clone()),
                        )
                }
            };
            if hurts {
                self.note_push(entity_id);
                self.push_on(foe, forward, PUSH);
            }
        }
        self.show_sweep(striker.from, forward);
    }

    /// Remembers that viewers have to be told how fast a struck mob is.
    fn note_push(&mut self, entity_id: i32) {
        if self.struck_mobs.len() < STRUCK_MOBS {
            self.struck_mobs.push(entity_id);
        }
    }

    /// Tells how fast the mobs are that players struck since the last tick, before they
    /// move.
    pub(in crate::server::game) fn tell_struck_mobs(&mut self) {
        let mut struck = std::mem::take(&mut self.struck_mobs);
        struck.sort_unstable();
        struck.dedup();
        for id in struck {
            let animal = self.animals.get(&id).map(|mob| mob.velocity);
            let speed = animal.or_else(|| self.monsters.get(&id).map(|mob| mob.velocity));
            if let Some(speed) = speed {
                self.tell_who_sees(id, entity_motion_packet(id, speed));
            }
        }
    }

    /// Pushes a mob that was just struck on along `forward`. Players are told of both
    /// pushes at once.
    fn push_on(&mut self, foe: Foe, forward: [f64; 2], force: f64) {
        let (velocity, at, on_ground, force) = match foe {
            Foe::Animal(id) => match self.animals.get_mut(&id) {
                Some(mob) => (&mut mob.velocity, mob.position, mob.on_ground, force),
                None => return,
            },
            Foe::Monster(id) => match self.monsters.get_mut(&id) {
                Some(mob) => {
                    let force = force * (1.0 - mob.toughness);
                    (&mut mob.velocity, mob.position, mob.on_ground, force)
                }
                None => return,
            },
            Foe::Player(_) => return,
        };
        let behind = [at[0] - forward[0], at[1], at[2] - forward[1]];
        *velocity = knocked(*velocity, behind, (at, on_ground), force);
    }

    fn health_of(&self, foe: Foe) -> f32 {
        match foe {
            Foe::Player(id) => self.players.get(&id).map(|one| one.health.health),
            Foe::Animal(id) => self.animals.get(&id).map(|one| one.health),
            Foe::Monster(id) => self.monsters.get(&id).map(|one| one.health),
        }
        .unwrap_or(0.0)
    }

    /// The sound of a player's blow at `at`, which everybody hears.
    fn play_blow(&mut self, at: [f64; 3], how: &str) {
        let sound = format!("minecraft:entity.player.attack.{how}");
        self.play_sound(SoundSource::Players, at, &sound, 1.0, 1.0);
    }

    fn show_critical(&self, struck: i32) {
        let mut body = Vec::new();
        put_varint(struck as u32, &mut body);
        body.push(ANIMATE_CRITICAL);
        let packet = Packet {
            id: clientbound::ANIMATE,
            body,
        };
        self.tell_who_sees(struck, packet);
    }

    /// Shows how much a body lost by a blow.
    fn show_marks(&self, body: FoeBody, lost: f32) {
        let [x, y, z] = body.feet;
        let puff = Puff {
            at: [x, y + body.height / 2.0, z],
            spread: MARKS_SPREAD,
            speed: MARKS_SPEED,
            count: (lost / 2.0) as i32,
        };
        self.show_puff("minecraft:damage_indicator", &puff);
    }

    /// Shows the arc of a sword before the one who sweeps.
    fn show_sweep(&self, feet: [f64; 3], [x, z]: [f64; 2]) {
        let puff = Puff {
            at: [
                feet[0] + x,
                feet[1] + super::super::blocks::PLAYER_HEIGHT / 2.0,
                feet[2] + z,
            ],
            spread: [x as f32, 0.0, z as f32],
            speed: [0.0; 3],
            count: 0,
        };
        self.show_puff("minecraft:sweep_attack", &puff);
    }

    fn show_puff(&self, name: &str, puff: &Puff) {
        if let Some(kind) = self.ids.particle_type_id(name) {
            let mut what = Vec::new();
            put_varint(kind, &mut what);
            self.show_particles(particles_packet(&what, puff), puff.at);
        }
    }
}

#[cfg(test)]
mod tests;
