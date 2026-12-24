//! Combat mechanics: world difficulty, vanilla armor defense/toughness
//! reduction, entity-to-player damage with hurt immunity and
//! knockback, and PvP melee combat.
//!
//! Why: hostile monsters and player-vs-player fights need server-authoritative
//! damage mitigation, knockback, hurt animations, and difficulty scaling.
//! Done: `Difficulty` enum (`Peaceful/Easy/Normal/Hard`) with `Change Difficulty`
//! packet (`10`); full vanilla armor points + toughness formula; 10-tick player hurt immunity,
//! `Damage Event`, `Hurt Animation`, `Set Entity Motion` knockback, and PvP
//! `attack_player`.
//! TODO: attack cooldown sweep scaling, critical-hit jumping multiplier,
//! enchantments (Protection, Sharpness, Knockback), and armor durability wear.
//!
//! Sources: minecraft.wiki `Armor` (defense points, toughness, and damage
//! formula `damage * (1 - clamp(max(def/5, def - 4*damage/(tough+8)), 0, 20)/25)`),
//! `Difficulty`; `Change Difficulty` (`10`) and `Set Entity Motion`
//! (`103`) verified live on Official Java 26.3 (`docs/PROVENANCE.md`).

use super::game_rules::GameRule;
use std::sync::Arc;

use super::animals::ATTACK_REACH;
use super::attributes::Attribute;
use super::health::{Cause, takes_damage};
use super::{Game, Player};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::velocity::put_velocity;
use crate::server::connection::{ConnectionId, Outgoing};

/// Invulnerability ticks after a player takes entity damage.
pub const PLAYER_HURT_IMMUNITY_TICKS: u32 = 10;
/// Knockback impulse applied on melee hits.
/// How far a sound is heard, and how many places it can have in a block.
const SOUND_RANGE: f64 = 16.0;
const SOUND_PLACES: f64 = 8.0;
const PVP_KNOCKBACK_HORIZ: f64 = 0.4;
const PVP_KNOCKBACK_VERT: f64 = 0.35;

/// World difficulty; one type shared with hunger, read from `server.properties`.
pub use super::hunger::Difficulty;

