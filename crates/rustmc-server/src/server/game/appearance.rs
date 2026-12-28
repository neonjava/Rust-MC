//! Visible players: a player and the players who see them get the player's
//! entity data (sneaking flag, pose, health, main arm, skin layers), arm
//! swings, and held items and worn armour.
//!
//! Why: multiplayer feels static when remote players stand upright with empty
//! hands, bare heads and default skin layers; every piece of visible player
//! state must stay synchronized both live and for late-joining viewers.
//!
//! Measured on the official Java 26.3 server (docs/PROVENANCE.md):
//! - `Set Entity Data` (101) carries only the entries that changed, in index
//!   order, to the player and to everyone who sees them; a player who comes
//!   into view, and the player itself at join, get every entry that differs
//!   from its default. Entries: index 0 entity flags (Byte, `0x01`
//!   burning, `0x02` crouching, `0x08` sprinting, `0x10` swimming, `0x20` invisible, `0x40`
//!   glowing), 1 air (VarInt), 6 pose (Pose: 0 standing, 2 sleeping, 3 swimming, 5
//!   crouching), 7 how frozen (VarInt), 9 health (Float), 10 particles of effects, 11
//!   whether they are faint (Boolean), 14 the bed of a sleeper (Optional Position), 15 main arm (HumanoidArm: 0 left, 1 right), 16 skin parts (Byte),
//!   17 absorption (Float).
//! - The crouching flag changes when the input arrives; the pose follows on
//!   the next tick and stays standing while flying. Where a block is in the way it is that of
//!   the body that fits (`harm::Body`), in every game mode but Spectator.
//! - `Swing Animation` (123): `entity_id`, `hand`, `type`, `duration`, from
//!   the held item's `attack_animation` (on `punch`) or `interact_animation`
//!   (when a block use or placement succeeds) component. Not sent to the
//!   swinging player, except for a click on a bed. A successful use sends it twice in the same tick.
//! - `Set Equipment` (104): `entity_id` and `(slot | 0x80 if more, Slot)`
//!   pairs; at spawn only non-empty slots, live every changed slot.
//!
//! Done: everything above, live and for players who come into view later.
//! TODO: gliding; the text filtering and server listing choices of `Client Information`, which are
//! read and ignored.
//!
//! Sources: packet captures from the official Java 26.3 server; entry
//! defaults from minecraft.wiki `Java Edition protocol/Entity metadata`.

use std::sync::Arc;

use super::effects::{EffectKind, ShownEffects};
use super::harm::Body;
use super::{Game, Player, reason};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::{pack_block_position, put_varint};
use crate::net::framing::Packet;
use crate::net::login::{MAIN_HAND_RIGHT, parse_client_settings};
use crate::protocol::ids::{DynamicRegistryIds, ProtocolIds};
use crate::protocol::slot::encode_slot;
use crate::server::config::VIEW_DISTANCE;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::items::SwingAnimation;
use crate::server::join::GameMode;
use crate::storage::players::FULL_AIR;
use crate::world::inventory::{
    CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT, OFF_HAND_SLOT, PlayerInventory,
};

/// Entity data indices and serializer ids of a player on Java 26.3.
pub(super) const META_ENTITY_FLAGS: u8 = 0;
const META_AIR: u8 = 1;
const META_POSE: u8 = 6;
pub(super) const META_FROZEN: u8 = 7;
const META_HEALTH: u8 = 9;
/// The particles of effects, and whether they are all faint.
const META_PARTICLES: u8 = 10;
const META_FAINT: u8 = 11;
/// The bed somebody sleeps in.
const META_BED: u8 = 14;
const META_MAIN_HAND: u8 = 15;
const META_SKIN_PARTS: u8 = 16;
const META_ABSORPTION: u8 = 17;
pub(super) const TYPE_BYTE: u8 = 0;
pub(super) const TYPE_VARINT: u8 = 1;
const TYPE_FLOAT: u8 = 3;
const TYPE_BOOLEAN: u8 = 8;
const TYPE_PARTICLES: u8 = 17;
const TYPE_OPTIONAL_BLOCK_POS: u8 = 11;
const TYPE_POSE: u8 = 20;
const TYPE_HUMANOID_ARM: u8 = 42;
const META_END: u8 = 0xFF;

