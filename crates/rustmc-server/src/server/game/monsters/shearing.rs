//! Shearing the mushrooms off a bogged.
//!
//! Why: it is the one thing players can take from a living monster.
//! Done: the two mushrooms, the sound, the worn shears, and that it lasts.
//! TODO: dispensers with shears.
//!
//! Sources: a click with shears on the official Java 26.3 server
//! (docs/provenance/animals-and-monsters.md); the official data in
//! `data/minecraft/loot_table/shearing/bogged.json`.

use super::{Monster, MonsterKind};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::animals::INTERACT_REACH;
use crate::server::game::entity_files::Kept;
use crate::server::join::GameMode;

const SHEARS: &str = "minecraft:shears";
/// It leaves this many, each of a random kind.
const MUSHROOMS: usize = 2;
const KINDS: [&str; 2] = ["minecraft:brown_mushroom", "minecraft:red_mushroom"];

impl Game {
    /// Lets a player use what they hold in `slot` on a monster.
    pub(in crate::server::game) fn use_on_monster(&mut self, id: ConnectionId, slot: u8, on: i32) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let eye = crate::server::game::reach::eye_position(player.position, player.sneaking);
        let held = player.inventory.get_slot(slot);
        let holds_shears = held.is_some_and(|stack| stack.item() == SHEARS);
        let is_creative = player.game_mode == GameMode::Creative;
        let reaches =
            |mob: &Monster| mob.distance_sq_to_eye(eye) <= INTERACT_REACH * INTERACT_REACH;
        let is_near = self.monsters.get(&on).is_some_and(reaches);
        if holds_shears && is_near && self.shear(on) && !is_creative {
            self.wear_item(id, slot, 1);
        }
    }

    /// Takes the mushrooms of a bogged. Returns whether it had some.
    pub(super) fn shear(&mut self, on: i32) -> bool {
        let bogged = self
            .monsters
            .get_mut(&on)
            .filter(|mob| mob.kind == MonsterKind::Bogged && !mob.is_sheared && mob.is_alive());
        let Some(mob) = bogged else {
            return false;
        };
        mob.is_sheared = true;
        mob.meta_dirty = true;
        let (at, chunk) = (mob.position, mob.chunk());
        let top = [at[0], at[1] + mob.bounds().1, at[2]];
        self.entity_work.note(on, chunk);
        self.play_monster_sound(at, "minecraft:entity.bogged.shear", 1.0, 1.0);
        for _ in 0..MUSHROOMS {
            let kind = KINDS[usize::from(self.random.next_bool())];
            self.drop_item_stack(kind, 1, top);
        }
        true
    }
}
