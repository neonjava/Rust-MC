//! Players shooting with a bow.
//!
//! Why: the server decides how far a bow was drawn, or a changed client could
//! shoot at full strength every tick.
//! Done: who may draw, the strength by the time drawn, the spread, which arrow is
//! taken, the speed of the shooter, wear, and Creative.
//! TODO: enchantments of the bow; crossbows.
//!
//! Sources: 60 shots after 2 to 30 ticks, and what each needed and cost, on the
//! official Java 26.3 server (docs/provenance/bows.md).

use super::{Shooter, Shot};
use crate::item::ItemStack;
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::reach::eye_position;
use crate::server::game::using::{InUse, Use};
use crate::server::join::GameMode;
use crate::storage::arrows::{ARROW, Pickup, SavedArrow};
use crate::world::inventory::{OFF_HAND_SLOT, PlayerInventory};

const BOW: &str = "minecraft:bow";
/// Ticks until a bow is drawn all the way.
const FULL_DRAW: f64 = 20.0;
/// The least strength that lets an arrow go.
const WEAKEST: f64 = 0.1;
/// Blocks per tick of an arrow at full strength.
const SPEED: f64 = 3.0;
/// The furthest an arrow strays on each axis, as a part of its speed.
const SPREAD: f64 = 0.017_227_5;
const DAMAGE: f64 = 2.0;
/// The arrow starts this far below the eyes.
const BELOW_EYES: f64 = 0.1;
/// A shooter who moved farther than this in a tick was moved by the server.
const FASTEST_STEP: f64 = 4.0;
/// The slots of the hotbar and the bag.
const CARRIED: std::ops::Range<u8> = 0..36;

/// How strong a shot is after `ticks` of drawing, from 0 to 1.
fn strength(ticks: u64) -> f64 {
    let drawn = (ticks as f64 / FULL_DRAW).min(1.0);
    (drawn * drawn + drawn * 2.0) / 3.0
}

/// The slot with the arrow that is shot next: hands first, then the bag.
fn arrow_slot(inventory: &PlayerInventory) -> Option<u8> {
    let hands = [OFF_HAND_SLOT, inventory.held_slot()];
    hands.into_iter().chain(CARRIED).find(|slot| {
        let stack = inventory.get_slot(*slot);
        stack.is_some_and(|stack| SavedArrow::kind_of(stack.item()).is_some())
    })
}

/// The direction somebody looks in, of length 1.
pub(in crate::server::game) fn look(yaw: f32, pitch: f32) -> [f64; 3] {
    let [yaw, pitch] = [yaw, pitch].map(|angle| f64::from(angle).to_radians());
    [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ]
}

impl Game {
    /// Begins to draw the bow in `slot`. Returns whether `stack` is a bow.
    pub(in crate::server::game) fn draw_bow(
        &mut self,
        id: ConnectionId,
        hand: u8,
        slot: u8,
        stack: &ItemStack,
    ) -> bool {
        if stack.item() != BOW {
            return false;
        }
        let since = self.tick;
        let Some(player) = self.players.get(&id) else {
            return true;
        };
        if player.game_mode != GameMode::Creative && arrow_slot(&player.inventory).is_none() {
            return true;
        }
        let position = player.position;
        self.stop_using(id);
        let state = InUse {
            hand,
            slot,
            item: BOW.to_owned(),
            what: Use::Draw {
                since,
                position,
                step: [0.0; 3],
            },
        };
        self.start_using(id, state);
        true
    }

