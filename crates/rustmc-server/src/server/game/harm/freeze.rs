//! Freezing in powder snow: frost on the screen, slower steps and damage.
//!
//! Why: the client starts the frost by itself in powder snow, so without the
//! server's count it never goes away, and the cold is no danger.
//!
//! Measured tick by tick on the official Java 26.3 server
//! (docs/provenance/harmful-blocks.md):
//! - In powder snow the count rises by 1 per tick up to 140; outside it falls
//!   by 2 per tick. Touching the snow with any part of the body is enough.
//! - At 140 the player takes 1 damage every 40 ticks, whatever their armor.
//! - One piece of leather armor stops the count from rising. Creative players
//!   freeze as well, without damage; spectators do not.
//! - Fire and lava take the count back to 0 at once. A burning player melts
//!   the snow they touch, and the snow puts them out.
//! - While the count is above 0 and there is a block below the feet, walking
//!   is slower by `0.05 * count / 140`.
//!
//! Done: everything above; animals and monsters freeze by the same count.
//! TODO: mobs that never freeze or are hurt more, once there are any.
//!
//! Sources: measurements on the official Java 26.3 server; its item tag
//! `freeze_immune_wearables` (leather armor).

use super::super::attributes::{Attribute, Attributes, Operation};
use super::{Exposure, Hazard, Surroundings};
use crate::item::ItemStack;
use crate::storage::players::FULLY_FROZEN;
use crate::world::inventory::{CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT, PlayerInventory};

/// How much of the frost goes away per tick out of the snow.
const THAW: i32 = 2;
/// Ticks between two hits of a player who is frozen through.
const FREEZE_INTERVAL: u64 = 40;
const FREEZE_DAMAGE: f32 = 1.0;

/// How much slower a player who is frozen through walks.
const FROZEN_SLOWDOWN: f32 = -0.05;

/// Whether a player wears something that keeps the cold away.
pub(super) fn is_dressed_warm(inventory: &PlayerInventory) -> bool {
    [HEAD_SLOT, CHEST_SLOT, LEGS_SLOT, FEET_SLOT]
        .into_iter()
        .filter_map(|slot| inventory.get_slot(slot))
        .map(ItemStack::item)
        .any(|item| {
            matches!(
                item,
                "minecraft:leather_helmet"
                    | "minecraft:leather_chestplate"
                    | "minecraft:leather_leggings"
                    | "minecraft:leather_boots"
            )
        })
}

impl Exposure {
    /// Moves the frost on by one tick; the hit of one who is frozen through,
    /// if it is due on this `tick`. The cold cannot get at a `warm` one.
    pub fn tick_freezing(
        &mut self,
        at: &Surroundings,
        warm: bool,
        tick: u64,
    ) -> Option<(f32, Hazard)> {
        self.frozen = if at.in_lava || at.fire.is_some() {
            0
        } else if at.powder_snow.is_some() && !warm {
            (self.frozen + 1).min(FULLY_FROZEN)
        } else {
            (self.frozen - THAW).max(0)
        };
        (self.frozen == FULLY_FROZEN && tick.is_multiple_of(FREEZE_INTERVAL))
            .then_some((FREEZE_DAMAGE, Hazard::Freeze))
    }
}

/// Slows a player down who is `frozen` for that many ticks; at 0 they walk as
/// usual.
pub(in crate::server::game) fn slow_down(attributes: &mut Attributes, frozen: i32) {
    attributes.set_while(
        frozen > 0,
        Attribute::MovementSpeed,
        "minecraft:powder_snow",
        f64::from(FROZEN_SLOWDOWN * (frozen as f32 / FULLY_FROZEN as f32)),
        Operation::Add,
    );
}

#[cfg(test)]
mod tests;
