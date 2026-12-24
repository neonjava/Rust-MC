//! Silverfish in blocks: they hide in stone, wake the others and come out of broken
//! blocks. Also how long endermites live.
//!
//! Why: one silverfish that is hit brings those around it, which makes digging near a
//! stronghold dangerous.
//! Done: hiding, waking in the official order, what comes out of a broken block, and
//! the life of endermites with its tag.
//! TODO: that silverfish like to walk on stone; the effect Infested; endermen that
//! attack endermites, and ender pearls, which bring them.
//!
//! Sources: blocks placed around silverfish one by one and in pairs, and all infested
//! blocks broken in five ways, on the official Java 26.3 server
//! (docs/provenance/silverfish.md).

use std::collections::BTreeMap;

use super::Monster;
use super::kinds::MonsterKind;
use crate::server::game::Game;
use crate::server::game::game_rules::GameRule;
use crate::server::game::harm::{EVENT_BLOCK_BREAKS, Hazard, Source};
use crate::storage::nbt::Tag;

type Pos = (i32, i32, i32);

/// How the names of these blocks begin; the rest is the block they look like.
const INFESTED: &str = "minecraft:infested_";
/// What silverfish can hide in.
const HOSTS: [&str; 7] = [
    "stone",
    "cobblestone",
    "stone_bricks",
    "mossy_stone_bricks",
    "cracked_stone_bricks",
    "chiseled_stone_bricks",
    "deepslate",
];
/// Ticks from a blow until it wakes the others.
const CALLS_AFTER: u32 = 20;
/// How far away it wakes them, to the sides and up and down.
const CALLS_WITHIN: i32 = 10;
const CALLS_UP: i32 = 5;
/// An idle one looks for a block to hide in once in so many ticks.
const HIDES_SELDOM: u32 = 10;
const SIDES: [Pos; 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];
/// The cloud around one that comes out or goes in.
pub(super) const ENTITY_EVENT_POOF: u8 = 20;
/// How long an endermite lives, and the tag of its age.
const LIFE_TICKS: i32 = 2_400;
const LIFETIME: &str = "Lifetime";

/// What only silverfish and endermites have.
#[derive(Debug, Clone, Default)]
pub(in crate::server::game) struct Vermin {
    /// Ticks until a silverfish wakes the others; 0 when it was not hurt.
    calls_in: u32,
    /// Whether it just came out of a block.
    pub emerges: bool,
    /// Whether it stands at its prey.
    pub is_there: bool,
    /// For how many ticks an endermite has been there.
    age: Option<i32>,
}

impl Vermin {
    pub fn of(kind: MonsterKind, tags: &BTreeMap<String, Tag>) -> Option<Self> {
        let age = match kind {
            MonsterKind::Silverfish => None,
            MonsterKind::Endermite => {
                let age = tags.get(LIFETIME).and_then(Tag::as_i32);
                Some(age.unwrap_or(0).max(0))
            }
            _ => return None,
        };
        Some(Self {
            age,
            ..Self::default()
        })
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        if let Some(age) = self.age {
            tags.insert(LIFETIME.to_owned(), Tag::Int(age));
        }
    }

    /// Makes a silverfish call for help if `source` is somebody or magic.
    pub fn is_hurt_by(&mut self, source: &Source) {
        let is_alarmed = match source {
            Source::Creature { .. } => true,
            Source::World(hazard) => matches!(hazard, Hazard::Magic | Hazard::Spell),
        };
        if self.age.is_none() && self.calls_in == 0 && is_alarmed {
            self.calls_in = CALLS_AFTER;
        }
    }

    /// Whether it `stops` at its prey for the first time since it was out of reach. It
    /// takes a new run-up then, so its second bite comes later than those after it.
    pub fn arrives(&mut self, reaches: bool, stops: bool) -> bool {
        let was_there = self.is_there;
        self.is_there = reaches && (was_there || stops);
        self.is_there && !was_there
    }

    /// One more tick of an endermite's life. Returns whether that was the last.
    pub fn grows_old(&mut self) -> bool {
        self.age.as_mut().is_some_and(|age| {
            *age = age.saturating_add(1);
            *age >= LIFE_TICKS
        })
    }
}

/// The state that `key` becomes with a silverfish in it.
fn infested(key: &str) -> Option<String> {
    let name = key.strip_prefix("minecraft:")?;
    let block = name.split('[').next()?;
    HOSTS.contains(&block).then(|| format!("{INFESTED}{name}"))
}

/// The state that `key` becomes when the silverfish in it leaves it whole.
fn freed(key: &str) -> Option<String> {
    let name = key.strip_prefix(INFESTED)?;
    Some(format!("minecraft:{name}"))
}

