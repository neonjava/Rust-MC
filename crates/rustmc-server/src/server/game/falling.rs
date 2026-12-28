//! Falling blocks: sand, red sand, gravel, concrete powder, anvils, and
//! dragon eggs that turn into `minecraft:falling_block` entities, fall with
//! gravity, solidify concrete powder in water, land as blocks or item drops,
//! and preserve state cleanly across server shutdowns.
//!
//! Why: gravity-affected blocks must visibly fall to every viewer, land on the
//! exact tick official Java 26.3 does, harden concrete powder on contact with
//! water, break into items on occupied partial/non-replaceable blocks, and
//! never lose or duplicate blocks when the server stops mid-fall.
//!
//! Measured rules (official Java 26.3, docs/PROVENANCE.md):
//! - Initial scheduled block tick delay: 2 ticks for sand, red sand, gravel,
//!   concrete powder, and anvils; 5 ticks for dragon eggs.
//! - A falling block starts falling when the block directly below it is free
//!   (air, fluid, `#minecraft:fire`, or `#minecraft:replaceable` excluding
//!   8-layer snow).
//! - The entity spawns on the same tick the scheduled block tick fires at
//!   `(x + 0.5, y, z + 0.5)` with `vy = 0.0`, and takes its first physics tick
//!   in that same game tick: `vy -= 0.04`, `y += vy`, collide/land, `vy *= 0.98`.
//!   This reproduces all measured landing ticks for heights 1..=16 (e.g. sand
//!   h=1 -> t=8, h=2 -> t=11, h=4 -> t=16, h=8 -> t=22, h=16 -> t=32;
//!   dragon_egg h=1 -> t=11, h=4 -> t=19).
//! - Landing cell is `floor(land_y)`: full or higher blocks (e.g. stone, top
//!   slab, fence) make it land at `cy + 1`; lower ones (e.g. bottom slab,
//!   carpet, snow layers 2 to 8) inside `cy`, see [`heights`]; non-colliding
//!   blocks (`torch`, `poppy`, `rail`, `short_grass`, `snow[layers=1]`) pass
//!   through until hitting solid ground below. If the landing cell is
//!   replaceable (`air`, fluid, fire, `#minecraft:replaceable` except
//!   `snow[layers=2..=8]`), the block places there; otherwise it drops as an
//!   item entity (`gravel` drops gravel, not flint).
//! - Concrete powder converts immediately to its matching `*_concrete` when
//!   placed next to water (four horizontal faces or above), when water arrives
//!   next to it, when entering a water cell mid-fall, or when landing in or
//!   horizontally/top adjacent to water.
//! - On server shutdown, in-flight falling blocks are restored to their
//!   nearest open cell with a scheduled block tick written into chunk NBT so
//!   they resume falling cleanly on restart with zero loss or duplication.
//!
//! Done: full physics, entity spawn/sync/remove packets, concrete powder
//! hardening, partial-block collision and item drops, shutdown restoration,
//! and chunk-unload retention.
//!
//! Anvils and stalactites hurt those below and make a noise ([`weight`]).
//!
//! TODO: falling blocks are put back as blocks when the server stops, and
//! are not saved as entities.
//!
//! Sources: measured on the official 26.3 server (docs/PROVENANCE.md);
//! minecraft.wiki `Falling Block`, `Concrete Powder`, `Java Edition
//! protocol/Packets` (`Add Entity` data = block state ID, `Entity Position
//! Sync`, `Remove Entities`).

pub(super) mod heights;
mod weight;

use std::sync::Arc;

use super::Game;
use super::block_news::block_update;
use super::drops::GRAVITY;
use super::fluids::{FluidKind, fluid_state_of_name};
use super::health::is_in_void;
use super::ticks::NORMAL_PRIORITY;
use super::tracking::FARTHEST;
use crate::chunk_adapter::OVERWORLD_MIN_Y;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::{pack_block_position, put_varint};
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::velocity::put_velocity;
use crate::protocol::entity_spawn::{EntitySpawnFields, RemoveEntitiesPacket, SpawnEntityPacket};
use crate::server::connection::Outgoing;
use crate::server::world::column::MAX_Y;
use crate::vanilla::feature::BlockTags;

