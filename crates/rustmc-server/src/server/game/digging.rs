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
//!   `oak_log`, tick 41+1=42 -> `0.70` breaks, tick 38+1=39 -> `0.65` refused).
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
//! `minecraft:submerged_mining_speed` attribute overrides,
//! `minecraft:dragon_egg` Survival left-click teleport, and delayed-destroy
//! queuing when `FinishedDigging` arrives below `0.7`.
//!
//! Sources: official 26.3 item component reports (`minecraft:tool`,
//! `minecraft:max_damage`) and block tags (`mineable/*`, `incorrect_for_*_tool`,
//! `shears_*`, `sword_*`); minecraft.wiki `Breaking`, `Unbreaking`,
//! `Java Edition protocol/Packets` (`Block Destruction`, `Entity Event` 47);
//! and direct measurements on the official 26.3 server (docs/PROVENANCE.md).

mod hardness;

use std::sync::Arc;

use super::Game;
use super::effects::{EffectKind, Effects};
use super::reach::eye_height;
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

/// What one tick of digging needs to know about a digging player.
struct DigTick {
    id: ConnectionId,
    entity_id: i32,
    dig: ActiveDig,
    position: [f64; 3],
    sneaking: bool,
    on_ground: bool,
    mode: GameMode,
}

impl Game {
    /// Whether the player's eyes are currently submerged in water.
    fn player_eyes_in_water(&self, position: [f64; 3], sneaking: bool) -> bool {
        let eye_x = position[0].floor() as i32;
        let eye_y = (position[1] + eye_height(sneaking) - WATER_EYE_INSET).floor() as i32;
        let eye_z = position[2].floor() as i32;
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

    /// Clears a player's active dig and tells nearby onlookers to remove cracks.
    pub(super) fn cancel_dig(&mut self, id: ConnectionId) {
        let cleared = self
            .players
            .get_mut(&id)
            .and_then(|player| player.digging.take().map(|dig| (player.entity_id, dig.pos)));
        if let Some((entity_id, pos)) = cleared {
            self.broadcast_destroy_stage(id, entity_id, pos, CLEAR_DESTROY_STAGE);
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

    /// Advances active Survival digs every game tick to keep onlookers' block
    /// cracks (`Block Destruction`) in sync with official 26.3.
    pub(super) fn tick_digging(&mut self) {
        let active: Vec<DigTick> = self
            .players
            .iter()
            .filter_map(|(&id, p)| {
                Some(DigTick {
                    id,
                    entity_id: p.entity_id,
                    dig: p.digging?,
                    position: p.position,
                    sneaking: p.sneaking,
                    on_ground: p.on_ground,
                    mode: p.game_mode,
                })
            })
            .collect();

        for DigTick {
            id,
            entity_id,
            dig,
            position,
            sneaking,
            on_ground,
            mode,
        } in active
        {
            if mode != GameMode::Survival {
                self.cancel_dig(id);
                continue;
            }
            // The official server decides reach on the Start and Finish
            // packets only; a player who drifts out of reach mid-dig keeps the
            // dig and its cracks.
            let Some(state_id) = self.store.block(dig.pos.0, dig.pos.1, dig.pos.2) else {
                self.cancel_dig(id);
                continue;
            };
            if self.source.tables.kind(state_id) == Some(StateKind::Air) {
                self.cancel_dig(id);
                continue;
            }
            let Some(state_name) = self.source.tables.state_name(state_id) else {
                self.cancel_dig(id);
                continue;
            };
            let base = base_block_name(state_name);
            let eyes_in_water = self.player_eyes_in_water(position, sneaking);
            let aqua_affinity = self.player_has_aqua_affinity(id);
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            self.show_hit(&dig);
            let held = player.inventory.held_item();
            let delta = destroy_progress_per_tick(
                base,
                held,
                &self.items,
                &self.block_tags,
                &Digger {
                    on_ground,
                    eyes_in_water,
                    aqua_affinity,
                    effects: &player.effects,
                },
            );
            if delta <= 0.0 {
                continue;
            }
            let elapsed = self.tick.saturating_sub(dig.start_tick).saturating_add(1) as f32;
            let raw_stage = (delta * elapsed * 10.0) as i32;
            let stage = raw_stage.clamp(0, 127) as u8;
            if dig.last_stage != Some(stage) {
                if let Some(player) = self.players.get_mut(&id)
                    && let Some(active_dig) = &mut player.digging
                {
                    active_dig.last_stage = Some(stage);
                }
                self.broadcast_destroy_stage(id, entity_id, dig.pos, stage);
            }
        }
    }

    /// Handles digging statuses of `Player Action` (Started / Stopped /
    /// Cancelled / Finished).
    pub(super) fn handle_dig_action(&mut self, id: ConnectionId, action: &PlayerAction) {
        let Some((mode, position, sneaking, on_ground, entity_id)) =
            self.players.get(&id).map(|p| {
                (
                    p.game_mode,
                    p.position,
                    p.sneaking,
                    p.on_ground,
                    p.entity_id,
                )
            })
        else {
            return;
        };

        match action.status {
            PlayerActionStatus::StoppedDigging | PlayerActionStatus::CancelledDigging => {
                self.cancel_dig(id);
                if let Some(player) = self.players.get(&id) {
                    player.acknowledge(action.sequence);
                }
            }
            PlayerActionStatus::StartedDigging => {
                self.cancel_dig(id);
                let now = self.tick;
                let player = self.players.get_mut(&id);
                let counts = player.is_some_and(|player| player.may_touch(now));
                let in_reach = counts && self.player_reaches(id, action.pos);
                if in_reach && mode == GameMode::Survival {
                    self.hit_block(action.pos);
                }
                let current = self.store.block(action.pos.0, action.pos.1, action.pos.2);
                let non_air =
                    current.is_some_and(|st| self.source.tables.kind(st) != Some(StateKind::Air));

                if mode == GameMode::Creative {
                    let tool_allows_creative = self
                        .players
                        .get(&id)
                        .and_then(|p| p.inventory.held_item())
                        .and_then(|s| self.items.tool(s.item()))
                        .is_none_or(|t| t.can_destroy_blocks_in_creative);
                    let air = self.source.tables.air_state();
                    let allowed = in_reach && non_air && tool_allows_creative;
                    let partner = allowed
                        .then_some(current)
                        .flatten()
                        .and_then(|state| self.break_partner_of(action.pos, state));
                    self.before_supports_fall(|game| {
                        let change = allowed.then_some(air);
                        let broken = game.resolve(id, action.pos, change, action.sequence);
                        if broken && let Some(state) = current {
                            game.show_mined(id, (action.pos, state), partner, true);
                            game.after_break(action.pos, state, partner, None);
                        }
                    });
                    return;
                }

                if mode != GameMode::Survival || !in_reach || !non_air {
                    if let Some(player) = self.players.get(&id) {
                        player.acknowledge(action.sequence);
                    }
                    return;
                }

                let Some(state_id) = current else {
                    return;
                };
                let Some(base) = self
                    .source
                    .tables
                    .state_name(state_id)
                    .map(|k| base_block_name(k).to_owned())
                else {
                    return;
                };
                let eyes_in_water = self.player_eyes_in_water(position, sneaking);
                let aqua_affinity = self.player_has_aqua_affinity(id);
                let Some(player) = self.players.get(&id) else {
                    return;
                };
                let held = player.inventory.held_item();
                let delta = destroy_progress_per_tick(
                    &base,
                    held,
                    &self.items,
                    &self.block_tags,
                    &Digger {
                        on_ground,
                        eyes_in_water,
                        aqua_affinity,
                        effects: &player.effects,
                    },
                );
                if delta >= 1.0 {
                    // Instant break (hardness == 0.0 or delta >= 1.0).
                    self.complete_survival_break(id, action.pos, state_id, &base, action.sequence);
                    return;
                }
                let initial_stage = if delta > 0.0 {
                    Some(((delta * 10.0) as i32).clamp(0, 127) as u8)
                } else {
                    None
                };
                if let Some(player) = self.players.get_mut(&id) {
                    player.digging = Some(ActiveDig {
                        pos: action.pos,
                        face: action.face,
                        start_tick: self.tick,
                        last_stage: initial_stage,
                    });
                    player.acknowledge(action.sequence);
                }
                if let Some(stage) = initial_stage {
                    self.broadcast_destroy_stage(id, entity_id, action.pos, stage);
                }
            }
            PlayerActionStatus::FinishedDigging => {
                let dig = self.players.get_mut(&id).and_then(|p| p.digging.take());
                if let Some(prev) = dig {
                    self.broadcast_destroy_stage(id, entity_id, prev.pos, CLEAR_DESTROY_STAGE);
                }
                if mode != GameMode::Survival {
                    if let Some(player) = self.players.get(&id) {
                        player.acknowledge(action.sequence);
                    }
                    return;
                }
                let current = self.store.block(action.pos.0, action.pos.1, action.pos.2);
                let non_air =
                    current.is_some_and(|st| self.source.tables.kind(st) != Some(StateKind::Air));
                let in_reach = self.player_reaches(id, action.pos);
                let Some(state_id) = current.filter(|_| in_reach && non_air) else {
                    let _ = self.resolve(id, action.pos, None, action.sequence);
                    return;
                };
                let Some(base) = self
                    .source
                    .tables
                    .state_name(state_id)
                    .map(|k| base_block_name(k).to_owned())
                else {
                    let _ = self.resolve(id, action.pos, None, action.sequence);
                    return;
                };
                let eyes_in_water = self.player_eyes_in_water(position, sneaking);
                let aqua_affinity = self.player_has_aqua_affinity(id);
                let Some(player) = self.players.get(&id) else {
                    return;
                };
                let held = player.inventory.held_item();
                let delta = destroy_progress_per_tick(
                    &base,
                    held,
                    &self.items,
                    &self.block_tags,
                    &Digger {
                        on_ground,
                        eyes_in_water,
                        aqua_affinity,
                        effects: &player.effects,
                    },
                );
                let progress = match dig {
                    Some(active) if active.pos == action.pos => {
                        let elapsed = self
                            .tick
                            .saturating_sub(active.start_tick)
                            .saturating_add(1) as f32;
                        delta * elapsed
                    }
                    _ => delta,
                };
                if delta > 0.0 && progress >= EARLY_FINISH_THRESHOLD {
                    self.complete_survival_break(id, action.pos, state_id, &base, action.sequence);
                } else {
                    // Too early or unbreakable: refuse and restore the block on the client.
                    let _ = self.resolve(id, action.pos, None, action.sequence);
                }
            }
            _ => {}
        }
    }

    fn complete_survival_break(
        &mut self,
        id: ConnectionId,
        pos: (i32, i32, i32),
        old_state: u32,
        base_block: &str,
        sequence: u32,
    ) {
        let air = self.source.tables.air_state();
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
            broken = game.resolve(id, pos, Some(air), sequence);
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
