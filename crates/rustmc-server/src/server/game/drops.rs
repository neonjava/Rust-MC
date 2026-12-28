//! Dropped items: blocks broken in Survival drop their loot as item
//! entities that fall, can be picked up and despawn.
//!
//! Why: survival play depends on collecting what you mine.
//! Done: loot rolled from the block's vanilla loot table with the held tool;
//! item entities spawned for every viewer who has their chunk, carrying the
//! full item stack with its data components, flying, falling and sliding until
//! they rest on a block, float, merge and burn (`drops/moving.rs`); items thrown by players (including Creative mode drops
//! outside the inventory, rate-limited as on the official server); pickup by
//! Survival, Adventure and Creative players after a short delay into the first
//! slots with room, with the Collect Item animation; despawn after five minutes.
//! TODO: hoppers.
//!
//! Sources: minecraft.wiki `Item (entity)` (gravity 0.04 blocks per tick
//! squared, drag 0.98, pickup delay 10 ticks for block drops, despawn after
//! 6,000 ticks, the pickup box is the player's hitbox grown by 1 block
//! horizontally and 0.5 vertically), `Entity metadata` (Item Entity index 8
//! is the stack, type 7 Slot), `Java Edition protocol/Packets` (Spawn Entity,
//! Set Entity Metadata, Pickup Item, Remove Entities, Teleport Entity, Set
//! Creative Mode Slot). Starting speeds, places, item metadata bytes and the
//! creative drop throttle were measured on the official 26.3 server
//! (docs/PROVENANCE.md).

use super::game_rules::GameRule;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::Game;
use super::combat::SoundSource;
use super::entity_files::{ChunkPos, Kept};
use super::falling::split_state;
use super::health::is_in_void;
use super::stride::Wet;
use super::tracking::LYING;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::loot::Context;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::{
    EntitySpawnFields, METADATA_TERMINATOR, RemoveEntitiesPacket, SpawnEntityPacket,
};
use crate::protocol::ids::{DynamicRegistryIds, ProtocolIds};
use crate::protocol::slot::encode_slot;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;
use crate::storage::entities::GroundItem;
use crate::storage::nbt::Tag;

mod moving;
mod ores;
pub(super) mod scorch;

use moving::Known;
pub(super) use moving::glide;
use scorch::Flames;

/// A tool's item name and enchantment levels.
pub(super) type Tool = (String, BTreeMap<String, u8>);

/// It leaves blocks whole, also those with silverfish in them.
const SILK_TOUCH: &str = "minecraft:silk_touch";
/// The registry name of the item entity type.
pub const ITEM_ENTITY_TYPE: &str = "minecraft:item";
/// Downward acceleration of an item, blocks per tick squared.
pub const GRAVITY: f64 = 0.04;
/// Fraction of its speed an item keeps each tick in the air.
pub const DRAG: f64 = 0.98;
/// Below this speed an item on the ground stops.
const RESTING_SPEED: f64 = 0.003;
/// How a block drop starts: upward speed, the most it moves to each side, and
/// how far from the middle of the block it appears.
pub const POP_SPEED: f64 = 0.2;
const POP_SIDEWAYS: f64 = 0.1;
const POP_SPREAD: f64 = 0.25;
/// How a thrown item starts: speed along the player's view, upward speed, how
/// much both vary, and how far below the eyes it appears.
const THROW_SPEED: f64 = 0.3;
const THROW_LIFT: f64 = 0.1;
const THROW_LIFT_SPREAD: f64 = 0.1;
const THROW_SPREAD: f64 = 0.02;
const THROW_BELOW_EYES: f64 = 0.3;
/// Fastest that what a dead player carried flies to a side.
const SCATTER_SPEED: f64 = 0.5;
/// Ticks before a block drop can be picked up.
pub const PICKUP_DELAY_TICKS: i16 = 10;
/// Ticks before a thrown item can be picked up.
pub const THROWN_PICKUP_DELAY_TICKS: i16 = 40;
/// The delay of an item that can never be picked up; it does not run down.
const NEVER_PICKED_UP: i16 = i16::MAX;
/// Ticks before an item despawns.
pub const DESPAWN_TICKS: i16 = 6_000;
/// The age of an item that never despawns; it does not grow older.
const NEVER_DESPAWNS: i16 = i16::MIN;
/// How far the pickup box reaches past the player's hitbox.
pub const PICKUP_REACH_HORIZONTAL: f64 = 1.0;
pub const PICKUP_REACH_VERTICAL: f64 = 0.5;
/// Half the width (and the height) of an item entity's box.
pub const ITEM_HALF_SIZE: f64 = 0.125;
/// Height of an item's eyes, where explosions push it.
pub const ITEM_EYE_HEIGHT: f64 = 0.2125;
/// Item Entity metadata index holding the stack.
pub const METADATA_ITEM: u8 = 8;
/// Entity metadata type ID for a `Slot` (minecraft.wiki `Entity metadata`, 26.3).
const METADATA_TYPE_SLOT: u32 = 7;
/// Per-drop cost added to the creative drop spam counter; the counter drops by
/// 1 each tick and allows a drop while `counter + CREATIVE_DROP_COST <
/// CREATIVE_DROP_LIMIT` (measured on official 26.3: 74 drops in one tick, then
/// 1 every 20 ticks).
pub const CREATIVE_DROP_COST: u32 = 20;
/// Upper bound of the creative drop spam counter (measured on official 26.3).
pub const CREATIVE_DROP_LIMIT: u32 = 1500;