/// Entity flags bits of a burning and of a crouching entity.
pub(super) const FLAG_ON_FIRE: u8 = 0x01;
const FLAG_CROUCHING: u8 = 0x02;
const FLAG_SPRINTING: u8 = 0x08;
const FLAG_SWIMMING: u8 = 0x10;
const FLAG_INVISIBLE: u8 = 0x20;
const FLAG_GLOWING: u8 = 0x40;
/// Pose ids.
pub(super) const POSE_STANDING: u8 = 0;
const POSE_SLEEPING: u8 = 2;
/// Swimming, and crawling where nothing else fits.
const POSE_SWIMMING: u8 = 3;
const POSE_CROUCHING: u8 = 5;

/// Entity Event `55`: swap the main and off hand items visually.
const ENTITY_EVENT_SWAP_HANDS: u8 = 55;
/// Swing packets a successful block use or placement sends (measured).
const USE_SWING_PACKETS: usize = 2;

/// Visible equipment slots in `Set Equipment` order.
pub const EQUIPMENT_SLOTS: usize = 6;
const EQUIPMENT_CONTINUE_BIT: u8 = 0x80;

/// The hand a swing or use is made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Main,
    Off,
}

impl Hand {
    /// The protocol's hand value (`0` main, `1` off); `None` otherwise.
    pub fn from_protocol(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Main),
            1 => Some(Self::Off),
            _ => None,
        }
    }

    fn protocol(self) -> u32 {
        match self {
            Self::Main => 0,
            Self::Off => 1,
        }
    }
}

/// The entity data entries of a player that clients draw.
#[derive(Debug, Clone, Copy)]
pub struct PlayerEntityData {
    flags: u8,
    air: i32,
    pose: u8,
    frozen: i32,
    health: f32,
    effects: ShownEffects,
    bed: Option<(i32, i32, i32)>,
    main_hand: u8,
    skin_parts: u8,
    absorption: f32,
}

impl PlayerEntityData {
    /// Each entry's default value (minecraft.wiki entity metadata); entries
    /// equal to it are left out when a player is first sent.
    pub const DEFAULTS: Self = Self {
        flags: 0,
        air: FULL_AIR,
        pose: POSE_STANDING,
        frozen: 0,
        health: 1.0,
        effects: ShownEffects::NONE,
        bed: None,
        main_hand: MAIN_HAND_RIGHT,
        skin_parts: 0,
        absorption: 0.0,
    };

    /// The entries of `player` now.
    pub fn of(player: &Player) -> Self {
        Self {
            flags: entity_flags(player),
            air: player.health.exposure.air,
            // The bed and the pose go together, without the tick in between.
            pose: shown_pose(player),
            frozen: player.health.exposure.frozen,
            health: player.health.health.max(0.0),
            effects: if player.game_mode == GameMode::Spectator {
                ShownEffects::NONE
            } else {
                player.effects.shown()
            },
            bed: player.asleep.map(|asleep| asleep.bed()),
            main_hand: player.main_hand,
            skin_parts: player.skin_parts,
            absorption: player.health.absorption,
        }
    }

