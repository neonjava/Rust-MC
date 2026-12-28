//! When a creeper explodes.
//!
//! Why: everybody listens for its hiss, and mob farms and traps light creepers by hand.
//! Done: swelling beside a player and shrinking when they leave; flint and steel and
//! fire charges, after which it explodes wherever everybody is.
//! TODO: nothing known.
//!
//! Sources: creepers beside players, and lit ones with the lighter near and far away, on the
//! official Java 26.3 server (docs/provenance/explosions.md).

use super::{Monster, MonsterKind};
use crate::server::connection::ConnectionId;
use crate::server::game::Game;
use crate::server::game::combat::SoundSource;
use crate::server::game::entity_files::Kept;
use crate::server::game::fire::{sound_of_lighter, spark_pitch};
use crate::server::join::GameMode;

const FUSE_TICKS: u32 = 30;
/// How near a player has to come for it to begin, and to stay for it to go on.
const BEGINS_WITHIN: f64 = 3.0;
const GOES_ON_WITHIN: f64 = 7.0;

const FLINT_AND_STEEL: &str = "minecraft:flint_and_steel";
const FIRE_CHARGE: &str = "minecraft:fire_charge";

/// What became of the fuse in a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fuse {
    /// It hisses.
    Starts,
    Goes,
    /// It explodes.
    Over,
}

impl Monster {
    /// Whether it stands still because it is about to explode.
    pub(in crate::server::game) fn is_about_to_explode(&self) -> bool {
        self.swelling || self.is_lit
    }

    /// Lets a creeper swell with a player `away` from it, or shrink again.
    pub(super) fn swell(&mut self, away: Option<f64>) -> Fuse {
        let within = if self.swelling {
            GOES_ON_WITHIN
        } else {
            BEGINS_WITHIN
        };
        let swells = away.is_some_and(|away| away <= within);
        let turns = swells != self.swelling;
        // A lit one that nobody is near tells clients in every tick that it shrinks.
        if turns || self.is_lit && !swells {
            (self.swelling, self.swell_changed, self.meta_dirty) = (swells, true, true);
            self.wander_target = None;
        }
        if !swells && !self.is_lit {
            self.fuse_ticks = self.fuse_ticks.saturating_sub(1);
            return Fuse::Goes;
        }
        let starts = if self.is_lit {
            self.fuse_ticks == 0
        } else {
            turns
        };
        self.fuse_ticks += 1;
        match (self.fuse_ticks >= FUSE_TICKS, starts) {
            (true, _) => Fuse::Over,
            (_, true) => Fuse::Starts,
            _ => Fuse::Goes,
        }
    }
}

impl Game {
    /// Lights the creeper `on` with what a player holds in `slot`. Returns whether that was
    /// something to light it with.
    pub(super) fn light_creeper(&mut self, id: ConnectionId, slot: u8, on: i32) -> bool {
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let is_creative = player.game_mode == GameMode::Creative;
        let held = player.inventory.get_slot(slot).map(|stack| stack.item());
        let is_charge = held == Some(FIRE_CHARGE);
        if !is_charge && held != Some(FLINT_AND_STEEL) {
            return false;
        }
        let creeper = self
            .monsters
            .get_mut(&on)
            .filter(|mob| mob.kind == MonsterKind::Creeper && mob.is_alive());
        let Some(mob) = creeper else {
            return false;
        };
        (mob.is_lit, mob.meta_dirty) = (true, true);
        let (at, chunk) = (mob.position, mob.chunk());
        self.entity_work.note(on, chunk);
        // The user's own client plays the sound of both.
        let sound = sound_of_lighter(is_charge);
        let pitch = spark_pitch(&mut self.random);
        self.play_sound_to_others(SoundSource::Hostile, at, sound, [1.0, pitch], Some(id));
        if is_charge && !is_creative {
            self.consume_player_slot(id, slot);
        } else if !is_creative {
            self.wear_item(id, slot, 1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creeper() -> Monster {
        Monster::new_for_test(MonsterKind::Creeper, 1, [8.5, 70.0, 8.5])
    }

    #[test]
    fn it_swells_near_somebody_and_shrinks_when_they_leave() {
        let mut creeper = creeper();
        assert_eq!(
            (creeper.swell(Some(3.1)), creeper.swelling),
            (Fuse::Goes, false)
        );
        assert_eq!(
            (creeper.swell(Some(2.9)), creeper.swelling),
            (Fuse::Starts, true)
        );
        // Once it began, it goes on until they are 7 blocks away.
        assert_eq!(
            (creeper.swell(Some(6.9)), creeper.swelling),
            (Fuse::Goes, true)
        );
        assert_eq!(
            (creeper.swell(Some(7.1)), creeper.swelling),
            (Fuse::Goes, false)
        );
        assert_eq!((creeper.swell(None), creeper.fuse_ticks), (Fuse::Goes, 0));
        let over = (1..=40).find(|_| creeper.swell(Some(2.0)) == Fuse::Over);
        assert_eq!(over, Some(FUSE_TICKS));
    }

    #[test]
    fn a_lit_one_explodes_though_nobody_is_near() {
        let mut creeper = creeper();
        creeper.is_lit = true;
        assert_eq!(creeper.swell(None), Fuse::Starts);
        creeper.calm_down();
        assert!(creeper.is_about_to_explode() && !creeper.swelling && creeper.meta_dirty);
        let over = (2..=40).find(|_| creeper.swell(None) == Fuse::Over);
        assert_eq!(over, Some(FUSE_TICKS));
    }
}