/// Checks and updates the creative drop throttle; returns `true` when the drop
/// is allowed. Rejected drops leave the counter unchanged, matching official 26.3.
pub(super) fn allow_creative_drop(counter: &mut u32) -> bool {
    let next = counter.saturating_add(CREATIVE_DROP_COST);
    if next < CREATIVE_DROP_LIMIT {
        *counter = next;
        true
    } else {
        false
    }
}

/// One item entity.
pub struct Dropped {
    pub entity_id: i32,
    pub item: GroundItem,
    /// On the ground and not sliding.
    resting: bool,
    /// The water or lava that it is in.
    wet: Option<Wet>,
    /// How it burns.
    flames: Flames,
    /// Whether it came into another block in the last tick.
    has_crossed: bool,
    /// What viewers know of it.
    known: Known,
    /// What they have to be told.
    news: Vec<Arc<Packet>>,
    /// The chunk whose entity file has it.
    saved_in: Option<ChunkPos>,
}

impl Kept for Dropped {
    fn uuid(&self) -> [u8; 16] {
        self.item.uuid
    }

    fn position(&self) -> [f64; 3] {
        self.item.position
    }

    fn saved_in(&mut self) -> &mut Option<ChunkPos> {
        &mut self.saved_in
    }

    fn tag(&self) -> Option<Tag> {
        let mut item = self.item.clone();
        item.on_ground = self.resting;
        item.set_burns_for(self.flames.left());
        Some(item.tag())
    }
}

/// Splits `minecraft:name[key=value,…]` into the name and its properties.
fn parse_state(key: &str) -> (String, BTreeMap<String, String>) {
    let Some((name, rest)) = key.split_once('[') else {
        return (key.to_owned(), BTreeMap::new());
    };
    let properties = rest
        .trim_end_matches(']')
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    (name.to_owned(), properties)
}

impl Game {
    /// Puts an item from a file or the journal into the world.
    pub(super) fn add_saved_item(&mut self, item: GroundItem, saved_in: Option<ChunkPos>) {
        let still = |axis: usize| item.velocity[axis].abs() < RESTING_SPEED;
        let flames = Flames::saved(item.burns_for());
        let entity_id = self.take_entity_id();
        let item = Dropped {
            entity_id,
            resting: item.on_ground && still(0) && still(2),
            known: Known::new(item.position, item.velocity, item.age),
            item,
            wet: None,
            flames,
            has_crossed: false,
            news: Vec::new(),
            saved_in,
        };
        self.drops.insert(entity_id, item);
    }

