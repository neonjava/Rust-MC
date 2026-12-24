//! Endermen that take blocks along and put them down elsewhere.
//!
//! Why: they change the land a little every night, and one that holds a block stays
//! in the world.
//! Done: the blocks of `enderman_holdable`, how often they take and put down, the
//! `mob_griefing` rule, what a dead one drops, and the tag in files.
//!
//! Sources: endermen between rows of dirt on the official Java 26.3 server
//! (docs/provenance/endermen.md); `data/minecraft/tags/block/enderman_holdable.json`.

use std::collections::BTreeMap;

use super::Monster;
use crate::server::game::Game;
use crate::server::game::game_rules::GameRule;
use crate::server::game::movement::room::Room;
use crate::server::placement::{is_full_block, lookup_state, parse_state_key, support};
use crate::storage::nbt::Tag;

/// The tag of what it carries.
const CARRIES: &str = "carriedBlockState";
const HOLDABLE: &str = "minecraft:enderman_holdable";
/// It takes a block in one of so many ticks, and puts one down.
const TAKES_SELDOM: u32 = 20;
const PUTS_SELDOM: u32 = 2_000;
/// How far around it looks for one, and for a place: sideways and up.
const TAKES_FROM: (f64, f64) = (2.0, 3.0);
const PUTS_TO: (f64, f64) = (1.0, 2.0);

type Pos = (i32, i32, i32);

/// The block an enderman carries.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::server::game) struct Load {
    pub state: u32,
    tag: Tag,
}

impl Load {
    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        tags.insert(CARRIES.to_owned(), self.tag.clone());
    }

    /// The name of the block.
    fn block(&self) -> Option<&str> {
        match &self.tag {
            Tag::String(name) => Some(name),
            Tag::Compound(fields) => fields.get("id").and_then(Tag::as_str),
            _ => None,
        }
    }
}

impl Game {
    /// The state a block has when nothing else is known of it.
    fn plain_state(&self, block: &str) -> Option<u32> {
        let blocks = self.store.light_blocks();
        match blocks.and_then(|blocks| blocks.default_state(block)) {
            Some(state) => Some(u32::from(state)),
            None => self.source.tables.state(block).ok().map(|entry| entry.id),
        }
    }

    /// What an enderman carries by its tags, which then hold it no more.
    pub(super) fn read_load(&self, tags: &mut BTreeMap<String, Tag>) -> Option<Load> {
        let tag = tags.get(CARRIES)?;
        let state = match tag {
            Tag::String(block) => self.plain_state(block)?,
            Tag::Compound(fields) => {
                let block = fields.get("id").and_then(Tag::as_str)?;
                let Some(Tag::Compound(properties)) = fields.get("properties") else {
                    return None;
                };
                let text = |(name, value): (&String, &Tag)| {
                    Some((name.clone(), value.as_str()?.to_owned()))
                };
                let properties = properties.iter().map(text).collect::<Option<_>>()?;
                lookup_state(&self.source.tables, block, &properties)?
            }
            _ => return None,
        };
        let tag = tags.remove(CARRIES)?;
        Some(Load { state, tag })
    }

    /// Lets an enderman take a block or put one down, now and then.
    pub(super) fn carry(&mut self, mob: &mut Monster) {
        let Some(ender) = &mob.ender else {
            return;
        };
        let seldom = if ender.load.is_some() {
            PUTS_SELDOM
        } else {
            TAKES_SELDOM
        };
        if self.random.next_int_bounded(seldom) != 0
            || !self.game_rules.is_on(GameRule::MobGriefing)
        {
            return;
        }
        let load = match &ender.load {
            None => self.take_block(mob),
            Some(load) if self.put_block(mob, load.state) => None,
            Some(_) => return,
        };
        if let Some(ender) = &mut mob.ender
            && ender.load != load
        {
            ender.load = load;
            ender.changed = true;
            mob.meta_dirty = true;
            self.entity_work.note(
                mob.entity_id,
                super::chunk_of(mob.position[0], mob.position[2]),
            );
        }
    }

    fn cell_near(&mut self, [x, y, z]: [f64; 3], (sideways, up): (f64, f64)) -> Pos {
        let mut part = |from: f64, width: f64| (from + self.random.next_double() * width).floor();
        (
            part(x - sideways, 2.0 * sideways) as i32,
            part(y, up) as i32,
            part(z - sideways, 2.0 * sideways) as i32,
        )
    }

    fn take_block(&mut self, mob: &Monster) -> Option<Load> {
        let at = self.cell_near(mob.position, TAKES_FROM);
        let state = self.store.block(at.0, at.1, at.2)?;
        let block = parse_state_key(self.source.tables.state_name(state)?).0;
        if !self.block_tags.contains(HOLDABLE, block) {
            return None;
        }
        let block = block.to_owned();
        // Nothing else is in the way from the column it stands in.
        let middle = |part: i32| f64::from(part) + 0.5;
        let feet = mob.position.map(|part| part.floor() as i32);
        let from = [middle(feet[0]), middle(at.1), middle(feet[2])];
        let to = [middle(at.0), middle(at.1), middle(at.2)];
        let first = self.first_block_on_line(from, to);
        if first.is_some_and(|(cell, _)| cell != at) {
            return None;
        }
        let load = Load {
            state: self.plain_state(&block)?,
            tag: Tag::String(block),
        };
        let air = self.source.tables.air_state();
        self.set_block(at, air).then_some(load)
    }

    fn put_block(&mut self, mob: &Monster, state: u32) -> bool {
        let at = self.cell_near(mob.position, PUTS_TO);
        let (x, y, z) = at;
        let tables = &self.source.tables;
        let block_at = |(x, y, z): Pos| self.store.block(x, y, z);
        let is_air = |state| tables.air_state() == state;
        let below = block_at((x, y - 1, z)).and_then(|below| tables.state_name(below));
        let holds = below.is_some_and(|below| {
            parse_state_key(below).0 != "minecraft:bedrock"
                && is_full_block(below, &self.block_tags)
        });
        let stays = tables
            .state_name(state)
            .is_some_and(|key| support::stays(key, at, tables, &self.block_tags, &block_at));
        let cell = Room {
            from: [x, y, z].map(f64::from),
            to: [x + 1, y + 1, z + 1].map(f64::from),
        };
        block_at(at).is_some_and(is_air)
            && holds
            && stays
            && !self.is_somebody_in(&cell)
            && self.set_block(at, state)
    }

    /// Whether a player or a mob is in `room`.
    fn is_somebody_in(&self, room: &Room) -> bool {
        let is_in =
            |feet, half_width, height| Room::of_body(feet, half_width, height).overlaps(room);
        let half_width = crate::server::game::blocks::PLAYER_WIDTH / 2.0;
        self.players
            .values()
            .any(|player| is_in(player.position, half_width, player.health.body.height()))
            || self.monsters.values().any(|mob| {
                let (half_width, height) = mob.bounds();
                is_in(mob.position, half_width, height)
            })
            || self.animals.values().any(|animal| {
                let (half_width, height) = animal.bounds();
                is_in(animal.position, half_width, height)
            })
    }

    /// Drops what a dead enderman carried.
    pub(super) fn drop_load(&mut self, load: &Load, at: [f64; 3]) {
        let Some(block) = load.block() else {
            return;
        };
        let max = self.items.max_stack(block);
        let stack = max.and_then(|max| crate::item::ItemStack::try_new(block, 1, max).ok());
        if let Some(stack) = stack {
            self.spawn_entity_drop(stack, at);
        }
    }
}

#[cfg(test)]
mod tests;
