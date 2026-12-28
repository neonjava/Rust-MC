//! Combat mechanics: world difficulty, vanilla armor defense/toughness
//! reduction, entity-to-player damage with hurt immunity and
//! knockback, and PvP melee combat.
//!
//! Why: hostile monsters and player-vs-player fights need server-authoritative
//! damage mitigation, knockback, hurt animations, and difficulty scaling.
//! Done: `Difficulty` with its packet (`10`); armor points and toughness, and how
//! hits wear armor; the ticks after a hit in which only a stronger one counts; what a
//! player who is hit and those near by see, hear and are pushed by. The blows of players
//! are in `blow.rs`.
//! TODO: enchantments (Protection, Sharpness, Knockback).
//!
//! Sources: minecraft.wiki `Armor` (defense points, toughness, and damage
//! formula `damage * (1 - clamp(max(def/5, def - 4*damage/(tough+8)), 0, 20)/25)`),
//! `Difficulty`; `Change Difficulty` (`10`) and `Set Entity Motion`
//! (`103`) verified live on Official Java 26.3 (`docs/PROVENANCE.md`); hits on players
//! with a second client that watches (docs/provenance/fights.md).

mod blow;

use std::sync::Arc;

use super::attributes::Attribute;
use super::dying::{Cause, How, Who};
use super::harm::{Striker, counted};
use super::health::takes_damage;
use super::mobs::{Drift, knocked};
use super::{Game, Player};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::velocity::put_velocity;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::world::inventory::{CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT};

/// Ticks after a hit in which only a stronger one counts, for what it does more.
pub const PLAYER_HURT_IMMUNITY_TICKS: u32 = 10;
/// How far a sound is heard, and how many places it can have in a block.
const SOUND_RANGE: f64 = 16.0;
const SOUND_PLACES: f64 = 8.0;
/// How a blow pushes a player.
const PUSH: f64 = 0.4;
/// What others hear of a player who is hit, and of one who dies.
pub(super) const HURT: &str = "minecraft:entity.player.hurt";
const DEATH: &str = "minecraft:entity.player.death";
/// What a tick does to the speed of a body that falls.
const GRAVITY: f64 = 0.08;
const AIR_DRAG: f64 = 0.98;
/// How a body that stands is pulled down.
const STANDING_FALL: f64 = -GRAVITY * AIR_DRAG;
/// The share of the damage that each piece of armor takes, and the least it takes.
const ARMOR_WEAR: f32 = 0.25;
/// What is left of the harm of a falling block for who wears something on the head.
const UNDER_HELMET: f32 = 0.75;
const LEAST_WEAR: u32 = 1;

/// World difficulty; one type shared with hunger, read from `server.properties`.
pub use super::hunger::Difficulty;

impl Player {
    /// How the player moves as far as the server knows: how they fall, and what others
    /// did to them.
    pub(super) fn speed(&self) -> [f64; 3] {
        let falls = if self.on_ground {
            STANDING_FALL
        } else {
            (self.pace.rise() - GRAVITY) * AIR_DRAG
        };
        self.drift.speed(falls)
    }

    /// The defense points and the toughness of what the player wears.
    pub(super) fn armor(&self) -> (f32, f32) {
        let value = |attribute| self.attributes.value(attribute) as f32;
        (value(Attribute::Armor), value(Attribute::ArmorToughness))
    }

    /// The damage of a blow with what the player holds.
    pub(super) fn blow_damage(&self) -> f32 {
        self.attributes.value(Attribute::AttackDamage) as f32
    }
}

/// How a hit moves a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Push {
    /// A blow of a mob or an arrow. Players are told a tick later what is left of it.
    ByMob,
    /// The fall of a block, which comes after the player moved in this tick.
    ByBlock,
    /// The touch of a slime, of which they are told at once.
    ByTouch,
    /// The blow of a player, who may push on along x and z with some force.
    ByPlayer { further: Option<([f64; 2], f64)> },
    /// An explosion, whose own packet moves the player.
    ByBlast([f64; 3]),
    /// A throw, which gives them this speed.
    Thrown([f64; 3]),
}

/// When the speed of a player who was hurt is told: with what is left of it at the beginning
/// of the next tick, or only after they drifted once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Told {
    Next,
    AfterDrift,
}

/// A speed that others, and maybe the player, still have to be told.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pushed {
    when: Told,
    /// Whether the player knows it already.
    is_known: bool,
}