    /// Rolls the loot of a block a player broke and drops it, with its experience.
    pub(super) fn drop_block_loot(
        &mut self,
        breaker: ConnectionId,
        pos: (i32, i32, i32),
        state: u32,
    ) {
        let tool = self
            .players
            .get(&breaker)
            .and_then(|player| player.inventory.held_item())
            .map(|stack| {
                (
                    stack.item().to_owned(),
                    stack.components().enchantments().clone(),
                )
            });
        for (item, count) in self.block_loot(pos, state, tool.as_ref(), None, true) {
            self.spawn_loot(&item, count, pos);
        }
        let keeps_whole = tool.is_some_and(|(_, levels)| levels.contains_key(SILK_TOUCH));
        self.release_silverfish(pos, state, keeps_whole);
        if !keeps_whole && self.game_rules.is_on(GameRule::BlockDrops) {
            let name = self.source.tables.state_name(state).unwrap_or_default();
            let points = ores::experience_of(split_state(name).0, &mut self.random);
            let (x, y, z) = pos;
            let middle = [x, y, z].map(|part| f64::from(part) + 0.5);
            self.spawn_xp_orbs(middle, points);
        }
    }

    /// Rolls the loot of a block that nobody broke, as it was washed away or
    /// lost what held it, and drops it. Snow, for one, drops nothing then.
    pub(super) fn drop_loot_of_fallen_block(&mut self, pos: (i32, i32, i32), state: u32) {
        for (item, count) in self.block_loot(pos, state, None, None, false) {
            self.spawn_loot(&item, count, pos);
        }
    }

    /// Rolls what the block at `pos` drops, broken with `tool` or by an
    /// explosion of the power `explosion`. `by_entity` tells whether anybody
    /// broke it at all.
    pub(super) fn block_loot(
        &mut self,
        pos: (i32, i32, i32),
        state: u32,
        tool: Option<&Tool>,
        explosion: Option<f32>,
        by_entity: bool,
    ) -> Vec<(String, u32)> {
        if !self.game_rules.is_on(GameRule::BlockDrops) {
            return Vec::new();
        }
        let (Some(loot), Some(key)) = (&self.loot, self.source.tables.state_name(state)) else {
            return Vec::new();
        };
        let (block, properties) = parse_state(key);
        let Some(table) = loot.block(&block) else {
            return Vec::new();
        };
        let (store, tables) = (&self.store, &self.source.tables);
        let neighbour = |(dx, dy, dz): (i32, i32, i32)| {
            let state = store.block(pos.0 + dx, pos.1 + dy, pos.2 + dz)?;
            tables.state_name(state).map(parse_state)
        };
        table.roll(&mut Context {
            block: &block,
            state: &properties,
            tool: tool.map(|(item, levels)| (item.as_str(), levels)),
            by_entity,
            explosion,
            random: &mut self.random,
            neighbour: &neighbour,
            death: None,
        })
    }

    /// Drops `count` of `item` from the middle of a block, in as many stacks as
    /// it takes.
    pub(super) fn spawn_loot(&mut self, item: &str, count: u32, pos: (i32, i32, i32)) {
        let Some(max) = self.items.max_stack(item) else {
            return;
        };
        let mut left = count;
        while left > 0 {
            let size = left.min(u32::from(max)) as u16;
            left -= u32::from(size);
            if let Ok(stack) = ItemStack::try_new(item, size, max) {
                self.spawn_item(stack, pos);
            }
        }
    }

    /// Drops a stack from the middle of a block.
    pub(super) fn spawn_item(&mut self, stack: ItemStack, (x, y, z): (i32, i32, i32)) {
        let mut spread = |most: f64| (self.random.next_double() * 2.0 - 1.0) * most;
        let position = [
            f64::from(x) + 0.5 + spread(POP_SPREAD),
            f64::from(y) + 0.5 - ITEM_HALF_SIZE + spread(POP_SPREAD),
            f64::from(z) + 0.5 + spread(POP_SPREAD),
        ];
        let velocity = [spread(POP_SIDEWAYS), POP_SPEED, spread(POP_SIDEWAYS)];
        self.add_item(stack, position, velocity, PICKUP_DELAY_TICKS);
    }

    /// Spawns a dropped item at `position` (such as mob death loot) with a small
    /// random upward pop velocity.
    pub(super) fn spawn_entity_drop(&mut self, stack: ItemStack, position: [f64; 3]) {
        let mut random = || self.random.next_double();
        let velocity = [
            (random() - 0.5) * 2.0 * POP_SIDEWAYS,
            POP_SPEED,
            (random() - 0.5) * 2.0 * POP_SIDEWAYS,
        ];
        self.add_item(stack, position, velocity, PICKUP_DELAY_TICKS);
    }

