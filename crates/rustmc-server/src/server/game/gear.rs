//! What it sounds like when a player puts armor on.
//!
//! Why: others hear that somebody arms, and the client leaves the sound of its own player to
//! the server.
//! Done: the sound of each item that comes into the slot where it is worn, by a click, a key,
//! by using it, or in Creative.
//! TODO: dispensers and commands that put armor on somebody.
//!
//! Sources: armor put on in all these ways on the official Java 26.3 server
//! (docs/provenance/visible-players.md).

use super::combat::SoundSource;
use super::{Game, Player};
use crate::item::ItemStack;
use crate::java_packets::play::serverbound;
use crate::server::connection::ConnectionId;
use crate::server::join::GameMode;
use crate::world::container::EquipmentSlot;
use crate::world::inventory::{CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT, OFF_HAND_SLOT};

/// Where players wear items.
const WORN: [EquipmentSlot; 5] = [
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
    EquipmentSlot::OffHand,
];

/// What a player wears in each place of `WORN`.
pub(super) type Gear = [Option<ItemStack>; WORN.len()];

/// The slot of the inventory in which something is worn.
pub(super) fn place_of(slot: EquipmentSlot) -> u8 {
    match slot {
        EquipmentSlot::Head => HEAD_SLOT,
        EquipmentSlot::Chest => CHEST_SLOT,
        EquipmentSlot::Legs => LEGS_SLOT,
        EquipmentSlot::Feet => FEET_SLOT,
        EquipmentSlot::OffHand => OFF_HAND_SLOT,
    }
}

fn gear_of(player: &Player) -> Gear {
    WORN.map(|slot| player.inventory.get_slot(place_of(slot)).cloned())
}

impl Game {
    /// What a player wears before a `packet` of theirs, if that can change it.
    pub(super) fn gear_before(&self, id: ConnectionId, packet: u32) -> Option<Gear> {
        let may_change = matches!(
            packet,
            serverbound::SET_CREATIVE_MODE_SLOT
                | serverbound::PLAYER_ACTION
                | serverbound::CONTAINER_CLICK
                | serverbound::USE_ITEM
        );
        may_change.then(|| self.players.get(&id).map(gear_of))?
    }

    /// Lets everybody near hear what a player put on, who wore `before` until now.
    pub(super) fn hear_new_gear(&mut self, id: ConnectionId, before: &Gear) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.health.dead || player.game_mode == GameMode::Spectator {
            return;
        }
        let at = player.position;
        let now = gear_of(player);
        for ((slot, before), now) in WORN.into_iter().zip(before).zip(now) {
            let Some(now) = now else {
                continue;
            };
            let is_same = before
                .as_ref()
                .is_some_and(|before| before.can_stack_with(&now));
            let is_worn_here = self
                .items
                .worn(now.item())
                .is_some_and(|worn| worn.slot == slot);
            if is_worn_here && !is_same {
                let sound = self.items.equip_sound(now.item()).to_owned();
                self.play_sound(SoundSource::Players, at, &sound, 1.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java_packets::play::clientbound;
    use crate::server::connection::Outgoing;
    use crate::server::game::falling::tests::{add_player, test_game};
    use crate::server::items::ItemTable;
    use std::sync::Arc;

    const PLAYER: ConnectionId = 1;
    const IRON: &str = "minecraft:item.armor.equip_iron";

    #[test]
    fn armor_is_heard_when_it_comes_into_its_own_slot() {
        let (mut game, dir) = test_game(&[(0, 0)]);
        let told = add_player(&mut game, PLAYER, [8.5, 65.0, 8.5]);
        Arc::make_mut(&mut game.ids).know_sound(IRON);
        game.items = ItemTable::from_reports(&[(
            "iron_helmet",
            r#"{"components":{"minecraft:max_stack_size":1,"minecraft:max_damage":165,
                "minecraft:equippable":{"slot":"head",
                    "equip_sound":"minecraft:item.armor.equip_iron"}}}"#,
        )]);
        let helmet = ItemStack::try_new("minecraft:iron_helmet", 1, 1).expect("stack");
        let mut heard = |slot: EquipmentSlot, stack: Option<ItemStack>| {
            let packet = serverbound::CONTAINER_CLICK;
            let before = game.gear_before(PLAYER, packet).expect("a player");
            let player = game.players.get_mut(&PLAYER).expect("player");
            let place = place_of(slot);
            player.inventory.set_slot(place, stack).expect("slot");
            game.hear_new_gear(PLAYER, &before);
            let packets = std::iter::from_fn(|| told.try_recv().ok());
            let sounds = packets.filter(
                |sent| matches!(sent, Outgoing::Shared(sent) if sent.id == clientbound::SOUND),
            );
            sounds.count()
        };
        let head = EquipmentSlot::Head;
        assert_eq!(heard(head, Some(helmet.clone())), 1, "put on");
        assert_eq!(heard(head, Some(helmet.clone())), 0, "the same one again");
        assert_eq!(heard(head, None), 0, "taken off");
        assert_eq!(heard(EquipmentSlot::OffHand, Some(helmet)), 0, "only held");
        assert!(game.gear_before(PLAYER, serverbound::ATTACK).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
