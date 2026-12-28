//! Server-authoritative Survival digging: block break time validation,
//! tool mining speed and tier harvest checks, Efficiency and Aqua Affinity
//! modifiers, Block Destroy Stage cracks for onlookers, tool durability wear
//! with Unbreaking, and item-break sound/particles.
//!
//! Why: the server must never blindly trust a client's `FinishedDigging`
//! claim; break times, drops, tool durability and visible cracks all belong to
//! server authority.
//!
//! Measured rules (official Java 26.3, docs/PROVENANCE.md):
//! - Per-tick progress is `speed / (hardness * divisor)` where `speed` comes
//!   from the held item's `minecraft:tool` rules (default `1.0`), plus
//!   `level^2 + 1` for `minecraft:efficiency` whenever `speed > 1.0`, divided
//!   by `5.0` when eyes are submerged in water without `minecraft:aqua_affinity`,
//!   and divided by `5.0` when not on the ground. `divisor` is `30.0` if the
//!   block can be harvested with the held item (either does not require a tool,
//!   or the tool's `minecraft:tool` rules mark `correct_for_drops: true`), and
//!   `100.0` otherwise.
//! - Blocks with `hardness < 0.0` are unbreakable in Survival (`delta = 0.0`).
//!   Blocks with `hardness == 0.0` or `delta >= 1.0` break immediately on
//!   `StartedDigging`.
//! - `FinishedDigging` is accepted when `delta * (elapsed_ticks + 1) >= 0.7`
//!   (allowing latency headroom matching official 26.3: measured on 60-tick
//!   `oak_log`, tick 41+1=42 -> `0.70` breaks, tick 38+1=39 -> `0.65` does not).
//!   After an earlier one the server digs on by itself and breaks the block when
//!   its time is over. The official server breaks it in the next tick, however
//!   hard it is; RustMC does not, since a changed client could break anything.
//! - Who cancels a dig and finishes it later breaks the block if the whole time
//!   is over.
//! - Starts and finishes out of reach, finishes of another block and another
//!   held item do not end a dig. A start on another block shows the client the
//!   first one again.
//! - While digging, `Block Destruction` (clientbound packet 5) broadcasts
//!   crack stage `floor(delta * (elapsed + 1) * 10)` (unclamped `0..=127`, or
//!   `255` to clear) to other players within 32 blocks whenever the stage
//!   changes.
//! - Breaking a block in Survival wears tool durability by `damage_per_block`
//!   from `minecraft:tool` (default `1`, `2` for swords; `0` on zero-hardness
//!   blocks except `minecraft:shears` which always wears `1`), reduced by
//!   `minecraft:unbreaking` (`1 / (level + 1)` chance per damage point). When
//!   `damage >= max_damage`, the item breaks and broadcasts `Entity Event` 47
//!   (main-hand item break sound + particles) to the actor and viewers.
//!
//! Done: full dig-time validation, tool speed & harvest gating, Block Destroy
//! Stage broadcast, tool durability wear with Unbreaking and break event,
//! Creative `can_destroy_blocks_in_creative` check, and all 1,280 blocks'
//! measured hardness and tool-requirement rules.
//!
//! Haste, conduit power and mining fatigue count.
//! TODO: `minecraft:block_break_speed` /
//! `minecraft:submerged_mining_speed` attribute overrides.
//!
//! Sources: official 26.3 item component reports (`minecraft:tool`,
//! `minecraft:max_damage`) and block tags (`mineable/*`, `incorrect_for_*_tool`,
//! `shears_*`, `sword_*`); minecraft.wiki `Breaking`, `Unbreaking`,
//! `Java Edition protocol/Packets` (`Block Destruction`, `Entity Event` 47);
//! and direct measurements on the official 26.3 server (docs/PROVENANCE.md).

mod hardness;

use std::sync::Arc;

use super::effects::{EffectKind, Effects};
use super::{Game, Player};
use crate::chunk_adapter::StateKind;
use crate::discovery_java::actions::{PlayerAction, PlayerActionStatus};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::{pack_block_position, put_varint};
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::items::ItemTable;
use crate::server::join::GameMode;
use crate::server::placement::{self, BlockPos};
use crate::server::world::view::chunk_of;
use crate::vanilla::feature::BlockTags;
use crate::world::inventory::{CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT, OFF_HAND_SLOT};