    /// Throws a stack from Creative mode (Set Creative Mode Slot with slot -1),
    /// subject to the official drop spam throttle.
    pub(super) fn creative_throw(&mut self, id: ConnectionId, stack: ItemStack) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        if player.health.dead || !allow_creative_drop(&mut player.creative_drop_spam) {
            return;
        }
        self.throw(id, stack);
    }

    /// Throws a stack the way a player looks.
    pub(super) fn throw(&mut self, id: ConnectionId, stack: ItemStack) {
        if let Some((position, velocity)) = self.aim(id) {
            self.add_item(stack, position, velocity, THROWN_PICKUP_DELAY_TICKS);
        }
    }

    /// Lets an item that a player was given pop up for a tick, with its sound. Nobody can take
    /// it.
    pub(super) fn show_given(&mut self, id: ConnectionId, stack: ItemStack) {
        const SOUND: &str = "minecraft:entity.item.pickup";
        const VOLUME: f32 = 0.2;
        let Some((position, velocity)) = self.aim(id) else {
            return;
        };
        let shown = self.add_item(stack, position, velocity, NEVER_PICKED_UP);
        if let Some(shown) = shown.and_then(|shown| self.drops.get_mut(&shown)) {
            shown.item.age = DESPAWN_TICKS - 1;
        }
        let feet = self.players.get(&id).map(|player| player.position);
        let pitch = (self.random.next_float() - self.random.next_float()) * 1.4 + 2.0;
        if let Some(feet) = feet {
            self.play_sound(SoundSource::Players, feet, SOUND, VOLUME, pitch);
        }
    }

    /// Lets a stack of a player who died fly off to any side.
    pub(super) fn scatter(&mut self, id: ConnectionId, stack: ItemStack) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let [x, eyes, z] = player.eyes();
        let speed = self.random.next_double() * SCATTER_SPEED;
        let angle = self.random.next_double() * std::f64::consts::TAU;
        let velocity = [-angle.sin() * speed, POP_SPEED, angle.cos() * speed];
        let position = [x, eyes - THROW_BELOW_EYES, z];
        self.add_item(stack, position, velocity, THROWN_PICKUP_DELAY_TICKS);
    }

    /// Where a thrown item starts, and how fast.
    fn aim(&mut self, id: ConnectionId) -> Option<([f64; 3], [f64; 3])> {
        let player = self.players.get(&id)?;
        let (yaw, pitch) = (
            f64::from(player.yaw).to_radians(),
            f64::from(player.pitch).to_radians(),
        );
        let [x, eyes, z] = player.eyes();
        let mut random = || self.random.next_double();
        let angle = random() * std::f64::consts::TAU;
        let spread = random() * THROW_SPREAD;
        let velocity = [
            -yaw.sin() * pitch.cos() * THROW_SPEED + angle.cos() * spread,
            -pitch.sin() * THROW_SPEED + THROW_LIFT + (random() - random()) * THROW_LIFT_SPREAD,
            yaw.cos() * pitch.cos() * THROW_SPEED + angle.sin() * spread,
        ];
        Some(([x, eyes - THROW_BELOW_EYES, z], velocity))
    }

    /// Puts an item into the world and returns its entity ID.
    pub(super) fn add_item(
        &mut self,
        stack: ItemStack,
        position: [f64; 3],
        velocity: [f64; 3],
        pickup_delay: i16,
    ) -> Option<i32> {
        let entity_id = self.take_entity_id();
        let mut uuid = [0u8; 16];
        random_bytes(&mut uuid).ok()?;
        self.drops.insert(
            entity_id,
            Dropped {
                entity_id,
                item: GroundItem::new(uuid, stack, position, velocity, pickup_delay),
                resting: false,
                wet: None,
                flames: Flames::default(),
                has_crossed: false,
                known: Known::new(position, velocity, 0),
                news: Vec::new(),
                saved_in: None,
            },
        );
        let chunk = chunk_of(position[0], position[2]);
        self.entity_work.note(entity_id, chunk);
        // Seen where it appears, before it flies.
        self.track_drops(Some(entity_id));
        Some(entity_id)
    }

    pub(super) fn take_entity_id(&mut self) -> i32 {
        let entity_id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1).max(1);
        entity_id
    }

    /// One tick of every item in a chunk that someone has loaded: falling,
    /// pickup, despawn and what viewers see. The others wait, as on the
    /// official server.
    pub(super) fn tick_drops(&mut self) {
        for player in self.players.values_mut() {
            player.creative_drop_spam = player.creative_drop_spam.saturating_sub(1);
        }
        let mut gone = Vec::new();
        let mut watched = HashMap::new();
        let mut drops = std::mem::take(&mut self.drops);
        for item in drops.values_mut() {
            let chunk = item.chunk();
            let watched = *watched.entry(chunk).or_insert_with(|| {
                let mut players = self.players.values();
                players.any(|player| player.view.contains(chunk))
            });
            if !watched {
                continue;
            }
            self.entity_work.note_age(chunk);
            if item.item.age != NEVER_DESPAWNS {
                item.item.age = item.item.age.saturating_add(1);
            }
            if item.item.pickup_delay != NEVER_PICKED_UP {
                item.item.pickup_delay = (item.item.pickup_delay - 1).max(0);
            }
            if item.item.age >= DESPAWN_TICKS {
                gone.push((item.entity_id, None));
                continue;
            }
            if is_in_void(item.item.position[1]) {
                gone.push((item.entity_id, None));
                continue;
            }
            let (was_resting, speed) = (item.resting, item.item.velocity);
            if !self.tick_item(item) {
                gone.push((item.entity_id, None));
            }
            if item.resting != was_resting || item.chunk() != chunk {
                self.entity_work.note(item.entity_id, item.chunk());
            }
            let news = item.news(speed);
            item.news.extend(news);
        }
        self.drops = drops;
        for entity_id in self.merge_items() {
            gone.push((entity_id, None));
        }
        for (entity_id, item) in &self.drops {
            if item.item.pickup_delay > 0 {
                continue;
            }
            // Everyone in reach, in case the first has no room.
            for (id, player) in &self.players {
                if player.game_mode != GameMode::Spectator
                    && !player.health.dead
                    && in_pickup_box(player.position, item.item.position, ITEM_HALF_SIZE)
                {
                    gone.push((*entity_id, Some(*id)));
                }
            }
        }
        for (entity_id, collector) in gone {
            match collector {
                Some(id) => self.pick_up(entity_id, id),
                None => self.remove_drop(entity_id),
            }
        }
        self.track_drops(None);
    }

    /// Moves as much of an item as fits into a player's inventory.
    fn pick_up(&mut self, entity_id: i32, id: ConnectionId) {
        let (Some(item), Some(player)) =
            (self.drops.get_mut(&entity_id), self.players.get_mut(&id))
        else {
            return;
        };
        let before = player.slots();
        let count = item.item.stack.count();
        let Ok(left) = player.inventory.grant_item(item.item.stack.clone()) else {
            return;
        };
        player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        let taken = count - left;
        let collector = player.entity_id;
        self.show_taken(entity_id, collector, taken);
        self.leave(entity_id, left);
    }

    /// Lets the mob `collector` take one of an item on the ground.
    pub(super) fn take_one(&mut self, entity_id: i32, collector: i32) -> Option<ItemStack> {
        let stack = self.drops.get(&entity_id)?.item.stack.clone();
        let (one, rest) = stack.split(1).ok()?;
        self.show_taken(entity_id, collector, 1);
        self.leave(entity_id, rest.map_or(0, |rest| rest.count()));
        Some(one)
    }

    /// Lets everybody who sees an item see how somebody takes so many of it.
    pub(super) fn show_taken(&self, entity_id: i32, collector: i32, taken: u16) {
        let mut collect = Vec::new();
        put_varint(entity_id as u32, &mut collect);
        put_varint(collector as u32, &mut collect);
        put_varint(u32::from(taken), &mut collect);
        let collect = Arc::new(Packet {
            id: clientbound::TAKE_ITEM_ENTITY,
            body: collect,
        });
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) || viewer.entity_id == collector {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&collect)));
            }
        }
    }

    /// Leaves so many of an item on the ground.
    fn leave(&mut self, entity_id: i32, left: u16) {
        if left == 0 {
            self.remove_drop(entity_id);
        } else if let Some(item) = self.drops.get_mut(&entity_id)
            && let Ok((rest, taken)) = item.item.stack.clone().split(left)
        {
            if taken.is_some() {
                self.entity_work.note(entity_id, item.chunk());
            }
            item.item.stack = rest;
            self.show_stack(entity_id);
        }
    }

    /// Lets everybody who sees an item know its stack.
    fn show_stack(&self, entity_id: i32) {
        let Some(item) = self.drops.get(&entity_id) else {
            return;
        };
        let (ids, dynamic) = (&self.ids, &self.dynamic_ids);
        let Some(meta) = item_metadata_packet(entity_id, &item.item.stack, ids, dynamic) else {
            return;
        };
        let meta = Arc::new(meta);
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&meta)));
            }
        }
    }

    /// Hurts and pushes an item in an explosion, which may destroy it.
    pub(super) fn blast_item(&mut self, entity_id: i32, damage: f32, push: [f64; 3]) {
        let Some(item) = self.drops.get_mut(&entity_id) else {
            return;
        };
        if !item.item.hurt(damage) {
            self.remove_drop(entity_id);
            return;
        }
        for (speed, push) in item.item.velocity.iter_mut().zip(push) {
            *speed += push;
        }
        item.resting = false;
        self.entity_work.note(entity_id, item.chunk());
    }

    fn remove_drop(&mut self, entity_id: i32) {
        let Some(mut removed) = self.drops.remove(&entity_id) else {
            return;
        };
        self.entity_work.note_gone(entity_id, &mut removed);
        let mut body = Vec::new();
        RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
        let removed = Arc::new(Packet {
            id: clientbound::REMOVE_ENTITIES,
            body,
        });
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&removed)));
            }
        }
    }

    /// Spawns, moves and removes item entities on each viewer's client: all, or
    /// `only` one.
    fn track_drops(&mut self, only: Option<i32>) {
        let Some(entity_type) = self.item_entity_type.and_then(|t| i32::try_from(t).ok()) else {
            return;
        };
        let (one, all) = match only {
            Some(id) => (self.drops.get_mut(&id), None),
            None => (None, Some(self.drops.values_mut())),
        };
        for item in one.into_iter().chain(all.into_iter().flatten()) {
            let at = item.position();
            let spawn = spawn_packets(item, entity_type, &self.ids, &self.dynamic_ids);
            let spawn = spawn.map(|packets| packets.map(Arc::new));
            let news = std::mem::take(&mut item.news);
            for viewer in self.players.values_mut() {
                let visible = viewer.is_shown(at, LYING);
                let known = viewer.seen.contains(&item.entity_id);
                if visible && !known {
                    if let Some(packets) = &spawn {
                        viewer.handle.send(Outgoing::Together(packets.to_vec()));
                    }
                    viewer.seen.insert(item.entity_id);
                } else if !visible && known {
                    viewer.seen.remove(&item.entity_id);
                    let mut body = Vec::new();
                    RemoveEntitiesPacket::single(item.entity_id).encode_payload(&mut body);
                    viewer.handle.send(Outgoing::Packet(Packet {
                        id: clientbound::REMOVE_ENTITIES,
                        body,
                    }));
                } else if visible {
                    for packet in &news {
                        viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
                    }
                }
            }
        }
    }
}