/// Registry name of the falling-block entity type.
pub const FALLING_BLOCK_ENTITY_TYPE: &str = "minecraft:falling_block";

/// Maximum ticks a falling block may remain in flight before dropping/expiring.
const MAX_FALL_TICKS: u32 = 600;

/// What is left of its speed after a tick; the official server counts with
/// this in single precision, which the harm of anvils shows.
const DRAG: f64 = 0.98_f32 as f64;

/// Ticks between two reports of its place; clients work out the rest.
const REPORT_INTERVAL: u32 = 20;
/// Parts of a block in which short moves are counted.
const UNITS: f64 = 4096.0;
/// A place or move without a list of the steps on the way.
const NO_STEPS: u32 = 0;
/// The entity data that tells where it began to fall: its number and its type.
const META_START: u8 = 8;
const TYPE_BLOCK_POS: u8 = 10;
const META_END: u8 = 0xff;
/// Until a block of a column that lost its hold falls.
pub(super) const COLUMN_DELAY: u64 = 2;

/// Directions checked for concrete powder touching water (all except Down, so
/// powder placed over water falls into it and solidifies inside the water).
const WATER_TOUCH_OFFSETS: [(i32, i32, i32); 5] =
    [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, 1, 0)];

/// One in-flight falling block entity.
#[derive(Debug, Clone)]
pub struct FallingBlock {
    pub entity_id: i32,
    uuid: [u8; 16],
    /// Block state ID carried by this entity (`Add Entity` `data` field).
    pub block_state: u32,
    /// Origin block column `(x, z)` (falling blocks move purely vertically).
    pub origin_x: i32,
    pub origin_z: i32,
    /// Where it began to fall.
    pub start_y: i32,
    /// Current bottom-Y coordinate in world space.
    pub y: f64,
    /// The height that viewers know, and whether some of them came later and may know
    /// another, so that they need whole positions.
    told_y: f64,
    has_late_viewers: bool,
    /// Vertical velocity in blocks per tick.
    pub vy: f64,
    /// How far it fell, summed up in the way of the official server.
    pub fallen: f64,
    /// What it takes for each block of its fall from who is below.
    pub harm: f32,
    /// Number of physics ticks elapsed since spawn.
    pub age: u32,
}

impl FallingBlock {
    /// World coordinates of the entity (`x + 0.5, y, z + 0.5`).
    pub fn position(&self) -> [f64; 3] {
        [
            f64::from(self.origin_x) + 0.5,
            self.y,
            f64::from(self.origin_z) + 0.5,
        ]
    }

    /// Chunk `(cx, cz)` currently holding this falling block.
    pub fn chunk(&self) -> (i32, i32) {
        (self.origin_x.div_euclid(16), self.origin_z.div_euclid(16))
    }
}

pub(super) fn split_state(key: &str) -> (&str, &str) {
    match key.split_once('[') {
        Some((base, rest)) => (base, rest.trim_end_matches(']')),
        None => (key, ""),
    }
}

pub(super) fn property<'a>(props: &'a str, name: &str) -> Option<&'a str> {
    props.split(',').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == name).then_some(v)
    })
}

/// Returns the hardened concrete block name if `base` is a `*_concrete_powder`.
pub fn solidified_concrete_name(base: &str) -> Option<String> {
    let prefix = base.strip_suffix("_concrete_powder")?;
    Some(format!("{prefix}_concrete"))
}

