//! Monsters that turn into others: zombies under water, skeletons in snow.
//!
//! Why: zombies that players flood come back as drowned, and an ice trap makes
//! strays; both take time that players can see.
//! Done: the two clocks, how it shakes, and the monster that comes out of it
//! with full health and everything it had.
//! TODO: villagers cured from zombie villagers.
//!
//! Sources: `/data get entity`, packets and sounds of husks, zombies and
//! skeletons in water and snow on the official Java 26.3 server
//! (docs/provenance/animals-and-monsters.md).

use std::collections::BTreeMap;

use super::MonsterKind;
use crate::net::crypto::random_bytes;
use crate::server::game::Game;
use crate::server::game::entity_files::Kept;
use crate::storage::nbt::Tag;

/// Ticks it shakes before it turns.
const SHAKES: u32 = 300;
/// Not in what changes it, or not turning, as the official server writes it.
const NEVER: i32 = -1;

/// What makes a kind turn, into what.
struct Change {
    into: MonsterKind,
    /// Ticks in it until the shaking begins.
    after: u32,
    in_snow: bool,
    /// The level event with the sound of it.
    event: i32,
    /// The tags of the two clocks.
    tags: [&'static str; 2],
}

const WATER_TAGS: [&str; 2] = ["InWaterTime", "DrownedConversionTime"];
const UNDER_WATER: u32 = 600;

fn change_of(kind: MonsterKind) -> Option<Change> {
    let in_water = |into, event| Change {
        into,
        after: UNDER_WATER,
        in_snow: false,
        event,
        tags: WATER_TAGS,
    };
    match kind {
        MonsterKind::Zombie => Some(in_water(MonsterKind::Drowned, 1040)),
        MonsterKind::Husk => Some(in_water(MonsterKind::Zombie, 1041)),
        MonsterKind::Skeleton => Some(Change {
            into: MonsterKind::Stray,
            after: 140,
            in_snow: true,
            event: 1048,
            tags: ["FreezingTime", "StrayConversionTime"],
        }),
        _ => None,
    }
}

/// The clocks of one monster.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::server::game) struct Turning {
    /// Ticks in water or snow so far.
    inside: Option<u32>,
    /// Ticks left until it turns.
    left: Option<u32>,
    /// Whether it began or stopped to shake since players were last told.
    pub changed: bool,
}

impl Turning {
    /// The clocks that a monster was saved with.
    pub fn of(kind: MonsterKind, tags: &BTreeMap<String, Tag>) -> Self {
        let Some(change) = change_of(kind) else {
            return Self::default();
        };
        let [inside, left] = change.tags.map(|name| {
            let ticks = tags.get(name).and_then(Tag::as_i32)?;
            u32::try_from(ticks).ok()
        });
        Self {
            inside: inside.map(|ticks| ticks.min(change.after)),
            left: left.map(|ticks| ticks.min(SHAKES)),
            changed: false,
        }
    }

    pub fn write(&self, kind: MonsterKind, tags: &mut BTreeMap<String, Tag>) {
        let Some(change) = change_of(kind) else {
            return;
        };
        for (name, ticks) in change.tags.into_iter().zip([self.inside, self.left]) {
            let ticks = ticks.map_or(NEVER, |ticks| ticks as i32);
            tags.insert(name.to_owned(), Tag::Int(ticks));
        }
    }

    pub fn shakes(&self) -> bool {
        self.left.is_some()
    }

    /// One tick, `inside` what changes it or not. Returns whether it turns now.
    fn tick(&mut self, inside: bool, after: u32) -> bool {
        if !inside {
            self.changed |= self.shakes();
            (self.inside, self.left) = (None, None);
            return false;
        }
        if let Some(left) = self.left {
            self.left = Some(left.saturating_sub(1));
            return left <= 1;
        }
        let ticks = self.inside.map_or(0, |ticks| ticks + 1).min(after);
        self.inside = Some(ticks);
        if ticks == after {
            self.left = Some(SHAKES);
            self.changed = true;
        }
        false
    }
}