pub use hardness::{block_hardness, block_requires_tool};

/// Minimum progress fraction accepted on `FinishedDigging` to accommodate
/// client/network latency, matching official 26.3 (`0.7`).
pub const EARLY_FINISH_THRESHOLD: f32 = 0.7;

/// Divisor in `speed / (hardness * divisor)` when the tool can harvest drops.
const HARVEST_DIVISOR: f32 = 30.0;
/// Divisor when the block requires a tool the player is not holding.
const WRONG_TOOL_DIVISOR: f32 = 100.0;
/// Mining-speed penalty when airborne or when eyes are submerged without Aqua Affinity.
const ENVIRONMENT_PENALTY: f32 = 5.0;
/// Eye offset subtracted when checking water submersion (matching vanilla's
/// `eyeY - 0.11111111`).
const WATER_EYE_INSET: f64 = 0.111_111_11;
/// Maximum distance (blocks) at which other players receive Block Destroy Stage.
const DESTROY_STAGE_RANGE: f64 = 32.0;
/// World Events of a blow at a block. One of every four is also heard.
const EVENT_BLOCK_HIT: i32 = 2019;
const EVENT_BLOCK_HIT_HEARD: i32 = 2020;
const HEARD_EVERY: u64 = 4;
/// Destroy stage byte sent in `Block Destruction` to clear cracks (`-1` as i8).
const CLEAR_DESTROY_STAGE: u8 = 255;
/// The stage of a block that is through.
const STAGE_THROUGH: u8 = 10;
/// `Entity Event` status code for main-hand item break (sound + particles).
pub const ENTITY_EVENT_MAINHAND_BREAK: u8 = 47;
pub const ENTITY_EVENT_OFFHAND_BREAK: u8 = 48;
/// The same for what somebody wears.
const ENTITY_EVENT_HEAD_BREAK: u8 = 49;
const ENTITY_EVENT_CHEST_BREAK: u8 = 50;
const ENTITY_EVENT_LEGS_BREAK: u8 = 51;
const ENTITY_EVENT_FEET_BREAK: u8 = 52;

/// Active Survival digging progress for one player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveDig {
    pub pos: (i32, i32, i32),
    /// The side of the block that is hit.
    pub face: u8,
    pub start_tick: u64,
    pub last_stage: Option<u8>,
    /// Whether the player still digs. Who paused may finish the block nevertheless.
    pub is_on: bool,
}

/// Strips `[prop=val,...]` from a block-state key to obtain the base block id.
pub fn base_block_name(state_key: &str) -> &str {
    state_key
        .split_once('[')
        .map_or(state_key, |(base, _)| base)
}

/// Whether the half `key` of a door, bed or tall plant is the one that falls when the other,
/// which would drop the item, is gone.
fn leans_on_partner(key: &str) -> bool {
    key.contains("half=upper") || key.contains("part=foot")
}

/// Whether `held` can harvest drops from `block`.
pub fn can_harvest_block(
    block: &str,
    held: Option<&ItemStack>,
    items: &ItemTable,
    tags: &BlockTags,
) -> bool {
    if !block_requires_tool(block) {
        return true;
    }
    let Some(stack) = held else {
        return false;
    };
    items
        .tool(stack.item())
        .is_some_and(|tool| tool.is_correct_for_drops(block, tags))
}

/// What about a player changes how fast they dig, besides the tool.
pub struct Digger<'a> {
    pub on_ground: bool,
    pub eyes_in_water: bool,
    pub aqua_affinity: bool,
    pub effects: &'a Effects,
}

/// How much faster or slower effects make digging.
fn effect_speed(effects: &Effects) -> f32 {
    const FASTER_PER_LEVEL: f32 = 0.2;
    /// What each level of mining fatigue leaves of the speed.
    const FATIGUED: f32 = 0.3;
    // Of haste and conduit power only the stronger one counts.
    let haste = effects
        .level(EffectKind::Haste)
        .max(effects.level(EffectKind::ConduitPower));
    let fatigue = FATIGUED.powi(effects.level(EffectKind::MiningFatigue) as i32);
    (1.0 + FASTER_PER_LEVEL * haste as f32) * fatigue
}