    /// Shoots the bow in `slot` that was drawn for `ticks`, by a player who moved
    /// by `step` in the last one.
    pub(in crate::server::game) fn shoot_bow(
        &mut self,
        id: ConnectionId,
        slot: u8,
        ticks: u64,
        step: [f64; 3],
    ) {
        let strength = strength(ticks);
        let Some(player) = self.players.get(&id).filter(|_| strength >= WEAKEST) else {
            return;
        };
        let creative = player.game_mode == GameMode::Creative;
        let from = arrow_slot(&player.inventory);
        let arrow = from.and_then(|slot| player.inventory.get_slot(slot));
        let one = arrow.and_then(|stack| Some(stack.clone().split(1).ok()?.0));
        let stack = match one {
            Some(arrow) => arrow,
            None if creative => match ItemStack::try_new(ARROW, 1, 1) {
                Ok(arrow) => arrow,
                Err(_) => return,
            },
            None => return,
        };
        let feet = player.position;
        let [x, eyes, z] = eye_position(feet, player.sneaking);
        let shooter = Shooter {
            entity_id: player.entity_id,
            uuid: player.profile.uuid,
            name: player.profile.name.clone(),
            is_player: true,
        };
        let direction = look(player.yaw, player.pitch);
        let [dx, dy, dz] = step;
        let moved = if step.iter().any(|part| part.abs() > FASTEST_STEP) {
            [0.0; 3]
        } else {
            [dx, if player.on_ground { 0.0 } else { dy }, dz]
        };
        // A number around 0, more often close to it, and never beyond 1.
        let mut chance = || self.random.next_double() - self.random.next_double();
        let velocity = std::array::from_fn(|axis| {
            (direction[axis] + SPREAD * chance()) * SPEED * strength + moved[axis]
        });
        let shot = Shot {
            shooter,
            from: [x, eyes - BELOW_EYES, z],
            velocity,
            damage: DAMAGE,
            is_critical: strength >= 1.0,
            effect: None,
            stack,
            pickup: if creative {
                Pickup::Creative
            } else {
                Pickup::Everybody
            },
        };
        if self.shoot_arrow(shot).is_none() {
            return;
        }
        let pitch = 1.0 / (self.random.next_float() * 0.4 + 1.2) + strength as f32 * 0.5;
        self.play_combat_sound(feet, "minecraft:entity.arrow.shoot", 1.0, pitch);
        if creative {
            return;
        }
        self.wear_item(id, slot, 1);
        if let (Some(from), Some(player)) = (from, self.players.get_mut(&id)) {
            let before = player.slots();
            // It was just there; if not, nothing is taken.
            let _ = player.inventory.consume(from, 1);
            player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_is_as_strong_as_measured_after_each_time() {
        // Ticks drawn, and the speed of the arrow on the official server.
        for (ticks, speed) in [
            (3, 0.3225),
            (4, 0.44),
            (10, 1.25),
            (16, 2.24),
            (20, 3.0),
            (90, 3.0),
        ] {
            assert!((strength(ticks) * SPEED - speed).abs() < 1.0e-9, "{ticks}");
        }
        assert!(strength(2) < WEAKEST && strength(3) >= WEAKEST);
        assert!(strength(19) < 1.0);
    }

    #[test]
    fn the_arrow_in_the_off_hand_goes_first() {
        let stack = |item: &str| Some(ItemStack::try_new(item, 3, 64).unwrap());
        let mut inventory = PlayerInventory::new();
        assert_eq!(arrow_slot(&inventory), None);
        inventory.set_slot(20, stack(ARROW)).unwrap();
        inventory.set_slot(3, stack("minecraft:stone")).unwrap();
        assert_eq!(arrow_slot(&inventory), Some(20));
        inventory
            .set_slot(5, stack("minecraft:tipped_arrow"))
            .unwrap();
        assert_eq!(arrow_slot(&inventory), Some(5));
        inventory
            .set_slot(OFF_HAND_SLOT, stack("minecraft:spectral_arrow"))
            .unwrap();
        assert_eq!(arrow_slot(&inventory), Some(OFF_HAND_SLOT));
    }

    #[test]
    fn a_player_shoots_where_they_look() {
        let is_near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1.0e-6);
        assert!(is_near(look(0.0, 0.0), [0.0, 0.0, 1.0]));
        assert!(is_near(look(90.0, 0.0), [-1.0, 0.0, 0.0]));
        assert!(is_near(look(0.0, -90.0), [0.0, 1.0, 0.0]));
    }
}