impl Game {
    /// Moves the clocks of a monster on that has its eyes under water, or is in
    /// powder snow, and lets it turn when its time has come.
    pub(in crate::server::game) fn tick_turning(&mut self, id: i32, in_water: bool, in_snow: bool) {
        let Some(mob) = self.monsters.get_mut(&id).filter(|mob| mob.is_alive()) else {
            return;
        };
        let Some(change) = change_of(mob.kind) else {
            return;
        };
        let inside = if change.in_snow { in_snow } else { in_water };
        let turns = mob.turning.tick(inside, change.after);
        mob.meta_dirty |= mob.turning.changed;
        if turns {
            self.turn_into(id, &change);
        }
    }

    fn turn_into(&mut self, id: i32, change: &Change) {
        let mut uuid = [0; 16];
        if random_bytes(&mut uuid).is_err() {
            return;
        }
        let Some(mut old) = self.monsters.remove(&id) else {
            return;
        };
        self.entity_work.note_gone(id, &mut old);
        let mut mob = old.saved();
        for name in change.tags {
            mob.other.remove(name);
        }
        mob.id = change.into.entity_id_name().to_owned();
        mob.placed.uuid = uuid;
        mob.health = change.into.max_health();
        let at = old.position.map(|part| part.floor() as i32);
        self.broadcast_level_event(change.event, (at[0], at[1], at[2]), 0, false);
        if let Some(new) = self.add_monster(change.into, mob, None) {
            self.entity_work.note(new, old.chunk());
        }
        self.remove_monster_for_viewers(id);
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::falling::tests::test_game;
    use super::super::kinds::MonsterTypeIds;
    use super::*;
    use crate::server::game::combat::Difficulty;

    #[test]
    fn it_shakes_after_its_time_and_calms_down_outside() {
        let mut clocks = Turning::default();
        for _ in 0..UNDER_WATER {
            assert!(!clocks.tick(true, UNDER_WATER) && !clocks.shakes());
        }
        assert!(!clocks.tick(true, UNDER_WATER) && clocks.shakes() && clocks.changed);
        for _ in 1..SHAKES {
            assert!(!clocks.tick(true, UNDER_WATER));
        }
        let mut left = clocks;
        assert!(!left.tick(false, UNDER_WATER) && !left.shakes());
        assert!(clocks.tick(true, UNDER_WATER));
    }

    #[test]
    fn clocks_are_saved_under_their_official_names() {
        let mut tags = BTreeMap::new();
        let mut clocks = Turning::default();
        clocks.write(MonsterKind::Skeleton, &mut tags);
        assert_eq!(tags.get("FreezingTime"), Some(&Tag::Int(-1)));
        assert_eq!(Turning::of(MonsterKind::Skeleton, &tags), clocks);
        (clocks.inside, clocks.left) = (Some(140), Some(12));
        clocks.write(MonsterKind::Skeleton, &mut tags);
        assert_eq!(tags.get("StrayConversionTime"), Some(&Tag::Int(12)));
        assert_eq!(Turning::of(MonsterKind::Skeleton, &tags), clocks);
        // Drowned have no clocks.
        clocks.write(MonsterKind::Drowned, &mut tags);
        assert!(!tags.contains_key("InWaterTime"));
        // Times beyond the longest are cut.
        tags.insert("StrayConversionTime".to_owned(), Tag::Int(i32::MAX));
        let cut = Turning::of(MonsterKind::Skeleton, &tags);
        assert_eq!(cut.left, Some(SHAKES));
    }

    #[test]
    fn a_hurt_young_husk_becomes_a_healthy_young_zombie_and_then_a_drowned() {
        let (mut game, dir) = test_game(&[(0, 0)]);
        game.difficulty = Difficulty::Easy;
        game.monster_types = MonsterTypeIds::all_for_test();
        let id = game
            .spawn_monster(MonsterKind::Husk, [8.5, 70.0, 8.5])
            .expect("husk");
        let husk = game.monsters.get_mut(&id).expect("husk");
        husk.health = 3.0;
        husk.other.insert("IsBaby".to_owned(), Tag::Byte(1));
        for kind in [MonsterKind::Zombie, MonsterKind::Drowned] {
            for _ in 0..=UNDER_WATER + SHAKES {
                let id = *game.monsters.keys().next().expect("one");
                game.tick_turning(id, true, false);
            }
            assert_eq!(game.monsters.len(), 1);
            let mob = game.monsters.values().next().expect("one");
            assert_eq!((mob.kind, mob.health), (kind, 20.0));
            assert!(mob.is_young && !mob.turning.shakes());
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