    /// `Set Entity Data` with the entries that differ from `base`, in index
    /// order; `None` when none differ.
    pub fn changes_from(
        &self,
        base: &Self,
        entity_id: i32,
        particle_id: impl Fn(&str) -> Option<u32>,
    ) -> Option<Packet> {
        let mut body = Vec::with_capacity(24);
        put_varint(entity_id as u32, &mut body);
        let start = body.len();
        if self.flags != base.flags {
            body.extend([META_ENTITY_FLAGS, TYPE_BYTE, self.flags]);
        }
        if self.air != base.air {
            body.extend([META_AIR, TYPE_VARINT]);
            put_varint(self.air as u32, &mut body);
        }
        if self.pose != base.pose {
            body.extend([META_POSE, TYPE_POSE]);
            put_varint(u32::from(self.pose), &mut body);
        }
        if self.frozen != base.frozen {
            body.extend([META_FROZEN, TYPE_VARINT]);
            put_varint(self.frozen as u32, &mut body);
        }
        if self.health.to_bits() != base.health.to_bits() {
            body.extend([META_HEALTH, TYPE_FLOAT]);
            body.extend(self.health.to_be_bytes());
        }
        if self.effects != base.effects {
            body.extend([META_PARTICLES, TYPE_PARTICLES]);
            self.effects.put_particles(particle_id, &mut body);
        }
        if self.effects.faint != base.effects.faint {
            body.extend([META_FAINT, TYPE_BOOLEAN, u8::from(self.effects.faint)]);
        }
        if self.bed != base.bed {
            body.extend([META_BED, TYPE_OPTIONAL_BLOCK_POS]);
            body.push(u8::from(self.bed.is_some()));
            if let Some((x, y, z)) = self.bed {
                body.extend(pack_block_position(x, y, z).to_be_bytes());
            }
        }
        if self.main_hand != base.main_hand {
            body.extend([META_MAIN_HAND, TYPE_HUMANOID_ARM]);
            put_varint(u32::from(self.main_hand), &mut body);
        }
        if self.skin_parts != base.skin_parts {
            body.extend([META_SKIN_PARTS, TYPE_BYTE, self.skin_parts]);
        }
        if self.absorption.to_bits() != base.absorption.to_bits() {
            body.extend([META_ABSORPTION, TYPE_FLOAT]);
            body.extend(self.absorption.to_be_bytes());
        }
        if body.len() == start {
            return None;
        }
        body.push(META_END);
        Some(Packet {
            id: clientbound::SET_ENTITY_DATA,
            body,
        })
    }
}

/// The entity flags byte of `player`. Every flag RustMC tracks is set here,
/// so that sending one change never clears another.
fn entity_flags(player: &Player) -> u8 {
    // Without it, others would see the whole body of a spectator.
    let is_invisible =
        player.game_mode == GameMode::Spectator || player.effects.has(EffectKind::Invisibility);
    [
        (player.health.exposure.fire > 0, FLAG_ON_FIRE),
        (player.sneaking, FLAG_CROUCHING),
        (player.sprinting, FLAG_SPRINTING),
        (player.swims, FLAG_SWIMMING),
        (is_invisible, FLAG_INVISIBLE),
        (player.effects.has(EffectKind::Glowing), FLAG_GLOWING),
    ]
    .into_iter()
    .filter(|(is_so, _)| *is_so)
    .fold(0, |flags, (_, flag)| flags | flag)
}

/// The pose of `player` now, who leaves the pose of a sleeper with the bed. The others follow
/// their body, a tick after what they do.
fn shown_pose(player: &Player) -> u8 {
    match player.health.body {
        _ if player.asleep.is_some() => POSE_SLEEPING,
        Body::Standing | Body::Sleeping => POSE_STANDING,
        Body::Crouching => POSE_CROUCHING,
        Body::Crawling => POSE_SWIMMING,
    }
}

/// The six visible equipment slots, in `Set Equipment` order, by reference.
pub(super) fn equipment_refs(inventory: &PlayerInventory) -> [Option<&ItemStack>; EQUIPMENT_SLOTS] {
    [
        inventory.held_item(),
        inventory.get_slot(OFF_HAND_SLOT),
        inventory.get_slot(FEET_SLOT),
        inventory.get_slot(LEGS_SLOT),
        inventory.get_slot(CHEST_SLOT),
        inventory.get_slot(HEAD_SLOT),
    ]
}