/// Mining speed multiplier for `held` on `block` including Efficiency,
/// underwater submersion, and airborne penalties.
pub fn mining_speed(
    block: &str,
    held: Option<&ItemStack>,
    items: &ItemTable,
    tags: &BlockTags,
    digger: &Digger,
) -> f32 {
    let mut speed = held
        .and_then(|stack| items.tool(stack.item()))
        .map_or(1.0, |tool| tool.mining_speed(block, tags));
    if speed > 1.0
        && let Some(stack) = held
    {
        let efficiency = stack
            .components()
            .enchantments()
            .get("minecraft:efficiency")
            .copied()
            .unwrap_or(0);
        if efficiency > 0 {
            let lvl = f32::from(efficiency);
            speed += lvl * lvl + 1.0;
        }
    }
    speed *= effect_speed(digger.effects);
    if digger.eyes_in_water && !digger.aqua_affinity {
        speed /= ENVIRONMENT_PENALTY;
    }
    if !digger.on_ground {
        speed /= ENVIRONMENT_PENALTY;
    }
    speed
}

/// Per-tick destroy progress (`0.0` for unbreakable, `>= 1.0` for instant).
pub fn destroy_progress_per_tick(
    block: &str,
    held: Option<&ItemStack>,
    items: &ItemTable,
    tags: &BlockTags,
    digger: &Digger,
) -> f32 {
    let hardness = block_hardness(block);
    if hardness < 0.0 {
        return 0.0;
    }
    if hardness == 0.0 {
        return 1.0;
    }
    let speed = mining_speed(block, held, items, tags, digger);
    let divisor = if can_harvest_block(block, held, items, tags) {
        HARVEST_DIVISOR
    } else {
        WRONG_TOOL_DIVISOR
    };
    speed / (hardness * divisor)
}

/// Exact number of ticks a block takes to break (`0` for instant, `None` for
/// unbreakable) when `progress >= 1.0`.
#[cfg(test)]
pub fn expected_break_ticks(delta: f32) -> Option<u32> {
    if delta <= 0.0 {
        return None;
    }
    if delta >= 1.0 {
        return Some(0);
    }
    Some((1.0 / delta).ceil() as u32)
}

fn block_destruction_packet(entity_id: i32, (x, y, z): (i32, i32, i32), stage: u8) -> Packet {
    let mut body = Vec::with_capacity(14);
    put_varint(entity_id as u32, &mut body);
    body.extend(pack_block_position(x, y, z).to_be_bytes());
    body.push(stage);
    Packet {
        id: clientbound::BLOCK_DESTRUCTION,
        body,
    }
}

pub(super) fn entity_event_packet(entity_id: i32, status: u8) -> Packet {
    let mut body = Vec::with_capacity(5);
    body.extend(entity_id.to_be_bytes());
    body.push(status);
    Packet {
        id: clientbound::ENTITY_EVENT,
        body,
    }
}

pub(super) fn is_water_state(state_name: &str) -> bool {
    let (base, props) = match state_name.split_once('[') {
        Some((b, r)) => (b, r.trim_end_matches(']')),
        None => (state_name, ""),
    };
    base == "minecraft:water" || props.split(',').any(|p| p == "waterlogged=true")
}

impl Game {
    /// Whether the eyes of a player are under water.
    fn are_in_water(&self, [x, y, z]: [f64; 3]) -> bool {
        let eye_x = x.floor() as i32;
        let eye_y = (y - WATER_EYE_INSET).floor() as i32;
        let eye_z = z.floor() as i32;
        self.store
            .block(eye_x, eye_y, eye_z)
            .and_then(|id| self.source.tables.state_name(id))
            .is_some_and(is_water_state)
    }

    /// Whether the player wears a helmet with `minecraft:aqua_affinity`.
    fn player_has_aqua_affinity(&self, id: ConnectionId) -> bool {
        self.players
            .get(&id)
            .and_then(|p| p.inventory.get_slot(HEAD_SLOT))
            .and_then(|helm| {
                helm.components()
                    .enchantments()
                    .get("minecraft:aqua_affinity")
            })
            .is_some_and(|&lvl| lvl > 0)
    }

