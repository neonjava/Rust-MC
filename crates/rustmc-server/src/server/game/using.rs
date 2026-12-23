//! What a player does while the use button is held: eating, drinking, drawing a
//! bow, holding a shield up.
//!
//! Why: all of these start, are shown to others, and end in the same way; what
//! happens meanwhile differs.
//! Done: starting, the arm others see, and stopping when the item is no longer in
//! that hand, the player dies or watches only.
//! TODO: spyglasses, crossbows, tridents and brushes.
//!
//! Sources: `Set Entity Data` bytes and the order of packets as measured on the
//! official Java 26.3 server (docs/PROVENANCE.md, docs/provenance/bows.md).

use std::sync::Arc;

use super::Game;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::world::inventory::OFF_HAND_SLOT;

/// LivingEntity metadata index for hand-active flags (`0x01` active, `0x02` offhand).
const ENTITY_DATA_HAND_FLAGS_INDEX: u8 = 8;
/// Entity metadata serializer ID for Byte.
const ENTITY_DATA_TYPE_BYTE: u8 = 0;
/// End-of-metadata-list terminator byte.
const ENTITY_DATA_END: u8 = 0xFF;
const HAND_ACTIVE_BIT: u8 = 0x01;
const HAND_OFFHAND_BIT: u8 = 0x02;

/// An item a player is using.
#[derive(Debug, Clone, PartialEq)]
pub struct InUse {
    /// `0` = main hand, `1` = offhand.
    pub hand: u8,
    /// Inventory slot that has the item (`0..9` or `OFF_HAND_SLOT`).
    pub slot: u8,
    /// Namespaced ID of the item; another one in the slot ends it.
    pub item: String,
    pub what: Use,
}

/// What the player does with it.
#[derive(Debug, Clone, PartialEq)]
pub enum Use {
    /// Eats or drinks it, for `remaining` of `total` ticks.
    Consume { remaining: u32, total: u32 },
    /// Draws a bow.
    Draw {
        /// The tick it began in.
        since: u64,
        /// Where the player was in the last tick.
        position: [f64; 3],
        /// How far they moved in it. An arrow keeps that speed.
        step: [f64; 3],
    },
    /// Holds a shield up since that tick.
    Block { since: u64 },
}

/// Encodes `Set Entity Data` (packet 101) for LivingEntity hand-active bitmask.
pub fn hand_active_metadata_packet(entity_id: i32, active: bool, offhand: bool) -> Packet {
    let mut flags = 0u8;
    if active {
        flags |= HAND_ACTIVE_BIT;
    }
    if offhand {
        flags |= HAND_OFFHAND_BIT;
    }
    let mut body = Vec::with_capacity(8);
    put_varint(entity_id as u32, &mut body);
    body.push(ENTITY_DATA_HAND_FLAGS_INDEX);
    body.push(ENTITY_DATA_TYPE_BYTE);
    body.push(flags);
    body.push(ENTITY_DATA_END);
    Packet {
        id: clientbound::SET_ENTITY_DATA,
        body,
    }
}

impl Game {
    /// Shows the player and all who see them that the arm goes up or down.
    pub(super) fn show_hand(&self, id: ConnectionId, entity_id: i32, hand: u8, active: bool) {
        let packet = Arc::new(hand_active_metadata_packet(entity_id, active, hand == 1));
        for (&viewer_id, viewer) in &self.players {
            if viewer_id == id || viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Lets a player begin to use an item.
    pub(super) fn start_using(&mut self, id: ConnectionId, state: InUse) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let (entity_id, hand) = (player.entity_id, state.hand);
        player.in_use = Some(state);
        self.show_hand(id, entity_id, hand, true);
    }

    /// Ends the use of an item without any effect.
    pub(super) fn stop_using(&mut self, id: ConnectionId) {
        let stopped = self
            .players
            .get_mut(&id)
            .and_then(|player| Some((player.entity_id, player.in_use.take()?.hand)));
        if let Some((entity_id, hand)) = stopped {
            self.show_hand(id, entity_id, hand, false);
        }
    }

    /// The player let go of the use button.
    pub(super) fn release_use(&mut self, id: ConnectionId) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let state = player.in_use.clone().filter(|state| player.can_use(state));
        if let Some(state) = state
            && let Use::Draw { since, step, .. } = state.what
        {
            self.shoot_bow(id, state.slot, self.tick.saturating_sub(since), step);
        }
        self.stop_using(id);
    }

    /// One tick of everything that players are using.
    pub(super) fn tick_using(&mut self) {
        self.end_cooldowns();
        let active: Vec<(ConnectionId, InUse)> = self
            .players
            .iter()
            .filter_map(|(&id, player)| Some((id, player.in_use.clone()?)))
            .collect();
        for (id, state) in active {
            let Some(player) = self.players.get_mut(&id) else {
                continue;
            };
            if !player.can_use(&state) {
                self.stop_using(id);
                continue;
            }
            match state.what {
                Use::Consume { .. } => self.go_on_consuming(id, state),
                Use::Block { .. } => {}
                Use::Draw { .. } => {
                    let now = player.position;
                    if let Some(InUse {
                        what: Use::Draw { position, step, .. },
                        ..
                    }) = &mut player.in_use
                    {
                        *step = std::array::from_fn(|axis| now[axis] - position[axis]);
                        *position = now;
                    }
                }
            }
        }
    }
}

impl super::Player {
    /// Whether the item in use is still in that hand of someone who may use it.
    pub(super) fn can_use(&self, state: &InUse) -> bool {
        let slot = match state.hand {
            0 => self.inventory.held_slot(),
            _ => OFF_HAND_SLOT,
        };
        let item = self.inventory.get_slot(slot);
        !self.health.dead
            && self.game_mode != GameMode::Spectator
            && slot == state.slot
            && item.is_some_and(|stack| stack.item() == state.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_active_metadata_matches_official_26_3_wire_bytes() {
        // Measured on official 26.3 for entity_id = 5083 (varint db 27):
        // mainhand start: db27 08 00 01 ff
        // mainhand stop:  db27 08 00 00 ff
        // offhand start:  db27 08 00 03 ff
        // offhand stop:   db27 08 00 02 ff
        assert_eq!(
            hand_active_metadata_packet(5083, true, false).body,
            vec![0xdb, 0x27, 0x08, 0x00, 0x01, 0xff]
        );
        assert_eq!(
            hand_active_metadata_packet(5083, false, false).body,
            vec![0xdb, 0x27, 0x08, 0x00, 0x00, 0xff]
        );
        assert_eq!(
            hand_active_metadata_packet(5083, true, true).body,
            vec![0xdb, 0x27, 0x08, 0x00, 0x03, 0xff]
        );
        assert_eq!(
            hand_active_metadata_packet(5083, false, true).body,
            vec![0xdb, 0x27, 0x08, 0x00, 0x02, 0xff]
        );
    }
}