/// From where a player at `to` who looks along `yaw` was hit, as an angle that their
/// client shakes along.
pub(super) fn hurt_yaw(from: [f64; 3], to: [f64; 3], yaw: f32) -> f32 {
    let along = (from[2] - to[2]).atan2(from[0] - to[0]).to_degrees();
    along as f32 - yaw
}

/// Vanilla armor mitigation formula (`minecraft.wiki/Armor`).
pub fn damage_after_armor(damage: f32, defense: f32, toughness: f32) -> f32 {
    if damage <= 0.0 || defense <= 0.0 {
        return damage.max(0.0);
    }
    let f = 2.0 + toughness / 4.0;
    let effective = (defense - damage / f).max(defense * 0.2).clamp(0.0, 20.0);
    damage * (1.0 - effective / 25.0)
}

/// Encodes clientbound `Set Entity Motion` (packet `103`): `eid: VarInt` + `LpVec3`.
pub fn entity_motion_packet(entity_id: i32, velocity: [f64; 3]) -> Packet {
    let mut body = Vec::with_capacity(12);
    put_varint(entity_id as u32, &mut body);
    put_velocity(velocity, &mut body);
    Packet {
        id: clientbound::SET_ENTITY_MOTION,
        body,
    }
}

/// Which of the volume sliders a sound belongs to, as clients number them.
#[derive(Debug, Clone, Copy)]
pub(super) enum SoundSource {
    Blocks = 4,
    Hostile = 5,
    Neutral = 6,
    Players = 7,
    Ambient = 8,
}

impl Game {
    /// Sends the current world difficulty to one player.
    pub(super) fn send_difficulty(&self, id: ConnectionId) {
        if let Some(player) = self.players.get(&id) {
            player
                .handle
                .send(Outgoing::Packet(super::hunger::change_difficulty_packet(
                    self.difficulty,
                    false,
                )));
        }
    }

    /// Changes world difficulty, notifies all players, and despawns hostiles on Peaceful.
    pub(super) fn set_difficulty(&mut self, difficulty: Difficulty) {
        self.difficulty = difficulty;
        self.broadcast(super::hunger::change_difficulty_packet(difficulty, false));
        if difficulty == Difficulty::Peaceful {
            self.despawn_all_monsters();
        }
    }