/// The six visible equipment slots, owned, as last sent to viewers.
pub(super) fn visible_equipment(
    inventory: &PlayerInventory,
) -> [Option<ItemStack>; EQUIPMENT_SLOTS] {
    equipment_refs(inventory).map(|stack| stack.cloned())
}

/// Encodes `Swing Animation` (123).
pub fn swing_animation_packet(entity_id: i32, hand: Hand, animation: SwingAnimation) -> Packet {
    let mut body = Vec::with_capacity(8);
    put_varint(entity_id as u32, &mut body);
    put_varint(hand.protocol(), &mut body);
    put_varint(animation.kind, &mut body);
    put_varint(animation.duration, &mut body);
    Packet {
        id: clientbound::SWING_ANIMATION,
        body,
    }
}

/// One entry of `Set Equipment`: the slot and what it now holds. `None`
/// empties the slot, which only happens live: a player who comes into view
/// starts with empty slots, so only filled ones are sent then.
pub type EquipmentEntry = (u8, Option<ItemStack>);

/// Encodes `Set Equipment` (104); `None` when `entries` is empty or an item
/// cannot be encoded.
pub fn set_equipment_packet(
    entity_id: i32,
    entries: &[EquipmentEntry],
    ids: &ProtocolIds,
    dynamic: &DynamicRegistryIds,
) -> Option<Packet> {
    if entries.is_empty() {
        return None;
    }
    let mut body = Vec::new();
    put_varint(entity_id as u32, &mut body);
    for (index, (slot, stack)) in entries.iter().enumerate() {
        let mut marker = *slot;
        if index + 1 < entries.len() {
            marker |= EQUIPMENT_CONTINUE_BIT;
        }
        body.push(marker);
        encode_slot(stack, ids, dynamic, &mut body).ok()?;
    }
    Some(Packet {
        id: clientbound::SET_EQUIPMENT,
        body,
    })
}

impl Game {
    /// Sends `packet` about `entity_id` to everyone who sees it, and to the
    /// player itself when `to_self`.
    pub(super) fn send_about(
        &self,
        actor: ConnectionId,
        entity_id: i32,
        packet: &Arc<Packet>,
        to_self: bool,
    ) {
        for (&viewer_id, viewer) in &self.players {
            let receives = if viewer_id == actor {
                to_self
            } else {
                viewer.seen.contains(&entity_id)
            };
            if receives {
                viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
            }
        }
    }

    /// What a viewer needs when `player` comes into view: its entity data as
    /// the other viewers have it, its non-empty equipment, and its eating
    /// pose. A change still on its way reaches everyone with the next sync.
    pub(super) fn appearance_packets(&self, player: &Player) -> Vec<Packet> {
        let mut packets = Vec::new();
        if let Some(data) =
            player
                .synced
                .changes_from(&PlayerEntityData::DEFAULTS, player.entity_id, |name| {
                    self.ids.particle_type_id(name)
                })
        {
            packets.push(data);
        }
        let id_of = |name: &str| self.ids.attribute_id(name);
        packets.extend(player.attributes.whole(player.entity_id, id_of));
        let worn: Vec<EquipmentEntry> = equipment_refs(&player.inventory)
            .into_iter()
            .enumerate()
            .filter_map(|(slot, stack)| Some((slot as u8, Some(stack?.clone()))))
            .collect();
        if let Some(equipment) =
            set_equipment_packet(player.entity_id, &worn, &self.ids, &self.dynamic_ids)
        {
            packets.push(equipment);
        }
        if let Some(state) = &player.in_use {
            packets.push(super::using::hand_active_metadata_packet(
                player.entity_id,
                true,
                state.hand == 1,
            ));
        }
        packets
    }