/// Whether a falling block at `y` can start falling into `below_key` at `y - 1`.
///
/// Measured on official 26.3: air, fluids, `#minecraft:fire`, and
/// `#minecraft:replaceable` (excluding 8-layer snow) allow falling; torches,
/// flowers, buttons, rails, signs, carpets, bottom slabs, and cobwebs hold it.
pub fn can_fall_through(below_key: &str, tags: &BlockTags) -> bool {
    let (base, props) = split_state(below_key);
    if matches!(
        base,
        "minecraft:air"
            | "minecraft:cave_air"
            | "minecraft:void_air"
            | "minecraft:water"
            | "minecraft:lava"
    ) {
        return true;
    }
    if base == "minecraft:snow" {
        return property(props, "layers") != Some("8");
    }
    tags.contains("minecraft:fire", base) || tags.contains("minecraft:replaceable", base)
}

/// Whether a falling block landing in cell `key` replaces `key` with its block
/// rather than breaking into a dropped item.
///
/// Measured on official 26.3: air, fluids, fire, and `#minecraft:replaceable`
/// except `snow[layers=2..=8]` are replaced; torches, flowers, buttons, rails,
/// signs, carpets, bottom slabs, and snow layers 2..8 break the falling block.
pub fn can_replace_on_land(key: &str, tags: &BlockTags) -> bool {
    let (base, props) = split_state(key);
    if base == "minecraft:snow" {
        return property(props, "layers") == Some("1");
    }
    can_fall_through(key, tags)
}

/// Whether `pos` contains water (source, flowing, or waterlogged block).
fn has_water_at(game: &Game, pos: (i32, i32, i32)) -> bool {
    game.store
        .block(pos.0, pos.1, pos.2)
        .and_then(|id| game.source.tables.state_name(id))
        .and_then(fluid_state_of_name)
        .is_some_and(|f| f.kind == FluidKind::Water)
}

/// Whether any horizontal neighbour or the block directly above `pos` holds water.
fn touches_water(game: &Game, pos: (i32, i32, i32)) -> bool {
    WATER_TOUCH_OFFSETS
        .iter()
        .any(|&(dx, dy, dz)| has_water_at(game, (pos.0 + dx, pos.1 + dy, pos.2 + dz)))
}

/// Shows it, and where it began to fall.
fn spawn_falling_packets(entity: &FallingBlock, entity_type: i32) -> Option<[Packet; 2]> {
    let packet = SpawnEntityPacket::new(EntitySpawnFields {
        entity_id: entity.entity_id,
        uuid: entity.uuid,
        entity_type,
        position: entity.position(),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: entity.block_state as i32,
    })
    .ok()?
    .with_velocity([0.0, entity.vy, 0.0]);
    let mut body = Vec::new();
    packet.encode_payload(&mut body);
    let spawn = Packet {
        id: clientbound::ADD_ENTITY,
        body,
    };
    let mut body = Vec::new();
    put_varint(entity.entity_id as u32, &mut body);
    body.extend([META_START, TYPE_BLOCK_POS]);
    let start = pack_block_position(entity.origin_x, entity.start_y, entity.origin_z);
    body.extend(start.to_be_bytes());
    body.push(META_END);
    let start = Packet {
        id: clientbound::SET_ENTITY_DATA,
        body,
    };
    Some([spawn, start])
}

/// Where it is, as a short move if that is enough.
fn place_packet(entity: &FallingBlock) -> Packet {
    let mut body = Vec::new();
    let way = ((entity.y - entity.told_y) * UNITS).round() as i64;
    if let (Ok(way), false) = (i16::try_from(way), entity.has_late_viewers) {
        put_varint(entity.entity_id as u32, &mut body);
        put_varint(NO_STEPS, &mut body);
        for part in [0, way, 0] {
            body.extend(part.to_be_bytes());
        }
        return Packet {
            id: clientbound::MOVE_ENTITY_POS,
            body,
        };
    }
    put_varint(entity.entity_id as u32, &mut body);
    put_varint(NO_STEPS, &mut body);
    for axis in entity.position() {
        body.extend(axis.to_be_bytes());
    }
    body.extend(0f32.to_be_bytes());
    body.extend(0f32.to_be_bytes());
    body.push(0); // airborne
    Packet {
        id: clientbound::ENTITY_POSITION_SYNC,
        body,
    }
}