    /// Hurts a player by a blow, unless a shield stops it or an earlier one still
    /// protects them. Returns whether it hurt.
    pub(super) fn damage_player_from_entity(
        &mut self,
        id: ConnectionId,
        damage: f32,
        striker: Striker,
        push: Push,
        cause: Cause,
    ) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        if player.health.dead || !takes_damage(player.game_mode) || damage <= 0.0 {
            return false;
        }
        let at = player.position;
        let entity_id = player.entity_id;
        if !striker.is_block()
            && let Some(is_broken) = self.block_blow(id, damage, striker.from)
        {
            // A shield that breaks shows as a hit, which hurts nobody.
            if is_broken {
                let packet = self.blow_packet(entity_id, &striker);
                self.tell_who_sees(entity_id, packet);
            }
            if matches!(cause, Cause::By(How::Blow, Who::Player { .. })) {
                self.knock_shield_down(id, striker.id);
            }
            self.play_pain(id, at, HURT);
            return false;
        }
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        let is_new = player.hurt_ticks == 0;
        let Some(counts) = counted(damage, player.hurt_ticks, player.last_hurt) else {
            return false;
        };
        player.last_hurt = damage;
        let has_helmet = player.inventory.get_slot(HEAD_SLOT).is_some();
        // Helmets take a part of it, and wear by that besides.
        let (on_helmet, counts) = if striker.is_block() && has_helmet {
            (Some(counts), counts * UNDER_HELMET)
        } else {
            (None, counts)
        };
        let (defense, toughness) = player.armor();
        let left = player.resisted(damage_after_armor(counts, defense, toughness));
        if is_new {
            player.hurt_ticks = PLAYER_HURT_IMMUNITY_TICKS;
        }
        self.note_wound(id, left, &cause);
        if is_new {
            self.note_blow(striker.id, entity_id);
            let packet = self.blow_packet(entity_id, &striker);
            self.tell_who_sees(entity_id, packet);
            self.push_player(id, striker.from, push);
        }
        self.wear_armor(id, counts, on_helmet);
        self.damage(id, left, cause);
        if is_new {
            self.play_pain(id, at, HURT);
        }
        true
    }

    /// Pushes a player who was hit from `from`, and lets their client shake.
    pub(super) fn push_player(&mut self, id: ConnectionId, from: [f64; 3], push: Push) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let (at, on_ground, speed) = (player.position, player.on_ground, player.speed());
        let struck = knocked(speed, from, (at, on_ground), PUSH);
        // What the player is told at once, and the speed that they have for the server.
        let (now, later) = match push {
            Push::ByMob | Push::ByBlock => (None, struck),
            Push::ByTouch => (Some(struck), struck),
            Push::ByPlayer { further } => {
                let whole = further.map_or(struck, |([x, z], force)| {
                    let behind = [at[0] - x, at[1], at[2] - z];
                    knocked(struck, behind, (at, on_ground), force)
                });
                // The server leaves it to the client.
                (Some(whole), speed)
            }
            Push::ByBlast(push) => {
                let blown = std::array::from_fn(|axis| speed[axis] + push[axis]);
                (None, blown)
            }
            Push::Thrown(speed) => (None, speed),
        };
        if !matches!(push, Push::ByPlayer { .. }) {
            player.drift = match push {
                Push::ByBlock => Drift::thrown_late(later, on_ground),
                _ => Drift::thrown(later, on_ground),
            };
        }
        player.pushed = Some(Pushed {
            when: match push {
                Push::ByBlock => Told::AfterDrift,
                _ => Told::Next,
            },
            is_known: now.is_some(),
        });
        // Explosions do not say from where they hit.
        if !matches!(push, Push::ByBlast(_)) {
            let mut body = Vec::new();
            put_varint(player.entity_id as u32, &mut body);
            body.extend(hurt_yaw(from, at, player.yaw).to_be_bytes());
            let shake = Packet {
                id: clientbound::HURT_ANIMATION,
                body,
            };
            player.handle.send(Outgoing::Packet(shake));
        }
        if let Some(speed) = now {
            let packet = entity_motion_packet(player.entity_id, speed);
            player.handle.send(Outgoing::Packet(packet));
        }
    }

    /// Lets all, the player included, be told that a hit left the player only the speed
    /// that the server knows.
    pub(super) fn stop_player(&mut self, id: ConnectionId) {
        if let Some(player) = self.players.get_mut(&id) {
            player.pushed = Some(Pushed {
                when: Told::AfterDrift,
                is_known: false,
            });
        }
    }

    /// Tells how players move who were hurt in the last tick and whose turn is `now`.
    pub(super) fn tell_pushes(&mut self, now: Told) {
        let mut told = Vec::new();
        for (&id, player) in &mut self.players {
            if let Some(pushed) = player.pushed.take_if(|pushed| pushed.when == now) {
                let packet = entity_motion_packet(player.entity_id, player.speed());
                told.push((id, player.entity_id, Arc::new(packet), !pushed.is_known));
            }
        }
        for (id, entity_id, packet, to_self) in told {
            self.send_about(id, entity_id, &packet, to_self);
        }
    }

    /// Lets others hear what a player who was hit at `at` cries, `hurt` or, if that
    /// killed them, their death.
    pub(super) fn play_pain(&mut self, id: ConnectionId, at: [f64; 3], hurt: &str) {
        let is_dead = self.players.get(&id).is_some_and(|one| one.health.dead);
        let cry = if is_dead { DEATH } else { hurt };
        self.play_sound_to_others(SoundSource::Players, at, cry, [1.0; 2], Some(id));
    }

    /// Wears what a player has on by a hit of `damage`.
    pub(super) fn wear_armor(&mut self, id: ConnectionId, damage: f32, on_helmet: Option<f32>) {
        let wear_of = |damage: f32| ((damage * ARMOR_WEAR) as u32).max(LEAST_WEAR);
        for slot in [HEAD_SLOT, CHEST_SLOT, LEGS_SLOT, FEET_SLOT] {
            let more = on_helmet.filter(|_| slot == HEAD_SLOT).map_or(0, wear_of);
            let wear = wear_of(damage) + more;
            let player = self.players.get(&id);
            let worn = player.and_then(|player| player.inventory.get_slot(slot));
            if worn.is_some_and(|worn| self.items.wears_when_hit(worn.item())) {
                self.wear_item(id, slot, wear);
            }
        }
    }

    /// Sends what happens to the entity `about` to all who see it, and to the player who
    /// it is.
    pub(super) fn tell_who_sees(&self, about: i32, packet: Packet) {
        let packet = Arc::new(packet);
        for viewer in self.players.values() {
            if viewer.entity_id == about || viewer.seen.contains(&about) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    pub(super) fn play_combat_sound(
        &mut self,
        pos: [f64; 3],
        sound: &str,
        volume: f32,
        pitch: f32,
    ) {
        self.play_sound(SoundSource::Players, pos, sound, volume, pitch);
    }

    /// Plays a sound for all who are near enough to hear it.
    pub(super) fn play_sound(
        &mut self,
        source: SoundSource,
        pos: [f64; 3],
        sound: &str,
        volume: f32,
        pitch: f32,
    ) {
        self.play_sound_to_others(source, pos, sound, [volume, pitch], None);
    }

    /// Plays a sound for all who are near enough to hear it, but not for the player whose
    /// own client plays it.
    pub(super) fn play_sound_to_others(
        &mut self,
        source: SoundSource,
        pos: [f64; 3],
        sound: &str,
        [volume, pitch]: [f32; 2],
        except: Option<ConnectionId>,
    ) {
        let place: Vec<u8> = pos
            .iter()
            .flat_map(|part| ((part * SOUND_PLACES) as i32).to_be_bytes())
            .collect();
        let packet = (clientbound::SOUND, &place[..]);
        self.let_hear(packet, source, pos, sound, [volume, pitch], except);
    }

    /// Plays a sound that stays with the entity `of`, which is at `pos`.
    pub(super) fn play_sound_of(
        &mut self,
        (of, pos): (i32, [f64; 3]),
        source: SoundSource,
        sound: &str,
        loud: [f32; 2],
    ) {
        let mut entity = Vec::new();
        put_varint(of as u32, &mut entity);
        let packet = (clientbound::SOUND_ENTITY, &entity[..]);
        self.let_hear(packet, source, pos, sound, loud, None);
    }

    /// Sends a sound, which `place` says where to play.
    fn let_hear(
        &mut self,
        (id, place): (u32, &[u8]),
        source: SoundSource,
        pos: [f64; 3],
        sound: &str,
        [volume, pitch]: [f32; 2],
        except: Option<ConnectionId>,
    ) {
        let Some(sound_id) = self.ids.sound_event_id(sound) else {
            return;
        };
        let seed = self.random.next_long();
        let mut body = Vec::new();
        put_varint(sound_id + 1, &mut body);
        put_varint(source as u32, &mut body);
        body.extend(place);
        body.extend(volume.to_be_bytes());
        body.extend(pitch.to_be_bytes());
        body.extend(seed.to_be_bytes());
        let pkt = Arc::new(Packet { id, body });
        // Loud ones are heard from farther away, quiet ones no less far.
        let heard_within = SOUND_RANGE * f64::from(volume.max(1.0));
        for (_, viewer) in self.players.iter().filter(|(id, _)| Some(**id) != except) {
            let away: [f64; 3] = std::array::from_fn(|axis| viewer.position[axis] - pos[axis]);
            if away.iter().map(|part| part * part).sum::<f64>() <= heard_within.powi(2) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&pkt)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_armor_mitigation_and_difficulty_packet_match_26_3() {
        // Full diamond armor = 20 defense, 8 toughness.
        // Against 10 damage: effective = max(4, 20 - 10/4) = 17.5 -> 10 * (1 - 17.5/25) = 3.0.
        let mitigated = damage_after_armor(10.0, 20.0, 8.0);
        assert!((mitigated - 3.0).abs() < 1e-4, "got {mitigated}");

        // Full iron armor = 15 defense, 0 toughness.
        // Against 4 damage: effective = max(3, 15 - 4/2) = 13 -> 4 * (1 - 13/25) = 1.92.
        let iron = damage_after_armor(4.0, 15.0, 0.0);
        assert!((iron - 1.92).abs() < 1e-4, "got {iron}");

        // Verified live on Official 26.3: Normal difficulty packet is `02 00`.
        assert_eq!(
            super::super::hunger::change_difficulty_packet(Difficulty::Normal, false).body,
            vec![0x02, 0x00]
        );
        assert_eq!(
            super::super::hunger::change_difficulty_packet(Difficulty::Peaceful, false).body,
            vec![0x00, 0x00]
        );
    }
}