/// Whether the box of an item or orb of that size touches a player's pickup box.
pub(super) fn in_pickup_box(player: [f64; 3], item: [f64; 3], half_size: f64) -> bool {
    let half_width = super::blocks::PLAYER_WIDTH / 2.0 + PICKUP_REACH_HORIZONTAL + half_size;
    let bottom = player[1] - PICKUP_REACH_VERTICAL - 2.0 * half_size;
    let top = player[1] + super::blocks::PLAYER_HEIGHT + PICKUP_REACH_VERTICAL;
    (item[0] - player[0]).abs() <= half_width
        && (item[2] - player[2]).abs() <= half_width
        && (bottom..=top).contains(&item[1])
}

/// Set Entity Data carrying an item entity's full stack (including data
/// components) at metadata index 8 (`Slot`, type 7).
fn item_metadata_packet(
    entity_id: i32,
    stack: &ItemStack,
    ids: &ProtocolIds,
    dynamic: &DynamicRegistryIds,
) -> Option<Packet> {
    let mut metadata_body = Vec::new();
    put_varint(entity_id as u32, &mut metadata_body);
    metadata_body.push(METADATA_ITEM);
    put_varint(METADATA_TYPE_SLOT, &mut metadata_body);
    encode_slot(&Some(stack.clone()), ids, dynamic, &mut metadata_body).ok()?;
    metadata_body.push(METADATA_TERMINATOR);
    Some(Packet {
        id: clientbound::SET_ENTITY_DATA,
        body: metadata_body,
    })
}