    /// Sends a player their own entity data whole, as official 26.3 does
    /// after a join and after a respawn, where the client starts with a new
    /// player. The per-tick sync goes on from what viewers were last sent.
    pub(super) fn send_own_entity_data(&self, id: ConnectionId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let now = PlayerEntityData::of(player);
        if let Some(packet) =
            now.changes_from(&PlayerEntityData::DEFAULTS, player.entity_id, |name| {
                self.ids.particle_type_id(name)
            })
        {
            player.handle.send(Outgoing::Packet(packet));
        }
    }

    /// Sends each player's changed entity data to them and to their viewers.
    pub(super) fn sync_entity_data(&mut self) {
        let mut changes: Vec<(ConnectionId, i32, Arc<Packet>)> = Vec::new();
        for (&id, player) in &mut self.players {
            let now = PlayerEntityData::of(player);
            if let Some(packet) = now.changes_from(&player.synced, player.entity_id, |name| {
                self.ids.particle_type_id(name)
            }) {
                changes.push((id, player.entity_id, Arc::new(packet)));
                player.is_changed = true;
            }
            player.synced = now;
        }
        for (id, entity_id, packet) in changes {
            self.send_about(id, entity_id, &packet, true);
        }
    }

    /// Shows a mob strike with its hand.
    pub(super) fn show_mob_swing(&self, entity_id: i32) {
        self.tell_who_sees(
            entity_id,
            swing_animation_packet(entity_id, Hand::Main, SwingAnimation::DEFAULT),
        );
    }

    /// Broadcasts the swing of an attack or punch with the main hand item.
    fn broadcast_attack_swing(&self, id: ConnectionId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let held = player.inventory.held_item().map(ItemStack::item);
        let animation = self.items.attack_animation(held);
        let packet = Arc::new(swing_animation_packet(
            player.entity_id,
            Hand::Main,
            animation,
        ));
        self.send_about(id, player.entity_id, &packet, false);
    }

    /// Broadcasts the swing of a block use or placement that succeeded with
    /// `hand`.
    pub(super) fn broadcast_use_swing(&self, id: ConnectionId, hand: Hand) {
        for packet in self.use_swing(id, hand) {
            if let Some(player) = self.players.get(&id) {
                self.send_about(id, player.entity_id, &packet, false);
            }
        }
    }

    /// Shows a player their own swing, when their client leaves it to the server
    /// what a click does.
    pub(super) fn show_own_swing(&self, id: ConnectionId, hand: Hand) {
        for packet in self.use_swing(id, hand) {
            if let Some(player) = self.players.get(&id) {
                player.handle.send(Outgoing::Shared(packet));
            }
        }
    }

    /// Shows how a player uses an item on a mob: to the others, and to themselves
    /// if their client leaves it to the server what the click did.
    pub(super) fn show_mob_use(&self, id: ConnectionId, hand: Hand, to_self: bool) {
        if let Some(packet) = self.use_swing(id, hand).pop()
            && let Some(player) = self.players.get(&id)
        {
            self.send_about(id, player.entity_id, &packet, to_self);
        }
    }

    fn use_swing(&self, id: ConnectionId, hand: Hand) -> Vec<Arc<Packet>> {
        let Some(player) = self.players.get(&id) else {
            return Vec::new();
        };
        let stack = match hand {
            Hand::Main => player.inventory.held_item(),
            Hand::Off => player.inventory.get_slot(OFF_HAND_SLOT),
        };
        let animation = self.items.interact_animation(stack.map(ItemStack::item));
        let packet = Arc::new(swing_animation_packet(player.entity_id, hand, animation));
        vec![packet; USE_SWING_PACKETS]
    }

    /// Broadcasts Entity Event 55 (swap hands) to viewers after swapping
    /// hands, as official 26.3 does instead of resending equipment.
    pub(super) fn broadcast_swap_hands(&self, actor_id: ConnectionId, entity_id: i32) {
        let mut body = Vec::with_capacity(5);
        body.extend(entity_id.to_be_bytes());
        body.push(ENTITY_EVENT_SWAP_HANDS);
        let packet = Arc::new(Packet {
            id: clientbound::ENTITY_EVENT,
            body,
        });
        self.send_about(actor_id, entity_id, &packet, false);
    }

