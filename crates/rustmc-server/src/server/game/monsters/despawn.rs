//! Monsters going away when players leave them behind.
//!
//! Why: without it, every monster that ever appeared stays in the world, and
//! a much explored world fills up with them.
//!
//! Measured on the official Java 26.3 server
//! (docs/provenance/animals-and-monsters.md), with the distance from a monster
//! to the nearest player who is not a spectator:
//! - beyond 128 blocks it goes at once;
//! - after 600 ticks with no player within 32 blocks and no hit, it goes with
//!   a chance of 1 in 800 each tick while it is farther than 32 blocks;
//! - one with `PersistenceRequired` stays, as a name tag makes it; a name
//!   alone does not keep it;
//! - an enderman stays while it carries a block.
//!
//! With only spectators, nothing goes.
//!
//! Done: all of the above, for every kind of monster.
//! TODO: the official server counts the 600 ticks faster for a monster in
//! bright light (not measured); monsters riding something or holding an item
//! they picked up stay there, which RustMC has no use for yet.
//!
//! Sources: measurements on the official Java 26.3 server.

use super::Monster;
use crate::server::game::Game;
use crate::storage::nbt::Tag;

/// Farther than this from every player, a monster goes at once.
const GONE_BEYOND: f64 = 128.0;
/// Ticks left alone before chance can take a monster.
const LEFT_ALONE_TICKS: u32 = 600;
/// The chance after that is 1 in this, each tick.
const ODDS: u32 = 800;
/// The tag of a mob that never goes away.
const PERSISTENCE: &str = "PersistenceRequired";

/// Whether a monster goes that has no player near for `alone` ticks and is `away` blocks
/// squared from the nearest one; `roll` is a number below [`ODDS`], 0 for the unlucky one.
fn goes(alone: u32, away: f64, roll: u32) -> bool {
    away > GONE_BEYOND * GONE_BEYOND || alone > LEFT_ALONE_TICKS && roll == 0
}

pub(super) fn stays_for_good(mob: &Monster) -> bool {
    if mob.ender.as_ref().is_some_and(|ender| ender.load.is_some()) {
        return true;
    }
    mob.other
        .get(PERSISTENCE)
        .and_then(Tag::as_i32)
        .is_some_and(|value| value != 0)
}

impl Game {
    /// Removes the monsters that players have left behind.
    pub(super) fn despawn_far_monsters(&mut self) {
        let players = self.company();
        let mut gone = Vec::new();
        for (&entity_id, mob) in &mut self.monsters {
            if mob.dying_ticks.is_some() {
                continue;
            }
            let alone = mob.mind.idle.waits(mob.position, &players);
            if players.is_empty() || stays_for_good(mob) {
                continue;
            }
            let away = players
                .iter()
                .map(|player| (0..3).map(|i| (player[i] - mob.position[i]).powi(2)).sum())
                .fold(f64::INFINITY, f64::min);
            let roll = self.random.next_int() % ODDS;
            if goes(alone, away, roll) {
                gone.push(entity_id);
            }
        }
        for entity_id in gone {
            if let Some(mut mob) = self.monsters.remove(&entity_id) {
                self.entity_work.note_gone(entity_id, &mut mob);
                self.remove_monster_for_viewers(entity_id);
            }
        }
    }
}

#[cfg(test)]
mod tests;
