//! From how far a monster notices a player who hides from it.
//!
//! Why: sneaking, a potion of invisibility and the head of a monster are worth nothing if
//! everybody is seen from the same distance.
//! Done: sneaking, invisibility with and without armor, and the heads of zombies, skeletons
//! and creepers.
//! TODO: piglins, which do not exist yet; endermen and phantoms look for players in ways of
//! their own.
//!
//! Sources: 400 monsters of each of six kinds at different distances from ten players on the
//! official 26.3 server (docs/provenance/mob-behaviour.md); skeletons: minecraft.wiki `Mob
//! Head`.

use super::MonsterKind;
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::effects::EffectKind;
use crate::world::inventory::{CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT, PlayerInventory};

const ARMOR: [u8; 4] = [HEAD_SLOT, CHEST_SLOT, LEGS_SLOT, FEET_SLOT];

/// The part of its range from which a monster notices somebody who sneaks, who is invisible,
/// and who wears the head of its kind.
const SNEAKING: f64 = 0.8;
const INVISIBLE: f64 = 0.7;
const DISGUISED: f64 = 0.5;
/// An invisible player is known by the armor; who wears none counts as much as this part.
const BARE: f64 = 0.1;
/// Whoever is this near is always noticed.
const NEAR: f64 = 2.0;

/// The part of its range from which a monster of this `kind` notices a player.
fn shown(kind: MonsterKind, sneaks: bool, is_invisible: bool, worn: &PlayerInventory) -> f64 {
    let mut part = 1.0;
    if sneaks {
        part *= SNEAKING;
    }
    if is_invisible {
        let pieces = ARMOR.iter().filter(|&&slot| worn.get_slot(slot).is_some());
        part *= INVISIBLE * (pieces.count() as f64 / ARMOR.len() as f64).max(BARE);
    }
    let own_head = match kind {
        MonsterKind::Zombie => "minecraft:zombie_head",
        MonsterKind::Skeleton => "minecraft:skeleton_skull",
        MonsterKind::Creeper => "minecraft:creeper_head",
        _ => return part,
    };
    let head = worn.get_slot(HEAD_SLOT);
    if head.is_some_and(|head| head.item() == own_head) {
        part *= DISGUISED;
    }
    part
}

impl Game {
    /// From how far a monster of this `kind`, which sees `range` blocks, notices a player.
    pub(super) fn noticed_within(&self, id: ConnectionId, kind: MonsterKind, range: f64) -> f64 {
        let part = self.players.get(&id).map_or(1.0, |player| {
            let is_invisible = player.effects.has(EffectKind::Invisibility);
            shown(kind, player.sneaking, is_invisible, &player.inventory)
        });
        (range * part).max(NEAR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::ItemStack;
    use crate::server::game::effects::Effect;
    use crate::server::game::falling::tests::{add_player, test_game};

    #[test]
    fn who_hides_is_noticed_from_the_measured_distances() {
        let (mut game, dir) = test_game(&[]);
        let _told = add_player(&mut game, 1, [0.5, 64.0, 0.5]);
        let mut from = |sneaks: bool, is_invisible: bool, worn: &[(u8, &str)], kind| {
            let player = game.players.get_mut(&1).expect("player");
            player.sneaking = sneaks;
            player.effects.remove(EffectKind::Invisibility);
            if is_invisible {
                player
                    .effects
                    .add(EffectKind::Invisibility, Effect::plain(100));
            }
            for slot in ARMOR {
                player.inventory.set_slot(slot, None).expect("slot");
            }
            for &(slot, item) in worn {
                let item = ItemStack::try_new(item, 1, 1).expect("item");
                player.inventory.set_slot(slot, Some(item)).expect("slot");
            }
            let far = game.noticed_within(1, kind, 35.0);
            (far * 100.0).round() / 100.0
        };
        let zombie = MonsterKind::Zombie;
        let armor = ARMOR.map(|slot| (slot, "minecraft:leather_boots"));
        let head = [(HEAD_SLOT, "minecraft:zombie_head")];
        assert_eq!(from(false, false, &armor, zombie), 35.0);
        assert_eq!(from(true, false, &[], zombie), 28.0);
        assert_eq!(from(false, true, &[], zombie), 2.45);
        assert_eq!(from(false, true, &armor[..1], zombie), 6.13);
        assert_eq!(from(false, true, &armor, zombie), 24.5);
        assert_eq!(from(true, true, &armor, zombie), 19.6);
        assert_eq!(from(false, false, &head, zombie), 17.5);
        assert_eq!(from(false, false, &head, MonsterKind::Husk), 35.0);
        assert_eq!(
            from(true, true, &[], zombie),
            2.0,
            "this near anybody is noticed"
        );
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}