    /// Broadcasts `Block Destruction` (`stage` in `0..=9` or `255` to clear) to
    /// every other player within 32 blocks who has `pos`'s chunk.
    fn broadcast_destroy_stage(
        &self,
        actor: ConnectionId,
        actor_entity_id: i32,
        pos: (i32, i32, i32),
        stage: u8,
    ) {
        let chunk = chunk_of(f64::from(pos.0), f64::from(pos.2));
        let packet = Arc::new(block_destruction_packet(actor_entity_id, pos, stage));
        let range_sq = DESTROY_STAGE_RANGE * DESTROY_STAGE_RANGE;
        let bx = f64::from(pos.0) + 0.5;
        let by = f64::from(pos.1) + 0.5;
        let bz = f64::from(pos.2) + 0.5;
        for (&other_id, viewer) in &self.players {
            if other_id == actor || !viewer.view.has_sent(chunk) {
                continue;
            }
            let dx = viewer.position[0] - bx;
            let dy = viewer.position[1] - by;
            let dz = viewer.position[2] - bz;
            if dx * dx + dy * dy + dz * dz <= range_sq {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Ends the digs of a player, also one that the server was finishing.
    pub(super) fn cancel_dig(&mut self, id: ConnectionId) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let digs = [player.digging.take(), player.unfinished.take()];
        for dig in digs.into_iter().flatten() {
            self.clear_cracks(id, dig.pos);
        }
    }

    /// Lets a player rest from digging. The time still counts if they finish the block later.
    fn pause_dig(&mut self, id: ConnectionId) -> Option<BlockPos> {
        let dig = self.players.get_mut(&id)?.digging.as_mut();
        let dig = dig.filter(|dig| dig.is_on)?;
        dig.is_on = false;
        let pos = dig.pos;
        self.clear_cracks(id, pos);
        Some(pos)
    }

    /// Lets those near a player no longer see their cracks at `pos`.
    fn clear_cracks(&self, id: ConnectionId, pos: BlockPos) {
        if let Some(player) = self.players.get(&id) {
            self.broadcast_destroy_stage(id, player.entity_id, pos, CLEAR_DESTROY_STAGE);
        }
    }

    /// Shows and lets everybody near hear one more tick of blows at a block, the digger
    /// as well.
    pub(super) fn show_hit(&self, dig: &ActiveDig) {
        let ticks = self.tick.saturating_sub(dig.start_tick);
        let event = if ticks.is_multiple_of(HEARD_EVERY) {
            EVENT_BLOCK_HIT_HEARD
        } else {
            EVENT_BLOCK_HIT
        };
        self.broadcast_level_event(event, dig.pos, dig.face.into(), false);
    }

    /// The block at `pos` and its name, unless there is none or only air.
    fn block_to_dig(&self, pos: BlockPos) -> Option<(u32, String)> {
        let state = self.store.block(pos.0, pos.1, pos.2)?;
        let tables = &self.source.tables;
        let name = tables
            .state_name(state)
            .filter(|_| tables.kind(state) != Some(StateKind::Air))?;
        Some((state, base_block_name(name).to_owned()))
    }

    /// How much of the block `base` a player digs in a tick, as they stand now and with what
    /// they hold.
    fn dig_speed(&self, id: ConnectionId, base: &str) -> f32 {
        let Some(player) = self.players.get(&id) else {
            return 0.0;
        };
        let digger = Digger {
            on_ground: player.on_ground,
            eyes_in_water: self.are_in_water(player.eyes()),
            aqua_affinity: self.player_has_aqua_affinity(id),
            effects: &player.effects,
        };
        let held = player.inventory.held_item();
        destroy_progress_per_tick(base, held, &self.items, &self.block_tags, &digger)
    }

    /// How far a dig is that gets on by `speed` in each tick; at 1 the block is through.
    fn progress(&self, dig: &ActiveDig, speed: f32) -> f32 {
        let ticks = self.tick.saturating_sub(dig.start_tick).saturating_add(1);
        speed * ticks as f32
    }

    /// Moves every dig on by a tick: its blows, the cracks that others see, and blocks that a
    /// client finished too early.
    pub(super) fn tick_digging(&mut self) {
        let digging = |player: &Player| {
            player.digging.is_some_and(|dig| dig.is_on) || player.unfinished.is_some()
        };
        let diggers = self.players.iter().filter(|(_, player)| digging(player));
        let ids: Vec<ConnectionId> = diggers.map(|(id, _)| *id).collect();
        for id in ids {
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            let digs_here = matches!(player.game_mode, GameMode::Survival | GameMode::Creative);
            if !digs_here || player.health.dead {
                self.cancel_dig(id);
                continue;
            }
            // The official server decides reach on the Start and Finish
            // packets only; a player who drifts out of reach mid-dig keeps the
            // dig and its cracks.
            let (now, late) = (player.digging, player.unfinished);
            if let Some(dig) = late {
                self.finish_late(id, dig);
            }
            if let Some(dig) = now.filter(|dig| dig.is_on) {
                match self.block_to_dig(dig.pos) {
                    Some((_, base)) => {
                        self.show_hit(&dig);
                        let stage = self.show_cracks(id, &dig, self.dig_speed(id, &base));
                        if let Some(player) = self.players.get_mut(&id)
                            && let Some(dig) = &mut player.digging
                        {
                            dig.last_stage = stage;
                        }
                    }
                    None => {
                        self.pause_dig(id);
                    }
                }
            }
        }
    }

    /// Breaks a block that a client finished too early as soon as its time is over.
    fn finish_late(&mut self, id: ConnectionId, dig: ActiveDig) {
        let block = self.block_to_dig(dig.pos);
        let speed = block
            .as_ref()
            .map_or(0.0, |(_, base)| self.dig_speed(id, base));
        let is_through = self.progress(&dig, speed) >= 1.0;
        let next = match block {
            Some((state, base)) if is_through => {
                self.clear_cracks(id, dig.pos);
                self.complete_survival_break(id, dig.pos, state, &base);
                None
            }
            Some(_) => Some(ActiveDig {
                last_stage: self.show_cracks(id, &dig, speed),
                ..dig
            }),
            None => {
                self.clear_cracks(id, dig.pos);
                None
            }
        };
        if let Some(player) = self.players.get_mut(&id) {
            player.unfinished = next;
        }
    }

    /// Shows others how far a dig is, if that changed. Returns the stage that they see.
    fn show_cracks(&self, id: ConnectionId, dig: &ActiveDig, speed: f32) -> Option<u8> {
        if speed <= 0.0 {
            return dig.last_stage;
        }
        let stage = (self.progress(dig, speed) * 10.0) as i32;
        let stage = stage.clamp(0, 127) as u8;
        if dig.last_stage != Some(stage)
            && let Some(player) = self.players.get(&id)
        {
            self.broadcast_destroy_stage(id, player.entity_id, dig.pos, stage);
        }
        Some(stage)
    }

    /// Handles digging statuses of `Player Action` (Started / Stopped /
    /// Cancelled / Finished).
    pub(super) fn handle_dig_action(&mut self, id: ConnectionId, action: &PlayerAction) {
        let now = self.tick;
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.acknowledge(action.sequence);
        let mode = player.game_mode;
        match action.status {
            PlayerActionStatus::CancelledDigging => {
                let paused = self.pause_dig(id);
                if paused.is_some_and(|pos| pos != action.pos)
                    && self.player_reaches(id, action.pos)
                {
                    self.clear_cracks(id, action.pos);
                }
            }
            PlayerActionStatus::StartedDigging => {
                // A click too many in this tick, or out of reach, leaves the dig as it is.
                let counts = player.may_touch(now);
                if !counts || !self.player_reaches(id, action.pos) {
                    return;
                }
                match mode {
                    GameMode::Survival => self.start_dig(id, action),
                    GameMode::Creative => self.break_in_creative(id, action.pos),
                    GameMode::Adventure | GameMode::Spectator => {
                        self.send_blocks(id, [action.pos]);
                    }
                }
            }
            PlayerActionStatus::FinishedDigging => {
                let digs = player.digging.is_some_and(|dig| dig.pos == action.pos);
                let may_dig = matches!(mode, GameMode::Survival | GameMode::Creative);
                if digs && may_dig && self.player_reaches(id, action.pos) {
                    self.finish_dig(id);
                }
            }
            _ => {}
        }
    }

    /// Lets a player in Creative mode break a block, unless what they hold does not.
    fn break_in_creative(&mut self, id: ConnectionId, pos: BlockPos) {
        let held = self
            .players
            .get(&id)
            .and_then(|player| player.inventory.held_item());
        let tool = held.and_then(|stack| self.items.tool(stack.item()));
        let block = self.block_to_dig(pos);
        let Some((state, _)) =
            block.filter(|_| tool.is_none_or(|tool| tool.can_destroy_blocks_in_creative))
        else {
            self.send_blocks(id, [pos]);
            return;
        };
        let partner = self.break_partner_of(pos, state);
        self.before_supports_fall(|game| {
            if game.break_for(id, pos) {
                game.show_mined(id, (pos, state), partner, true);
                game.after_break(pos, state, partner, None);
            }
        });
    }

    /// Begins to dig a block, or breaks it if one blow is enough.
    fn start_dig(&mut self, id: ConnectionId, action: &PlayerAction) {
        let pos = action.pos;
        self.hit_block(pos);
        let left = self.players.get_mut(&id).and_then(|p| p.digging.take());
        let left = left.filter(|dig| dig.is_on);
        if let Some(left) = left {
            self.send_blocks(id, [left.pos]);
        }
        let block = self.block_to_dig(pos);
        let speed = block
            .as_ref()
            .map_or(0.0, |(_, base)| self.dig_speed(id, base));
        let at_once = speed >= 1.0;
        if let Some(left) = left.filter(|_| at_once || block.is_none()) {
            self.clear_cracks(id, left.pos);
        }
        let Some((state, base)) = block else {
            // Others see the cracks of a block that is through, and then none.
            if let Some(player) = self.players.get(&id) {
                self.broadcast_destroy_stage(id, player.entity_id, pos, STAGE_THROUGH);
            }
            self.clear_cracks(id, pos);
            return;
        };
        if at_once {
            self.complete_survival_break(id, pos, state, &base);
            return;
        }
        let mut dig = ActiveDig {
            pos,
            face: action.face,
            start_tick: self.tick,
            last_stage: None,
            is_on: true,
        };
        dig.last_stage = self.show_cracks(id, &dig, speed);
        if let Some(player) = self.players.get_mut(&id) {
            player.digging = Some(dig);
        }
    }

    /// Breaks the block that a player says to be through. If it is too early for that, the
    /// server goes on by itself for the rest of the time.
    fn finish_dig(&mut self, id: ConnectionId) {
        let Some(dig) = self.players.get_mut(&id).and_then(|p| p.digging.take()) else {
            return;
        };
        let block = self.block_to_dig(dig.pos);
        let speed = block
            .as_ref()
            .map_or(0.0, |(_, base)| self.dig_speed(id, base));
        let is_through = self.progress(&dig, speed) >= EARLY_FINISH_THRESHOLD;
        if let Some((state, base)) = block.filter(|_| speed > 0.0) {
            if is_through {
                self.clear_cracks(id, dig.pos);
                self.complete_survival_break(id, dig.pos, state, &base);
                return;
            }
            // One at a time: who finishes two too early gets the first.
            if let Some(player) = self.players.get_mut(&id)
                && player.unfinished.is_none()
            {
                player.unfinished = Some(dig);
                return;
            }
        }
        self.clear_cracks(id, dig.pos);
    }

    fn complete_survival_break(
        &mut self,
        id: ConnectionId,
        pos: BlockPos,
        old_state: u32,
        base_block: &str,
    ) {
        // Who changed to Creative mode meanwhile gets no drops and wears nothing.
        let player = self.players.get(&id);
        if player.is_some_and(|player| player.game_mode == GameMode::Creative) {
            self.break_in_creative(id, pos);
            return;
        }
        let harvest = self
            .players
            .get(&id)
            .map(|p| {
                can_harvest_block(
                    base_block,
                    p.inventory.held_item(),
                    &self.items,
                    &self.block_tags,
                )
            })
            .unwrap_or(false);
        let partner = self.break_partner_of(pos, old_state);
        let mut broken = false;
        self.before_supports_fall(|game| {
            broken = game.break_for(id, pos);
            if broken {
                game.show_mined(id, (pos, old_state), partner, false);
                game.after_break(pos, old_state, partner, harvest.then_some(id));
            }
        });
        if !broken {
            return;
        }
        self.wear_held_tool(id, base_block);
        self.add_break_exhaustion(id);
    }

    /// Shows how a player mined a block, and how its other half goes with it. The client of
    /// that player shows only the mined one by itself.
    fn show_mined(
        &self,
        by: ConnectionId,
        mined: (BlockPos, u32),
        partner: Option<(BlockPos, u32)>,
        in_creative: bool,
    ) {
        self.show_breaking(mined, Some(by));
        let Some(other) = partner else {
            return;
        };
        // In Creative the half that would drop the item is taken away first, and then the
        // mined one breaks for want of it.
        let key = self.source.tables.state_name(mined.1);
        if in_creative && key.is_some_and(leans_on_partner) {
            self.show_breaking(other, Some(by));
            self.show_breaking(mined, None);
        } else {
            self.show_breaking(other, None);
        }
    }

    /// The other half of a two-block structure (door, bed, tall plant) at
    /// `pos`, which breaks together with it.
    pub(super) fn break_partner_of(
        &self,
        pos: (i32, i32, i32),
        state: u32,
    ) -> Option<((i32, i32, i32), u32)> {
        placement::break_partner(pos, state, &self.source.tables, |p| {
            self.store.block(p.0, p.1, p.2)
        })
    }

    /// After the block at `pos` broke: closes windows open on it, drops its
    /// loot (from the half that carries it) for `looter`, and clears the
    /// partner half.
    pub(super) fn after_break(
        &mut self,
        pos: (i32, i32, i32),
        state: u32,
        partner: Option<((i32, i32, i32), u32)>,
        looter: Option<ConnectionId>,
    ) {
        self.on_block_broken_window(pos, state);
        self.hiss_if_fire(pos, state);
        if let Some(id) = looter {
            let (loot_pos, loot_state) =
                placement::loot_source(pos, state, partner, &self.source.tables);
            self.drop_block_loot(id, loot_pos, loot_state);
        }
        if let Some((partner_pos, _)) = partner {
            let clear = placement::clear_state_for(partner_pos, &self.source.tables, |p| {
                self.store.block(p.0, p.1, p.2)
            });
            self.set_block(partner_pos, clear);
        }
    }

    /// Applies tool durability wear after breaking `base_block` in Survival,
    /// honouring `damage_per_block`, `minecraft:unbreaking`, and broadcasting
    /// `Entity Event` 47 (item break sound + particles) when durability runs out.
    fn wear_held_tool(&mut self, id: ConnectionId, base_block: &str) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let slot = player.inventory.held_slot();
        let Some(stack) = player.inventory.held_item() else {
            return;
        };
        let cost = if stack.item() == "minecraft:shears" {
            1
        } else if block_hardness(base_block) <= 0.0 {
            0
        } else {
            let tool = self.items.tool(stack.item());
            tool.map_or(0, |tool| tool.damage_per_block)
        };
        self.wear_item(id, slot, cost);
    }

    /// Wears the item in a hand or on the body down by `cost`, less by chance with Unbreaking. One
    /// that is worn out breaks, which everybody sees. Returns whether it broke.
    pub(super) fn wear_item(&mut self, id: ConnectionId, slot: u8, cost: u32) -> bool {
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        let Some(mut stack) = player.inventory.get_slot(slot).cloned() else {
            return false;
        };
        let Some(max_damage) = self.items.max_damage(stack.item()) else {
            return false;
        };
        let enchantments = stack.components().enchantments();
        let unbreaking = enchantments.get("minecraft:unbreaking").copied();
        let chances = u32::from(unbreaking.unwrap_or(0)) + 1;
        let wears = |_: &u32| chances == 1 || self.random.next_int_bounded(chances) == 0;
        let applied = (0..cost).filter(wears).count() as u32;
        if applied == 0 {
            return false;
        }
        let worn_before = stack.components().damage().unwrap_or(0);
        let damage = worn_before.saturating_add(applied);
        let broken = damage >= max_damage;
        let before = player.slots();
        let worn = (!broken).then(|| {
            stack.components_mut().set_damage(Some(damage));
            stack
        });
        // The slot was just read, so it is there.
        let _ = player.inventory.set_slot(slot, worn);
        player.sync_changed_slots(&before, &self.ids, &self.dynamic_ids);
        if !broken {
            return false;
        }
        let entity_id = player.entity_id;
        let status = match slot {
            OFF_HAND_SLOT => ENTITY_EVENT_OFFHAND_BREAK,
            HEAD_SLOT => ENTITY_EVENT_HEAD_BREAK,
            CHEST_SLOT => ENTITY_EVENT_CHEST_BREAK,
            LEGS_SLOT => ENTITY_EVENT_LEGS_BREAK,
            FEET_SLOT => ENTITY_EVENT_FEET_BREAK,
            _ => ENTITY_EVENT_MAINHAND_BREAK,
        };
        let event = Arc::new(entity_event_packet(entity_id, status));
        for (&viewer_id, viewer) in &self.players {
            if viewer_id == id || viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&event)));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
