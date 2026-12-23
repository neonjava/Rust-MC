//! What lightning does to copper and to lightning rods.
//!
//! Why: players put copper roofs under the sky and rods on them; a strike
//! takes the rust away and gives the rod a signal.
//!
//! A struck block of copper is as new. From there lightning wanders a few
//! times over the copper nearby and takes one stage of rust from each block
//! that it meets. Waxed copper keeps its look but leads lightning on.
//!
//! Done: every kind of copper block, both halves of doors and chests, and rods
//! that are powered for a moment.
//! TODO: the redstone signal of a powered rod.
//!
//! Measured on the official Java 26.3 server (docs/provenance/lightning.md):
//! how many blocks change and how far away, and what clients are told.

use super::Pos;
use crate::chunk_adapter::RegistryTables;
use crate::server::game::Game;
use crate::server::game::falling::split_state;
use crate::server::game::growing::changed;
use crate::server::game::ticks::NORMAL_PRIORITY;

const PREFIX: &str = "minecraft:";
const WAXED: &str = "waxed_";
/// The stages of rust, from the last to the first, and what is before each.
const STAGES: [(&str, &str); 3] = [
    ("oxidized_", "weathered_"),
    ("weathered_", "exposed_"),
    ("exposed_", ""),
];
/// The plain block has another name when it is new.
const NEW_COPPER: (&str, &str) = ("copper", "copper_block");

/// The level event of sparks: around a block, or along a rod whose axis is
/// given.
const EVENT_SPARKS: i32 = 3002;
const SPARKS_AROUND: i32 = -1;

/// Ticks for which a struck rod is powered.
const POWERED_TICKS: u64 = 8;
/// How often lightning sets out from the struck block: this many times, and up
/// to one less than as many more as the second number.
const WALKS: (u32, u32) = (3, 3);
/// The most steps of a walk, and how often it looks for the next block.
const MOST_STEPS: u32 = 8;
const LOOKS: u32 = 10;

/// Whether a block, by its name, is a lightning rod of any kind.
pub(in crate::server::game) fn is_rod(name: &str) -> bool {
    name.ends_with("lightning_rod")
}

/// Whether the state is copper that rusts: such a block has a waxed twin.
fn rusts(key: &str, tables: &RegistryTables) -> bool {
    key.strip_prefix(PREFIX)
        .is_some_and(|name| tables.state(&format!("{PREFIX}{WAXED}{name}")).is_ok())
}

fn is_waxed(key: &str) -> bool {
    key.strip_prefix(PREFIX)
        .is_some_and(|name| name.starts_with(WAXED))
}

/// The state with one stage of rust less, if it has any.
pub(super) fn one_stage_back(key: &str) -> Option<String> {
    let name = key.strip_prefix(PREFIX)?;
    let (rest, stage) = STAGES
        .iter()
        .find_map(|(stage, before)| Some((name.strip_prefix(stage)?, before)))?;
    if stage.is_empty() && rest == NEW_COPPER.0 {
        return Some(format!("{PREFIX}{}", NEW_COPPER.1));
    }
    Some(format!("{PREFIX}{stage}{rest}"))
}

/// The state without any rust.
pub(super) fn as_new(key: &str) -> String {
    let mut key = key.to_owned();
    while let Some(better) = one_stage_back(&key) {
        key = better;
    }
    key
}

impl Game {
    /// Lightning strikes the block at `pos`.
    pub(super) fn strike_copper(&mut self, pos: Pos) {
        let Some(key) = self.key_at(pos).map(str::to_owned) else {
            return;
        };
        let is_copper = rusts(&key, &self.source.tables);
        if !is_copper && !is_waxed(&key) {
            return;
        }
        let mut new = if is_copper { as_new(&key) } else { key.clone() };
        if is_rod(split_state(&key).0) {
            new = self.power_rod(pos, &new);
        }
        self.replace_copper(pos, &key, &new);
        let walks = WALKS.0 + self.random.next_int_bounded(WALKS.1);
        for _ in 0..walks {
            self.wander_over_copper(pos);
        }
    }

    fn wander_over_copper(&mut self, mut pos: Pos) {
        for _ in 0..=self.random.next_int_bounded(MOST_STEPS) {
            let Some(next) = self.copper_beside(pos) else {
                return;
            };
            pos = next;
            let Some(key) = self.key_at(pos).map(str::to_owned) else {
                return;
            };
            if let Some(better) = one_stage_back(&key) {
                self.replace_copper(pos, &key, &better);
            }
            self.broadcast_level_event(EVENT_SPARKS, pos, SPARKS_AROUND, false);
        }
    }

    /// Looks a few times at a random block next to `pos` for copper that rusts.
    fn copper_beside(&mut self, (x, y, z): Pos) -> Option<Pos> {
        (0..LOOKS).find_map(|_| {
            let mut aside = || self.random.next_int_bounded(3) as i32 - 1;
            let near = (x + aside(), y + aside(), z + aside());
            let key = self.key_at(near)?;
            rusts(key, &self.source.tables).then_some(near)
        })
    }

    /// Changes copper from the state `old` to `new`, with the other half of a
    /// door.
    fn replace_copper(&mut self, pos: Pos, old: &str, new: &str) {
        if old == new {
            return;
        }
        let mut changes = vec![(pos, new.to_owned())];
        if split_state(new).0.ends_with("_door") {
            let (beside, half) = if new.contains("half=lower") {
                ((pos.0, pos.1 + 1, pos.2), "upper")
            } else {
                ((pos.0, pos.1 - 1, pos.2), "lower")
            };
            if self.key_at(beside).map(|key| split_state(key).0) == Some(split_state(old).0) {
                changes.push((beside, changed(new, &[("half", half)])));
            }
        }
        self.put_together(&changes);
    }

    /// Lets sparks run along the lightning rod at `pos` with the state `key`,
    /// and its signal end in a moment. Returns the powered state.
    fn power_rod(&mut self, pos: Pos, key: &str) -> String {
        self.schedule_block_tick(pos, split_state(key).0, POWERED_TICKS, NORMAL_PRIORITY);
        let faces = |sides: [&str; 2]| {
            sides
                .iter()
                .any(|side| key.contains(&format!("facing={side}")))
        };
        let axis = if faces(["east", "west"]) {
            0
        } else if faces(["north", "south"]) {
            2
        } else {
            1
        };
        self.broadcast_level_event(EVENT_SPARKS, pos, axis, false);
        changed(key, &[("powered", "true")])
    }

    /// The signal of the rod at `pos` ends.
    pub(in crate::server::game) fn tick_rod(&mut self, pos: Pos) {
        let calm = self
            .key_at(pos)
            .filter(|key| is_rod(split_state(key).0) && key.contains("powered=true"))
            .map(|key| changed(key, &[("powered", "false")]));
        if let Some(calm) = calm {
            self.put(pos, &calm);
        }
    }
}