/// Spawn Entity and the metadata carrying the stack.
fn spawn_packets(
    item: &Dropped,
    entity_type: i32,
    ids: &ProtocolIds,
    dynamic: &DynamicRegistryIds,
) -> Option<[Packet; 2]> {
    let spawn = SpawnEntityPacket::new(EntitySpawnFields {
        entity_id: item.entity_id,
        uuid: item.item.uuid,
        entity_type,
        // The short moves go on from what the others know.
        position: item.known.position(),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    })
    .ok()?
    .with_velocity(item.item.velocity);
    let mut spawn_body = Vec::new();
    spawn.encode_payload(&mut spawn_body);
    let mut metadata = item_metadata_packet(item.entity_id, &item.item.stack, ids, dynamic)?;
    metadata.body.pop();
    item.flames.put(&mut metadata.body);
    metadata.body.push(METADATA_TERMINATOR);
    Some([
        Packet {
            id: clientbound::ADD_ENTITY,
            body: spawn_body,
        },
        metadata,
    ])
}

/// Teleport Entity (`entity_position_sync`) to the item's position.
fn position_packet(entity_id: i32, position: [f64; 3], on_ground: bool) -> Packet {
    let mut body = Vec::new();
    put_varint(entity_id as u32, &mut body);
    put_varint(0, &mut body); // linear path
    for axis in position {
        body.extend(axis.to_be_bytes());
    }
    body.extend(0f32.to_be_bytes());
    body.extend(0f32.to_be_bytes());
    body.push(u8::from(on_ground));
    Packet {
        id: clientbound::ENTITY_POSITION_SYNC,
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_keys_split_into_name_and_properties() {
        let (name, properties) = parse_state("minecraft:oak_door[facing=east,half=lower]");
        assert_eq!(name, "minecraft:oak_door");
        assert_eq!(properties.get("half").map(String::as_str), Some("lower"));
        assert_eq!(parse_state("minecraft:stone").1.len(), 0);
    }

    #[test]
    fn the_pickup_box_reaches_a_block_around_the_player() {
        let feet = [0.5, 64.0, 0.5];
        assert!(in_pickup_box(feet, [1.8, 64.1, 0.5], ITEM_HALF_SIZE));
        assert!(!in_pickup_box(feet, [2.5, 64.1, 0.5], ITEM_HALF_SIZE));
        assert!(in_pickup_box(feet, [0.5, 63.5, 0.5], ITEM_HALF_SIZE));
        assert!(!in_pickup_box(feet, [0.5, 62.9, 0.5], ITEM_HALF_SIZE));
        assert!(in_pickup_box(feet, [0.5, 66.3, 0.5], ITEM_HALF_SIZE));
    }

    #[test]
    fn item_metadata_encodes_components_matching_official_26_3() {
        use crate::item::ItemComponents;
        use crate::java_wire::read_varint;
        use crate::protocol::slot::decode_slot;

        let report = r#"{
            "minecraft:item": { "entries": {
                "minecraft:diamond_sword": { "protocol_id": 1050 }
            } },
            "minecraft:data_component_type": { "entries": {
                "minecraft:damage": { "protocol_id": 3 },
                "minecraft:custom_name": { "protocol_id": 6 },
                "minecraft:enchantments": { "protocol_id": 13 }
            } },
            "minecraft:potion": { "entries": {} },
            "minecraft:mob_effect": { "entries": {} },
            "minecraft:entity_type": { "entries": { "minecraft:item": { "protocol_id": 72 } } },
            "minecraft:attribute": { "entries": {} }
        }"#;
        let ids = ProtocolIds::from_json_str(std::path::Path::new("r.json"), report).unwrap();
        // Match the official 26.3 sharpness network id (33) by placing 33 placeholders before it.
        let mut names: Vec<String> = (0..33).map(|i| format!("\"minecraft:e{i}\"")).collect();
        names.push("\"minecraft:sharpness\"".to_owned());
        let manifest_toml = format!(
            "version = \"26.3\"\n[registries]\n\
             \"minecraft:dimension_type\" = [\"minecraft:overworld\"]\n\
             \"minecraft:worldgen/biome\" = [\"minecraft:plains\"]\n\
             \"minecraft:damage_type\" = [\"minecraft:generic\"]\n\
             \"minecraft:chat_type\" = [\"minecraft:chat\", \"minecraft:say_command\"]\n\
             \"minecraft:world_clock\" = [\"minecraft:overworld\"]\n\
             \"minecraft:enchantment\" = [{}]\n",
            names.join(", ")
        );
        let manifest = crate::registry_manifest::parse(&manifest_toml).unwrap();
        let dynamic = DynamicRegistryIds::from_manifest(&manifest);

        let components = ItemComponents::new()
            .with_damage(12)
            .with_custom_name("Blade")
            .with_enchantment("minecraft:sharpness", 5)
            .unwrap();
        let stack = ItemStack::try_new("minecraft:diamond_sword", 1, 1)
            .unwrap()
            .with_components(components)
            .unwrap();
        let packet = item_metadata_packet(76, &stack, &ids, &dynamic).expect("metadata");
        assert_eq!(packet.id, clientbound::SET_ENTITY_DATA);

        let mut rest = packet.body.as_slice();
        let (entity_id, n) = read_varint(rest).unwrap().unwrap();
        assert_eq!(entity_id, 76);
        rest = &rest[n..];
        assert_eq!(rest[0], METADATA_ITEM);
        assert_eq!(rest[1], METADATA_TYPE_SLOT as u8);
        rest = &rest[2..];
        let (decoded, consumed) = decode_slot(rest, &ids, &dynamic).unwrap();
        let decoded = decoded.expect("non-empty stack");
        assert_eq!(decoded.item(), "minecraft:diamond_sword");
        assert_eq!(decoded.count(), 1);
        assert_eq!(decoded.components().damage(), Some(12));
        assert_eq!(decoded.components().custom_name(), Some("Blade"));
        assert_eq!(
            decoded
                .components()
                .enchantments()
                .get("minecraft:sharpness"),
            Some(&5)
        );
        assert_eq!(&rest[consumed..], &[METADATA_TERMINATOR]);
    }

    #[test]
    fn creative_drop_throttle_matches_official_26_3_measurements() {
        let mut spam = 0u32;
        // Official 26.3 allows 74 drops in a single tick (74 * 20 = 1480 < 1500).
        let burst: usize = (0..200).filter(|_| allow_creative_drop(&mut spam)).count();
        assert_eq!(burst, 74);
        assert_eq!(spam, 1480);

        // Waiting 1 tick lets 1 drop through (1479 + 20 = 1499 < 1500), then steady state is 1 per 20 ticks.
        spam = spam.saturating_sub(1);
        assert_eq!((0..5).filter(|_| allow_creative_drop(&mut spam)).count(), 1);
        assert_eq!(spam, 1499);
        for _ in 0..19 {
            spam = spam.saturating_sub(1);
            assert!(!allow_creative_drop(&mut spam));
        }
        spam = spam.saturating_sub(1);
        assert!(allow_creative_drop(&mut spam));

        // Matches official measurements after a full burst (spam = 1480):
        // 23 ticks -> 2 drops, 43 ticks -> 3 drops, 103 ticks -> 6 drops.
        for (ticks, expected) in [(23u32, 2usize), (43, 3), (103, 6)] {
            let mut s = 1480u32.saturating_sub(ticks);
            let allowed = (0..20).filter(|_| allow_creative_drop(&mut s)).count();
            assert_eq!(allowed, expected, "after {ticks} ticks");
        }
    }
}