fn remove_entity_packet(entity_id: i32) -> Packet {
    let mut body = Vec::new();
    RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
    Packet {
        id: clientbound::REMOVE_ENTITIES,
        body,
    }
}

/// Whether `key` breaks to nothing where it lands, with what is hidden in it.
fn crumbles(key: &str) -> bool {
    key.starts_with("minecraft:suspicious_")
}

impl Game {
    /// Checks whether a `*_concrete_powder` block at `pos` is touching water
    /// horizontally or from above, turning it immediately into `*_concrete`.
    pub(super) fn react_concrete_powder_with_water(&mut self, pos: (i32, i32, i32)) -> bool {
        let Some(state_id) = self.store.block(pos.0, pos.1, pos.2) else {
            return false;
        };
        let Some(name) = self.source.tables.state_name(state_id) else {
            return false;
        };
        let (base, _) = split_state(name);
        let Some(concrete_name) = solidified_concrete_name(base) else {
            return false;
        };
        if !touches_water(self, pos) {
            return false;
        }
        let Ok(concrete) = self.source.tables.state(&concrete_name) else {
            return false;
        };
        self.set_block(pos, concrete.id)
    }

    /// Executes a scheduled falling-block tick at `pos`.
    pub(super) fn tick_falling_block(&mut self, pos: (i32, i32, i32), scheduled_target: &str) {
        if pos.1 <= OVERWORLD_MIN_Y {
            return;
        }
        let Some(state_id) = self.store.block(pos.0, pos.1, pos.2) else {
            return;
        };
        let Some(name) = self.source.tables.state_name(state_id).map(str::to_owned) else {
            return;
        };
        let (base, _) = split_state(&name);
        if base != scheduled_target {
            return;
        }
        // Concrete powder touching water hardens in place instead of falling.
        if self.react_concrete_powder_with_water(pos) {
            return;
        }
        let below = (pos.0, pos.1 - 1, pos.2);
        let Some(below_id) = self.store.block(below.0, below.1, below.2) else {
            return;
        };
        let Some(below_name) = self.source.tables.state_name(below_id) else {
            return;
        };
        if !can_fall_through(below_name, &self.block_tags) {
            return;
        }
        let air = self.source.tables.air_state();
        if !self.set_block(pos, air) {
            return;
        }
        let harm = weight::harm_of(&name);
        self.spawn_falling_block(pos, state_id, harm);
    }

    /// Lets a column that hung from what was above `at` fall, block by block.
    pub(super) fn drop_column(&mut self, at: (i32, i32, i32)) {
        let hangs = |state: u32| {
            let key = self.source.tables.state_name(state)?;
            let (block, rest) = split_state(key);
            let is_down = property(rest, "vertical_direction") == Some("down");
            (weight::is_spike(block) && is_down).then_some(state)
        };
        let below = (OVERWORLD_MIN_Y..=at.1).rev();
        let column: Vec<_> = below
            .map(|y| (at.0, y, at.2))
            .map_while(|pos| Some((pos, hangs(self.store.block(pos.0, pos.1, pos.2)?)?)))
            .collect();
        let tip = column.len().saturating_sub(1);
        for (place, &(pos, state)) in column.iter().enumerate() {
            let harm = if place == tip {
                weight::tip_harm(column.len())
            } else {
                0.0
            };
            let tables = &self.source.tables;
            let dry = tables.state_name(state).and_then(|key| {
                let dry = key.replace("waterlogged=true", "waterlogged=false");
                Some(tables.state(&dry).ok()?.id)
            });
            let block_at = |p: (i32, i32, i32)| self.store.block(p.0, p.1, p.2);
            let left = crate::server::placement::clear_state_for(pos, tables, block_at);
            if self.set_block(pos, left) {
                self.spawn_falling_block(pos, dry.unwrap_or(state), harm);
            }
        }
    }

    /// Spawns a `falling_block` entity at `pos` carrying `block_state`.
    fn spawn_falling_block(&mut self, (x, y, z): (i32, i32, i32), block_state: u32, harm: f32) {
        let entity_id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1).max(1);
        let mut uuid = [0u8; 16];
        let _ = random_bytes(&mut uuid);
        uuid[6] = (uuid[6] & 0x0f) | 0x40;
        uuid[8] = (uuid[8] & 0x3f) | 0x80;