/// 0, 1, -1, 2, -2 and so on, as far as `most`.
fn outwards(most: i32) -> impl Iterator<Item = i32> {
    std::iter::once(0).chain((1..=most).flat_map(|step| [step, -step]))
}

impl Game {
    /// Lets a silverfish that was hurt wake those in the blocks around it.
    pub(super) fn call_others(&mut self, mob: &mut Monster) {
        let Some(vermin) = mob.vermin.as_mut().filter(|vermin| vermin.calls_in > 0) else {
            return;
        };
        vermin.calls_in -= 1;
        if vermin.calls_in > 0 {
            return;
        }
        let [x, y, z] = mob.position.map(|part| part.floor() as i32);
        for up in outwards(CALLS_UP) {
            for east in outwards(CALLS_WITHIN) {
                for south in outwards(CALLS_WITHIN) {
                    let at = (x + east, y + up, z + south);
                    // After each one it finds it may stop.
                    if self.wake_block(at) && self.random.next_int_bounded(2) == 0 {
                        return;
                    }
                }
            }
        }
    }

    /// Lets the silverfish out of the block at `at`, if there is one. With the game
    /// rule against it, the block is only an ordinary one from then on.
    fn wake_block(&mut self, at: Pos) -> bool {
        let tables = &self.source.tables;
        let Some(state) = self.store.block(at.0, at.1, at.2) else {
            return false;
        };
        let Some(whole) = tables.state_name(state).and_then(freed) else {
            return false;
        };
        if self.game_rules.is_on(GameRule::MobGriefing) {
            if self.set_block(at, self.source.tables.air_state()) {
                self.broadcast_level_event(EVENT_BLOCK_BREAKS, at, state as i32, false);
                self.release_silverfish(at, state, false);
            }
        } else if let Ok(whole) = tables.state(&whole).map(|entry| entry.id) {
            self.set_block(at, whole);
        }
        true
    }

    /// Lets a silverfish out of the block of `state` that was broken at `at`, if one
    /// was in it and the tool did not `keeps_whole`.
    pub(in crate::server::game) fn release_silverfish(
        &mut self,
        at: Pos,
        state: u32,
        keeps_whole: bool,
    ) {
        let key = self.source.tables.state_name(state);
        if keeps_whole
            || !key.is_some_and(|key| key.starts_with(INFESTED))
            || !self.game_rules.is_on(GameRule::BlockDrops)
        {
            return;
        }
        let feet = [
            f64::from(at.0) + 0.5,
            f64::from(at.1),
            f64::from(at.2) + 0.5,
        ];
        let id = self.spawn_monster(MonsterKind::Silverfish, feet);
        let mob = id.and_then(|id| self.monsters.get_mut(&id));
        if let Some(vermin) = mob.and_then(|mob| mob.vermin.as_mut()) {
            vermin.emerges = true;
        }
    }

    /// Lets an idle silverfish go into a block beside it, now and then. Returns
    /// whether it did and is gone.
    pub(super) fn hide(&mut self, mob: &mut Monster) -> bool {
        if mob.kind != MonsterKind::Silverfish
            || self.random.next_int_bounded(HIDES_SELDOM) != 0
            || !self.game_rules.is_on(GameRule::MobGriefing)
        {
            return false;
        }
        let side = SIDES[self.random.next_int_bounded(SIDES.len() as u32) as usize];
        let [x, y, z] = mob.position;
        let at = (
            x.floor() as i32 + side.0,
            (y + 0.5).floor() as i32 + side.1,
            z.floor() as i32 + side.2,
        );
        let tables = &self.source.tables;
        let state = self.store.block(at.0, at.1, at.2);
        let inside = state
            .and_then(|state| tables.state_name(state))
            .and_then(infested)
            .and_then(|key| tables.state(&key).ok())
            .map(|entry| entry.id);
        if !inside.is_some_and(|inside| self.set_block(at, inside)) {
            return false;
        }
        self.broadcast_monster_event(mob.entity_id, ENTITY_EVENT_POOF);
        self.entity_work.note_gone(mob.entity_id, mob);
        true
    }

    /// Lets time pass for an endermite. Returns whether it is gone.
    pub(super) fn age_endermite(&mut self, mob: &mut Monster) -> bool {
        if super::despawn::stays_for_good(mob) {
            return false;
        }
        let is_over = mob.vermin.as_mut().is_some_and(Vermin::grows_old);
        if is_over {
            self.entity_work.note_gone(mob.entity_id, mob);
        }
        is_over
    }
}

#[cfg(test)]
mod tests;
