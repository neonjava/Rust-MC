//! Shields: held up with the use button, they stop blows from the front.
//!
//! Why: they are the only defence against arrows and creepers without armor, and
//! axes are the answer to them.
//! Done: the time until a raised shield stops blows, the side it protects, what is
//! blocked, wear, and axes that knock it down for some seconds. How mobs go on after a
//! blow at one: `monsters::hunt`.
//! TODO: nothing known.
//!
//! Sources: blows of all strengths and from all sides, arrows, axes, creepers and
//! zombies on the official Java 26.3 server (docs/provenance/shields.md).

use super::using::{InUse, Use};
use super::{Game, Player};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::{put_string, put_varint};
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::items::BlockingInfo;

/// How loud a shield is when it is knocked down.
const KNOCKED_DOWN_VOLUME: f32 = 0.8;

/// Whether somebody at `at` who looks along `yaw` has `from` in front of them. How
/// high it is, and how far they look up, makes no difference.
fn is_in_front(at: [f64; 3], yaw: f32, from: [f64; 3]) -> bool {
    let yaw = f64::from(yaw).to_radians();
    let [x, z] = [from[0] - at[0], from[2] - at[2]];
    x * -yaw.sin() + z * yaw.cos() >= 0.0
}

/// Lets a client show how long an item cannot be used; 0 is the end of it.
fn cooldown_packet(item: &str, ticks: u64) -> Packet {
    let mut body = Vec::new();
    put_string(item, &mut body);
    put_varint(ticks as u32, &mut body);
    Packet {
        id: clientbound::COOLDOWN,
        body,
    }
}

impl Player {
    /// Keeps a player from using `item` for some ticks.
    pub(super) fn wait_for(&mut self, item: String, now: u64, ticks: u64) {
        let packet = cooldown_packet(&item, ticks);
        self.handle.send(Outgoing::Packet(packet));
        self.cooldowns.insert(item, now + ticks);
    }
}

impl Game {
    /// Raises the item in `slot`. Returns whether it can block.
    pub(super) fn raise_shield(
        &mut self,
        id: ConnectionId,
        hand: u8,
        slot: u8,
        stack: &ItemStack,
    ) -> bool {
        if self.items.blocking(stack.item()).is_none() {
            return false;
        }
        let state = InUse {
            hand,
            slot,
            item: stack.item().to_owned(),
            what: Use::Block { since: self.tick },
        };
        self.stop_using(id);
        self.start_using(id, state);
        true
    }

    /// The shield, and its slot, with which a player would stop a blow from `from`.
    fn shield_against(&self, id: ConnectionId, from: [f64; 3]) -> Option<(&BlockingInfo, u8)> {
        let player = self.players.get(&id)?;
        let state = player.in_use.as_ref().filter(|used| player.can_use(used))?;
        let Use::Block { since } = state.what else {
            return None;
        };
        let shield = self.items.blocking(&state.item)?;
        let is_up = self.tick.saturating_sub(since) >= shield.delay_ticks;
        let stops = is_up && is_in_front(player.position, player.yaw, from);
        stops.then_some((shield, state.slot))
    }

    /// Whether a player would stop a blow from `from`.
    pub(super) fn stops_blow(&self, id: ConnectionId, from: [f64; 3]) -> bool {
        self.shield_against(id, from).is_some()
    }

    /// Lets a player stop a blow that comes from `from`. Returns whether that broke the
    /// shield, or `None` if they did not stop it.
    pub(super) fn block_blow(
        &mut self,
        id: ConnectionId,
        damage: f32,
        from: [f64; 3],
    ) -> Option<bool> {
        let (shield, slot) = self.shield_against(id, from)?;
        let (wear, sound) = (shield.wear(damage), shield.sound.clone());
        let at = self.players.get(&id)?.position;
        // One that breaks makes only that sound.
        let is_broken = self.wear_item(id, slot, wear);
        if !is_broken && let Some(sound) = sound {
            self.play_shield_sound(at, &sound, 1.0);
        }
        Some(is_broken)
    }

    /// Takes the shield down for a while if the blow it stopped came from a weapon
    /// that does that.
    pub(super) fn knock_shield_down(&mut self, id: ConnectionId, attacker: i32) {
        let attacker = self.players.values().find(|p| p.entity_id == attacker);
        let ticks = attacker
            .and_then(|player| player.inventory.held_item())
            .map_or(0, |weapon| self.items.disables_blocking(weapon.item()));
        let Some(player) = self.players.get_mut(&id).filter(|_| ticks > 0) else {
            return;
        };
        let Some(state) = &player.in_use else {
            return;
        };
        let item = state.item.clone();
        let sound = self
            .items
            .blocking(&item)
            .and_then(|shield| shield.disabled_sound.clone());
        player.wait_for(item, self.tick, ticks);
        let at = player.position;
        if let Some(sound) = sound {
            self.play_shield_sound(at, &sound, KNOCKED_DOWN_VOLUME);
        }
        self.stop_using(id);
    }

    fn play_shield_sound(&mut self, at: [f64; 3], sound: &str, volume: f32) {
        let pitch = 0.8 + self.random.next_float() * 0.4;
        self.play_combat_sound(at, sound, volume, pitch);
    }

    /// Lets players use again what they had to wait for long enough.
    pub(super) fn end_cooldowns(&mut self) {
        let now = self.tick;
        for player in self.players.values_mut() {
            let handle = &player.handle;
            player.cooldowns.retain(|item, until| {
                let waits = now < *until;
                if !waits {
                    handle.send(Outgoing::Packet(cooldown_packet(item, 0)));
                }
                waits
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shield_protects_the_half_the_player_looks_at() {
        let at = [-29.5, -60.0, 8.5];
        // They look at -z; 0 degrees is that way.
        for (angle, is_front) in [(0, true), (45, true), (89, true), (91, false), (180, false)] {
            let side = f64::from(180 + angle).to_radians();
            let from = [at[0] - 6.0 * side.sin(), -50.0, at[2] + 6.0 * side.cos()];
            assert_eq!(is_in_front(at, 180.0, from), is_front, "{angle}");
        }
    }

    #[test]
    fn the_cooldown_matches_the_official_bytes() {
        let hex = |ticks| {
            let body = cooldown_packet("minecraft:shield", ticks).body;
            body.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        assert_eq!(hex(100), "106d696e6563726166743a736869656c6464");
        assert_eq!(hex(0), "106d696e6563726166743a736869656c6400");
    }
}