    /// Handles `punch` (46): the body is empty (official 26.3 disconnects a
    /// client that sends more); the main hand swings.
    pub(super) fn punch(&mut self, id: ConnectionId, body: &[u8]) -> Result<(), &'static str> {
        if !body.is_empty() {
            return Err(reason::BAD_PACKET);
        }
        let now = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return Ok(());
        };
        player.struck_at = now;
        if player.may_strike(now) {
            self.broadcast_attack_swing(id);
        }
        Ok(())
    }

    /// The view distance of a player who asked for `wanted` chunks: no more than the
    /// server allows. Who did not say gets all of that.
    pub(super) fn view_distance_for(&self, wanted: u8) -> u8 {
        let most = self.config.view_distance;
        match wanted {
            0 => most,
            wanted => wanted.max(*VIEW_DISTANCE.start()).min(most),
        }
    }

    /// Handles play-phase `client_information` (14): records the skin
    /// layers, main arm and chat setting; the next tick's sync sends what others
    /// can see of them.
    pub(super) fn client_information(
        &mut self,
        id: ConnectionId,
        body: &[u8],
    ) -> Result<(), &'static str> {
        let settings = parse_client_settings(body).map_err(|_| reason::BAD_PACKET)?;
        let view_distance = self.view_distance_for(settings.view_distance);
        if let Some(player) = self.players.get_mut(&id) {
            player.view.want_distance(view_distance);
            player.skin_parts = settings.skin_parts;
            player.main_hand = settings.main_hand;
            player.chat_mode = settings.chat_mode;
        }
        Ok(())
    }

    /// Sends `Set Equipment` to viewers for every slot that changed since
    /// the last one sent. Only changed stacks are copied; when a packet
    /// cannot be encoded the snapshot stays, so the change is tried again.
    pub(super) fn sync_equipment(&mut self) {
        let mut updates: Vec<(ConnectionId, i32, Arc<Packet>)> = Vec::new();
        for (&id, player) in &mut self.players {
            let changed: Vec<EquipmentEntry> = equipment_refs(&player.inventory)
                .into_iter()
                .zip(&player.last_equipment)
                .enumerate()
                .filter(|(_, (now, sent))| *now != sent.as_ref())
                .map(|(slot, (now, _))| (slot as u8, now.cloned()))
                .collect();
            let Some(packet) =
                set_equipment_packet(player.entity_id, &changed, &self.ids, &self.dynamic_ids)
            else {
                continue;
            };
            for (slot, stack) in changed {
                player.last_equipment[usize::from(slot)] = stack;
            }
            updates.push((id, player.entity_id, Arc::new(packet)));
        }
        for (actor_id, entity_id, packet) in updates {
            self.send_about(actor_id, entity_id, &packet, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: PlayerEntityData = PlayerEntityData {
        flags: FLAG_CROUCHING,
        air: FULL_AIR,
        pose: POSE_CROUCHING,
        frozen: 0,
        health: 15.0,
        effects: ShownEffects::NONE,
        bed: None,
        main_hand: 0,
        skin_parts: 0x05,
        absorption: 0.0,
    };

    #[test]
    fn entity_data_sends_only_changed_entries_in_index_order() {
        // Official 26.3, entity 1: join (health 20, skins 0x7f).
        let joined = PlayerEntityData {
            health: 20.0,
            skin_parts: 0x7f,
            ..PlayerEntityData::DEFAULTS
        };
        assert_eq!(
            joined
                .changes_from(&PlayerEntityData::DEFAULTS, 1, |_| None)
                .expect("join")
                .body,
            [
                0x01, 0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0x10, 0x00, 0x7f, 0xff
            ]
        );
        // Sneaking: the flag alone, then the pose alone a tick later.
        let flag = PlayerEntityData {
            flags: FLAG_CROUCHING,
            ..joined
        };
        assert_eq!(
            flag.changes_from(&joined, 1, |_| None).expect("flag").body,
            [0x01, 0x00, 0x00, 0x02, 0xff]
        );
        let pose = PlayerEntityData {
            pose: POSE_CROUCHING,
            ..flag
        };
        assert_eq!(
            pose.changes_from(&flag, 1, |_| None).expect("pose").body,
            [0x01, 0x06, 0x14, 0x05, 0xff]
        );
        // Left arm and skins 0x05 in one Client Information: both entries.
        let info = PlayerEntityData {
            main_hand: 0,
            skin_parts: 0x05,
            ..joined
        };
        assert_eq!(
            info.changes_from(&joined, 1, |_| None).expect("info").body,
            [0x01, 0x0f, 0x2a, 0x00, 0x10, 0x00, 0x05, 0xff]
        );
        // Damage to 17: the health entry alone.
        let hurt = PlayerEntityData {
            health: 17.0,
            ..joined
        };
        assert_eq!(
            hurt.changes_from(&joined, 1, |_| None).expect("hurt").body,
            [0x01, 0x09, 0x03, 0x41, 0x88, 0x00, 0x00, 0xff]
        );
        // The first tick in powder snow: the frost alone.
        let cold = PlayerEntityData {
            frozen: 1,
            ..joined
        };
        assert_eq!(
            cold.changes_from(&joined, 1, |_| None).expect("cold").body,
            [0x01, 0x07, 0x01, 0x01, 0xff]
        );
        assert!(joined.changes_from(&joined, 1, |_| None).is_none());
        // Every entry differing: all five, in index order.
        assert_eq!(
            ALL.changes_from(&PlayerEntityData::DEFAULTS, 1, |_| None)
                .expect("all")
                .body,
            [
                0x01, 0x00, 0x00, 0x02, 0x06, 0x14, 0x05, 0x09, 0x03, 0x41, 0x70, 0x00, 0x00, 0x0f,
                0x2a, 0x00, 0x10, 0x00, 0x05, 0xff
            ]
        );
    }

    #[test]
    fn swing_packets_carry_the_items_animation() {
        // Official 26.3 for entity 1: empty hand, then a wooden spear.
        assert_eq!(
            swing_animation_packet(1, Hand::Main, SwingAnimation::DEFAULT).body,
            [0x01, 0x00, 0x01, 0x06]
        );
        let spear = SwingAnimation {
            kind: 2,
            duration: 13,
        };
        assert_eq!(
            swing_animation_packet(1, Hand::Main, spear).body,
            [0x01, 0x00, 0x02, 0x0d]
        );
        assert_eq!(
            swing_animation_packet(1, Hand::Off, SwingAnimation::DEFAULT).body,
            [0x01, 0x01, 0x01, 0x06]
        );
        assert_eq!(Hand::from_protocol(2), None);
    }

    #[test]
    fn set_equipment_matches_official_26_3_bytes() {
        let ids = ProtocolIds::default();
        let dynamic = DynamicRegistryIds::default();
        // Official 26.3, entity 1: main hand cleared -> 01 00 00.
        let packet = set_equipment_packet(1, &[(0, None)], &ids, &dynamic).expect("packet");
        assert_eq!(packet.id, clientbound::SET_EQUIPMENT);
        assert_eq!(packet.body, [0x01, 0x00, 0x00]);
        // Two slots: the first carries the continue bit.
        let packet =
            set_equipment_packet(1, &[(0, None), (5, None)], &ids, &dynamic).expect("packet");
        assert_eq!(packet.body, [0x01, 0x80, 0x00, 0x05, 0x00]);
        assert!(set_equipment_packet(1, &[], &ids, &dynamic).is_none());
    }
}