impl Player {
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

/// From where a player at `to` was hit, as an angle that clients shake along.
pub(super) fn hurt_yaw(from: [f64; 3], to: [f64; 3]) -> f32 {
    (from[0] - to[0]).atan2(to[2] - from[2]).to_degrees() as f32
}

/// How a hit from `from` pushes a player at `to`.
pub(super) fn pushed_off(from: [f64; 3], to: [f64; 3]) -> [f64; 3] {
    let [dx, dz] = [0, 2].map(|axis| to[axis] - from[axis]);
    let away = dx.hypot(dz).max(0.001);
    [
        dx / away * PVP_KNOCKBACK_HORIZ,
        PVP_KNOCKBACK_VERT,
        dz / away * PVP_KNOCKBACK_HORIZ,
    ]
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
    Hostile = 5,
    Neutral = 6,
    Players = 7,
}

/// The speed of a body at `at` after a blow from `from` that pushes it `sideways`
/// and `up`.
pub(super) fn pushed(from: [f64; 3], at: [f64; 3], [sideways, up]: [f64; 2]) -> [f64; 3] {
    /// Closer than this there is no direction to push in.
    const TOO_CLOSE: f64 = 0.001;
    let [x, z] = [at[0] - from[0], at[2] - from[2]];
    let length = x.hypot(z).max(TOO_CLOSE);
    [x / length * sideways, up, z / length * sideways]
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

    /// Applies entity-sourced combat damage to a player (hurt immunity, shield
    /// block, armor reduction, hurt/damage packets, knockback, and death).
    pub(super) fn damage_player_from_entity(
        &mut self,
        target_id: ConnectionId,
        raw_damage: f32,
        attacker_eid: i32,
        source_pos: [f64; 3],
        knockback: Option<[f64; 3]>,
        cause: Cause,
    ) -> bool {
        let Some(player) = self.players.get(&target_id) else {
            return false;
        };
        if player.health.dead || !takes_damage(player.game_mode) || raw_damage <= 0.0 {
            return false;
        }
        let (target_eid, target_pos) = (player.entity_id, player.position);
        if self.block_blow(target_id, raw_damage, source_pos) {
            if matches!(cause, Cause::Player(_)) {
                self.knock_shield_down(target_id, attacker_eid);
            }
            return false;
        }
        let Some(player) = self.players.get(&target_id) else {
            return false;
        };
        if player.hurt_ticks > 0 {
            return false;
        }
        let (defense, toughness) = player.armor();
        let final_damage = player.resisted(damage_after_armor(raw_damage, defense, toughness));
        if let Some(p) = self.players.get_mut(&target_id) {
            p.hurt_ticks = PLAYER_HURT_IMMUNITY_TICKS;
            p.last_hurt = raw_damage;
        }

        self.note_blow(attacker_eid, target_eid);
        let yaw = hurt_yaw(source_pos, target_pos);
        self.broadcast_player_damage(target_id, target_eid, attacker_eid, yaw);

        let vel = knockback.unwrap_or_else(|| pushed_off(source_pos, target_pos));
        if let Some(p) = self.players.get(&target_id) {
            p.handle
                .send(Outgoing::Packet(entity_motion_packet(target_eid, vel)));
        }
        self.damage(target_id, final_damage, cause);
        true
    }

    /// Handles PvP melee attack when a player strikes another player entity.
    pub(super) fn try_attack_player(&mut self, attacker_id: ConnectionId, target_eid: i32) -> bool {
        let Some(target_id) = self
            .players
            .iter()
            .find_map(|(id, p)| (p.entity_id == target_eid && *id != attacker_id).then_some(*id))
        else {
            return false;
        };
        let Some(attacker) = self.players.get(&attacker_id) else {
            return true;
        };
        let attacker_eid = attacker.entity_id;
        let attacker_name = attacker.profile.name.clone();
        let attacker_pos = attacker.position;
        let eye = super::reach::eye_position(attacker_pos, attacker.sneaking);
        let damage = attacker.blow_damage();
        if !self.game_rules.is_on(GameRule::Pvp) {
            return true;
        }
        let Some(target) = self.players.get(&target_id) else {
            return true;
        };
        let cx = eye[0].clamp(target.position[0] - 0.3, target.position[0] + 0.3);
        let cy = eye[1].clamp(target.position[1], target.position[1] + 1.8);
        let cz = eye[2].clamp(target.position[2] - 0.3, target.position[2] + 0.3);
        let d2 = (eye[0] - cx).powi(2) + (eye[1] - cy).powi(2) + (eye[2] - cz).powi(2);
        if d2 > ATTACK_REACH * ATTACK_REACH {
            return true;
        }
        let _ = self.damage_player_from_entity(
            target_id,
            damage,
            attacker_eid,
            attacker_pos,
            None,
            Cause::Player(attacker_name),
        );
        true
    }

    fn broadcast_player_damage(
        &self,
        target_id: ConnectionId,
        target_eid: i32,
        attacker_eid: i32,
        hurt_yaw: f32,
    ) {
        let mut dmg_body = Vec::new();
        put_varint(target_eid as u32, &mut dmg_body);
        put_varint(0, &mut dmg_body);
        put_varint((attacker_eid + 1) as u32, &mut dmg_body);
        put_varint((attacker_eid + 1) as u32, &mut dmg_body);
        dmg_body.push(0);
        self.tell_of_hit(target_id, target_eid, dmg_body, hurt_yaw);
    }

    /// Sends a `Damage Event`, and how the player `target_id` shakes, to them and
    /// to those who see them.
    pub(super) fn tell_of_hit(
        &self,
        target_id: ConnectionId,
        target_eid: i32,
        damage_event: Vec<u8>,
        hurt_yaw: f32,
    ) {
        let dmg = Arc::new(Packet {
            id: clientbound::DAMAGE_EVENT,
            body: damage_event,
        });

        let mut hurt_body = Vec::new();
        put_varint(target_eid as u32, &mut hurt_body);
        hurt_body.extend(hurt_yaw.to_be_bytes());
        let hurt = Arc::new(Packet {
            id: clientbound::HURT_ANIMATION,
            body: hurt_body,
        });

        for (vid, viewer) in &self.players {
            if *vid == target_id || viewer.seen.contains(&target_eid) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&dmg)));
                viewer.handle.send(Outgoing::Shared(Arc::clone(&hurt)));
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
        let Some(sound_id) = self.ids.sound_event_id(sound) else {
            return;
        };
        let seed = self.random.next_long();
        let mut body = Vec::new();
        put_varint(sound_id + 1, &mut body);
        put_varint(source as u32, &mut body);
        for part in pos {
            body.extend(((part * SOUND_PLACES) as i32).to_be_bytes());
        }
        body.extend(volume.to_be_bytes());
        body.extend(pitch.to_be_bytes());
        body.extend(seed.to_be_bytes());
        let pkt = Arc::new(Packet {
            id: clientbound::SOUND,
            body,
        });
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