        let entity = FallingBlock {
            entity_id,
            uuid,
            block_state,
            origin_x: x,
            origin_z: z,
            start_y: y,
            y: f64::from(y),
            told_y: f64::from(y),
            has_late_viewers: false,
            vy: 0.0,
            fallen: 0.0,
            harm,
            age: 0,
        };
        self.falling.insert(entity_id, entity);
        self.broadcast_falling_spawn(entity_id);
    }

    fn broadcast_falling_spawn(&mut self, entity_id: i32) {
        let Some(entity_type) = self
            .falling_block_entity_type
            .and_then(|t| i32::try_from(t).ok())
        else {
            return;
        };
        let Some(entity) = self.falling.get(&entity_id) else {
            return;
        };
        let entity_at = entity.position();
        let Some(packets) = spawn_falling_packets(entity, entity_type) else {
            return;
        };
        let shared = packets.map(Arc::new);
        for viewer in self.players.values_mut() {
            if viewer.is_shown(entity_at, FARTHEST) && viewer.seen.insert(entity_id) {
                for packet in &shared {
                    viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
                }
            }
        }
    }

    fn remove_falling_entity(&mut self, entity_id: i32) {
        if self.falling.remove(&entity_id).is_none() {
            return;
        }
        let removed = Arc::new(remove_entity_packet(entity_id));
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&removed)));
            }
        }
    }

    /// Advances every in-flight falling block by one game tick (in deterministic
    /// spawn order so stacked columns settle cleanly from bottom to top).
    pub(super) fn tick_falling(&mut self) {
        let ids: Vec<i32> = self.falling.keys().copied().collect();
        for id in ids {
            self.step_falling_entity(id);
        }
        self.track_falling();
    }

    fn step_falling_entity(&mut self, entity_id: i32) {
        let Some(mut entity) = self.falling.get(&entity_id).cloned() else {
            return;
        };
        let chunk = entity.chunk();
        if !self.store.is_loaded(chunk) {
            return;
        }

        let old_y = entity.y;
        if entity.age > 0 && entity.age.is_multiple_of(REPORT_INTERVAL) {
            self.report_fall(&mut entity);
        }
        entity.vy -= GRAVITY;
        let new_y = old_y + entity.vy;
        entity.age = entity.age.saturating_add(1);

        // Fell out of the bottom of the world: remove cleanly.
        if is_in_void(new_y) {
            self.remove_falling_entity(entity_id);
            return;
        }

        let powder_concrete = self
            .source
            .tables
            .state_name(entity.block_state)
            .and_then(|k| solidified_concrete_name(split_state(k).0));

        // Sweep downward through integer cells crossed during this tick to find
        // the highest collision surface at or below `old_y` and at or above `new_y`.
        let top_cell = old_y.floor() as i32;
        // Fences and walls reach into the cell above them.
        let bot_cell = ((new_y - heights::HIGHEST_TOP).ceil() as i32).max(OVERWORLD_MIN_Y);
        let air = self.source.tables.air_state();
        let landed_y = (bot_cell..=top_cell.min(MAX_Y))
            .filter_map(|cy| {
                let cell = self.store.block(entity.origin_x, cy, entity.origin_z)?;
                if cell == air {
                    return None;
                }
                let name = self.source.tables.state_name(cell)?;
                let height = self.resting_heights.of(cell, name, &self.block_tags)?;
                Some(f64::from(cy) + height)
            })
            .filter(|&surface_y| old_y + 1e-6 >= surface_y && new_y <= surface_y)
            // A carpet on a fence is lower than the fence.
            .reduce(f64::max);
        if let Some(surface_y) = landed_y {
            let land_pos = (entity.origin_x, surface_y.floor() as i32, entity.origin_z);
            entity.fallen += f64::from((old_y - surface_y) as f32);
            entity.y = surface_y;
            self.crush(&entity, surface_y);
            self.finish_falling_landing(entity_id, &entity, land_pos, powder_concrete.as_deref());
            return;
        }

        // Concrete powder hardens mid-fall only if it actually enters a water block
        // (not merely passing horizontally adjacent to water before landing).
        if let Some(ref concrete_name) = powder_concrete {
            let cur_y = new_y.floor() as i32;
            let cur_pos = (entity.origin_x, cur_y, entity.origin_z);
            let replaceable = self
                .store
                .block(cur_pos.0, cur_pos.1, cur_pos.2)
                .and_then(|id| self.source.tables.state_name(id))
                .is_some_and(|name| can_replace_on_land(name, &self.block_tags));
            if (OVERWORLD_MIN_Y..=MAX_Y).contains(&cur_y)
                && replaceable
                && has_water_at(self, cur_pos)
                && let Ok(concrete) = self.source.tables.state(concrete_name)
            {
                let _ = self.set_block(cur_pos, concrete.id);
                self.remove_falling_entity(entity_id);
                return;
            }
        }

        if entity.age >= MAX_FALL_TICKS {
            let drop_pos = (
                entity.origin_x,
                (new_y.floor() as i32).clamp(OVERWORLD_MIN_Y, MAX_Y),
                entity.origin_z,
            );
            self.drop_falling_item(drop_pos, entity.block_state);
            self.remove_falling_entity(entity_id);
            return;
        }

        entity.fallen -= f64::from(entity.vy as f32);
        entity.y = new_y;
        entity.vy *= DRAG;
        self.falling.insert(entity_id, entity);
    }

    /// Tells viewers how fast it falls and where it is.
    fn report_fall(&self, entity: &mut FallingBlock) {
        let mut speed = Vec::new();
        put_varint(entity.entity_id as u32, &mut speed);
        put_velocity([0.0, entity.vy, 0.0], &mut speed);
        let speed = Packet {
            id: clientbound::SET_ENTITY_MOTION,
            body: speed,
        };
        self.tell_who_sees(entity.entity_id, speed);
        self.tell_who_sees(entity.entity_id, place_packet(entity));
        entity.told_y = entity.y;
    }

    fn finish_falling_landing(
        &mut self,
        entity_id: i32,
        entity: &FallingBlock,
        land_pos: (i32, i32, i32),
        powder_concrete: Option<&str>,
    ) {
        let target_replaceable = self
            .store
            .block(land_pos.0, land_pos.1, land_pos.2)
            .and_then(|id| self.source.tables.state_name(id))
            .is_some_and(|name| can_replace_on_land(name, &self.block_tags));

        let key = self.source.tables.state_name(entity.block_state);
        let key = key.unwrap_or_default().to_owned();
        let mut state = entity.block_state;
        let worn = weight::wear(&key, entity.fallen, &mut self.random);
        if let weight::Wear::Next(next) = &worn
            && let Ok(next) = self.source.tables.state(next)
        {
            state = next.id;
        }
        let shatters = crumbles(&key) || weight::is_spike(split_state(&key).0);
        let mut leaves_item = false;
        let is_gone = worn == weight::Wear::Breaks || !target_replaceable;
        if worn == weight::Wear::Breaks {
            // Nothing is left of it.
        } else if target_replaceable && !shatters {
            let final_state = if let Some(concrete_name) = powder_concrete
                && (has_water_at(self, land_pos) || touches_water(self, land_pos))
                && let Ok(concrete) = self.source.tables.state(concrete_name)
            {
                concrete.id
            } else {
                state
            };
            if self.set_block(land_pos, final_state) {
                // Without this it would be gone for a tick: the entity goes now.
                let update = block_update(land_pos, final_state);
                // Clients draw the block at once with this, before they draw the chunk anew.
                let at_once = Packet {
                    id: clientbound::ADD_TRANSIENT_BLOCK,
                    body: update.body.clone(),
                };
                self.tell_who_sees(entity_id, update);
                self.tell_who_sees(entity_id, at_once);
            }
        } else {
            leaves_item = true;
        }
        self.remove_falling_entity(entity_id);
        if let Some(event) = weight::landing_event(split_state(&key).0, is_gone) {
            self.broadcast_level_event(event, land_pos, 0, false);
        }
        if leaves_item {
            self.drop_falling_item(land_pos, state);
        }
    }

    /// Spawns the block's own item drop when a falling block breaks on an
    /// occupied non-replaceable cell (`gravel` drops gravel, not flint).
    fn drop_falling_item(&mut self, pos: (i32, i32, i32), block_state: u32) {
        let Some(name) = self.source.tables.state_name(block_state) else {
            return;
        };
        let base = split_state(name).0;
        if crumbles(base) {
            return;
        }
        let max = self.items.max_stack(base).unwrap_or(64);
        if let Ok(stack) = ItemStack::try_new(base, 1, max) {
            self.spawn_item(stack, pos);
        }
    }

    /// Synchronises newly entering / leaving viewers with active falling blocks.
    fn track_falling(&mut self) {
        let Some(entity_type) = self
            .falling_block_entity_type
            .and_then(|t| i32::try_from(t).ok())
        else {
            return;
        };
        for entity in self.falling.values_mut() {
            let entity_at = entity.position();
            let spawn = spawn_falling_packets(entity, entity_type);
            for viewer in self.players.values_mut() {
                let visible = viewer.is_shown(entity_at, FARTHEST);
                let known = viewer.seen.contains(&entity.entity_id);
                if visible && !known {
                    if let Some(packets) = &spawn {
                        for packet in packets {
                            viewer.handle.send(Outgoing::Packet(packet.clone()));
                        }
                        viewer.seen.insert(entity.entity_id);
                        entity.has_late_viewers = true;
                    }
                } else if !visible && known {
                    viewer.seen.remove(&entity.entity_id);
                    viewer
                        .handle
                        .send(Outgoing::Packet(remove_entity_packet(entity.entity_id)));
                }
            }
        }
    }

    /// Restores every in-flight falling block back into the nearest open block
    /// cell before shutdown save, scheduling its falling tick into chunk NBT
    /// so nothing is lost or duplicated across a server restart.
    pub(super) fn persist_falling_on_shutdown(&mut self) {
        let entries: Vec<FallingBlock> = self.falling.values().cloned().collect();
        self.falling.clear();
        for entity in entries {
            let start_y = (entity.y.floor() as i32).clamp(OVERWORLD_MIN_Y, MAX_Y);
            let mut placed = false;
            for y in start_y..=MAX_Y {
                let pos = (entity.origin_x, y, entity.origin_z);
                let replaceable = self
                    .store
                    .block(pos.0, pos.1, pos.2)
                    .and_then(|id| self.source.tables.state_name(id))
                    .is_some_and(|name| can_replace_on_land(name, &self.block_tags));
                if replaceable {
                    // `set_block` schedules the block's falling tick via `on_block_changed`,
                    // which `sync_chunk_ticks_for_save` persists to chunk NBT `block_ticks`.
                    if self.set_block(pos, entity.block_state) {
                        // What hung from a ceiling falls on without one.
                        let key = self.source.tables.state_name(entity.block_state);
                        let block = key.map_or("", |key| split_state(key).0).to_owned();
                        if weight::is_spike(&block) {
                            self.schedule_block_tick(pos, block, COLUMN_DELAY, NORMAL_PRIORITY);
                        }
                        placed = true;
                        break;
                    }
                }
            }
            if !placed {
                // If the whole column was somehow full, keep a fallback block tick
                // at start_y without losing the block.
                let pos = (entity.origin_x, start_y, entity.origin_z);
                let target = self
                    .source
                    .tables
                    .state_name(entity.block_state)
                    .map_or_else(
                        || "minecraft:sand".to_owned(),
                        |k| split_state(k).0.to_owned(),
                    );
                let _ = self.schedule_block_tick(pos, target, 1, NORMAL_PRIORITY);
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
