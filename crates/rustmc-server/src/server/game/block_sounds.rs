//! What blocks sound like: under feet, when somebody puts one down, and when a body
//! falls on them.
//!
//! Why: a client plays only the sounds of its own player. Without these nobody hears
//! others walk, build or fall, and creepers come up without a sound.
//! Done: steps of players and creepers, also on carpets and snow that lie on another
//! block, in water and on what they climb; placed blocks; landings, with their dust.
//! TODO: monsters and animals on ladders.
//!
//! Sources: every block placed, and 390 walked on, on the official 26.3 server
//! (docs/provenance/block-sounds.md). `block_sounds.txt` is the table.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::combat::SoundSource;
use super::digging::base_block_name;
use super::harm::short;
use super::mobs::STEP_VOLUME;
use super::particles::{Puff, particles_packet};
use super::use_block::block_centre;
use super::{Game, GameMode};
use crate::java_wire::put_varint;
use crate::server::connection::ConnectionId;

const TABLE: &str = include_str!("block_sounds.txt");

/// How far below its feet the block that a body stands on is looked for.
const BELOW_FEET: f64 = 0.2;
/// The block that has a sound of its own for being placed, which even the client of who
/// places it does not know, and one for being placed in water. Others are told of a sound
/// without a name as well.
const DRIED_GHAST: &str = "dried_ghast";
const PLACED_IN_WATER: &str = "minecraft:block.dried_ghast.place_in_water";
const SILENCE: &str = "minecraft:intentionally_empty";
/// The step on a block that lies under a carpet or snow.
const MUFFLED_VOLUME: f32 = 0.05;
const MUFFLED_PITCH: f32 = 0.8;
const PLACED_PITCH: f32 = 0.8;
const FALL_VOLUME: f32 = 0.5;
const FALL_PITCH: f32 = 0.75;
/// Falls that take more than this sound worse.
const BIG_FALL: f32 = 4.0;
/// How much dust a landing raises: so much, and more for each block of the fall that is
/// not safe.
const LEAST_DUST: f64 = 30.0;
const DUST_PER_BLOCK: f64 = 10.0;
const MOST_DUST: f64 = 375.0;
const DUST_SPEED: f32 = 0.15;

/// Blocks at the feet that are heard instead of the one below, and those that are heard
/// together with it.
const HEARD_INSIDE: &str = "minecraft:inside_step_sound_blocks";
const HEARD_WITH_GROUND: &str = "minecraft:combination_step_sound_blocks";

/// What one block sounds like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct BlockSound {
    name: &'static str,
    volume: f32,
    pitch: f32,
}

impl BlockSound {
    /// The sounds of the block `state`, given by its full name.
    pub fn of(state: &str) -> Option<Self> {
        static LISTED: OnceLock<HashMap<&'static str, BlockSound>> = OnceLock::new();
        let listed = LISTED.get_or_init(|| {
            let lines = TABLE.lines().filter(|line| !line.starts_with('#'));
            lines.filter_map(Self::read).flatten().collect()
        });
        let name = base_block_name(state);
        listed
            .get(name.strip_prefix("minecraft:").unwrap_or(name))
            .copied()
    }

    /// The blocks of one line of the table, each with its sound.
    fn read(line: &'static str) -> Option<impl Iterator<Item = (&'static str, Self)>> {
        let mut words = line.split_whitespace();
        let sound = Self {
            name: words.next()?,
            volume: words.next()?.parse().ok()?,
            pitch: words.next()?.parse().ok()?,
        };
        Some(words.map(move |block| (block, sound)))
    }

    /// The sound `what`; `None` for blocks that are only heard when they are placed.
    fn called(self, what: &str) -> Option<String> {
        (!self.name.starts_with("item.")).then(|| format!("minecraft:{}.{what}", self.name))
    }

    /// The sound of putting it down, with its volume and pitch.
    fn placed(self) -> (String, [f32; 2]) {
        let whole = || format!("minecraft:{}", self.name);
        let sound = self.called("place").unwrap_or_else(whole);
        (
            sound,
            [f32::midpoint(self.volume, 1.0), self.pitch * PLACED_PITCH],
        )
    }
}

/// Who falls, which decides what a landing sounds like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Faller {
    /// A player, whose own client plays the sounds.
    Player(ConnectionId),
    Monster,
    /// A slime, which is a monster but sounds like an animal.
    Slime,
    Animal,
    Item,
    Arrow,
}

impl Faller {
    pub(super) fn source(self) -> SoundSource {
        match self {
            Self::Player(_) => SoundSource::Players,
            Self::Monster | Self::Slime => SoundSource::Hostile,
            Self::Animal | Self::Arrow => SoundSource::Neutral,
            Self::Item => SoundSource::Ambient,
        }
    }

    /// The player among them, who hears it from their own client.
    pub(super) fn player(self) -> Option<ConnectionId> {
        match self {
            Self::Player(id) => Some(id),
            _ => None,
        }
    }

    fn sound(self, damage: f32) -> &'static str {
        let is_big = damage > BIG_FALL;
        match self {
            Self::Player(_) if is_big => "minecraft:entity.player.big_fall",
            Self::Player(_) => "minecraft:entity.player.small_fall",
            Self::Monster if is_big => "minecraft:entity.hostile.big_fall",
            Self::Monster => "minecraft:entity.hostile.small_fall",
            Self::Slime | Self::Animal | Self::Item | Self::Arrow if is_big => {
                "minecraft:entity.generic.big_fall"
            }
            Self::Slime | Self::Animal | Self::Item | Self::Arrow => {
                "minecraft:entity.generic.small_fall"
            }
        }
    }
}

/// How many particles a fall raises that went `fallen` blocks before its last tick, for
/// somebody who can fall `safe` ones; `None` if it was no deep one.
fn dust(fallen: f64, safe: f64) -> Option<i32> {
    let deep = (fallen - safe).ceil();
    (deep > 0.0).then(|| (LEAST_DUST + DUST_PER_BLOCK * deep).min(MOST_DUST) as i32)
}

/// The block below somebody whose feet are at `at`.
fn under_feet([x, y, z]: [f64; 3]) -> [i32; 3] {
    [x, y - BELOW_FEET, z].map(|part| part.floor() as i32)
}

impl Game {
    /// Lets others hear one step of a body at `at`; `but` is the player who took it.
    pub(super) fn play_block_step(
        &mut self,
        at: [f64; 3],
        source: SoundSource,
        but: Option<ConnectionId>,
    ) {
        let [x, below, z] = under_feet(at);
        let above = self.state_name_at((x, below + 1, z));
        let lies = |tag| {
            above.is_some_and(|state| {
                let name = base_block_name(state);
                self.block_tags.contains(tag, name)
            })
        };
        let ground = self.state_name_at((x, below, z)).and_then(BlockSound::of);
        let covers = above.and_then(BlockSound::of);
        let loud = [STEP_VOLUME, 1.0];
        let heard = if lies(HEARD_INSIDE) {
            [covers.zip(Some(loud)), None]
        } else if lies(HEARD_WITH_GROUND) {
            let muffled = [MUFFLED_VOLUME, MUFFLED_PITCH];
            [covers.zip(Some(loud)), ground.zip(Some(muffled))]
        } else {
            [ground.zip(Some(loud)), None]
        };
        for (block, [volume, pitch]) in heard.into_iter().flatten() {
            if let Some(sound) = block.called("step") {
                let how = [volume * block.volume, pitch * block.pitch];
                self.play_sound_to_others(source, at, &sound, how, but);
            }
        }
    }

    /// Lets others hear a player walk `from` one place to where they are now.
    pub(super) fn step_of_player(&mut self, id: ConnectionId, from: [f64; 3]) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let climbs = self.climbed_at(player.position).is_some();
        let to = player.position;
        let up = if climbs { to[1] - from[1] } else { 0.0 };
        self.stride_of_player(
            id,
            (to[0] - from[0]).hypot(to[2] - from[2]).hypot(up),
            climbs,
        );
    }

    /// Lets others hear a player after a way of `by` blocks, if that ends a step or a
    /// stroke. Who sneaks makes no sound on the ground, but in water and on ladders.
    pub(super) fn stride_of_player(&mut self, id: ConnectionId, by: f64, climbs: bool) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let (at, on_ground, swims) = (player.position, player.on_ground, player.sway.is_wet);
        let is_silent = player.game_mode == GameMode::Spectator || player.sneaking && on_ground;
        if player.flying || !player.feet.steps(by, on_ground || swims || climbs) || is_silent {
            return;
        }
        if swims {
            let speed = player.sway.velocity;
            self.play_stroke(Faller::Player(id), at, speed);
            self.play_wet_step(id, at);
        } else if on_ground {
            self.play_block_step(at, SoundSource::Players, Some(id));
        } else {
            self.play_climb(id, at);
        }
    }

    /// Lets others hear the ground under a player who wades.
    fn play_wet_step(&mut self, id: ConnectionId, at: [f64; 3]) {
        let [x, y, z] = under_feet(at);
        let ground = self.state_name_at((x, y, z)).and_then(BlockSound::of);
        self.play_step_on(ground, [MUFFLED_VOLUME, MUFFLED_PITCH], (id, at));
    }

    /// Lets others hear what a player climbs, which is around their feet.
    fn play_climb(&mut self, id: ConnectionId, at: [f64; 3]) {
        let [x, y, z] = at.map(|part| part.floor() as i32);
        let climbed = self.state_name_at((x, y, z)).and_then(BlockSound::of);
        self.play_step_on(climbed, [STEP_VOLUME, 1.0], (id, at));
    }

    fn play_step_on(
        &mut self,
        block: Option<BlockSound>,
        [volume, pitch]: [f32; 2],
        (id, at): (ConnectionId, [f64; 3]),
    ) {
        if let Some(block) = block
            && let Some(sound) = block.called("step")
        {
            let how = [volume * block.volume, pitch * block.pitch];
            self.play_sound_to_others(SoundSource::Players, at, &sound, how, Some(id));
        }
    }

    /// Lets others hear the block `state` that the player `by` put at `pos`.
    pub(super) fn play_placed(&mut self, pos: (i32, i32, i32), state: u32, by: ConnectionId) {
        let Some(name) = self.source.tables.state_name(state) else {
            return;
        };
        let is_wet = name.contains("waterlogged=true");
        if let Some(block) = BlockSound::of(name) {
            let (mut sound, how) = block.placed();
            if short(name) == DRIED_GHAST {
                let own = if is_wet { PLACED_IN_WATER } else { &sound };
                let loud = [block.volume, block.pitch];
                self.play_sound_to_others(SoundSource::Blocks, block_centre(pos), own, loud, None);
                SILENCE.clone_into(&mut sound);
            }
            self.play_sound_to_others(
                SoundSource::Blocks,
                block_centre(pos),
                &sound,
                how,
                Some(by),
            );
        }
    }

    /// Shows the dust of a landing at `at`, after a fall of `fallen` blocks before its last
    /// tick, for one who can fall `safe` ones.
    pub(super) fn raise_dust(&self, at: [f64; 3], fallen: f64, safe: f64) {
        let Some(count) = dust(fallen, safe) else {
            return;
        };
        let [x, below, z] = under_feet(at);
        let Some(state) = self.store.block(x, below, z) else {
            return;
        };
        let is_air = |name| {
            self.block_tags
                .contains("minecraft:air", base_block_name(name))
        };
        if self.source.tables.state_name(state).is_none_or(is_air) {
            return;
        }
        if let Some(kind) = self.ids.particle_type_id("minecraft:block") {
            let mut what = Vec::new();
            put_varint(kind, &mut what);
            put_varint(state, &mut what);
            let puff = Puff {
                at,
                spread: [0.0; 3],
                speed: [DUST_SPEED; 3],
                count,
            };
            self.show_particles(particles_packet(&what, &puff), at);
        }
    }

    /// Lets others hear somebody land at `at` and lose `damage`.
    pub(super) fn play_landing(&mut self, who: Faller, at: [f64; 3], damage: f32) {
        let but = who.player();
        let source = who.source();
        self.play_sound_to_others(source, at, who.sound(damage), [1.0; 2], but);
        let [x, below, z] = under_feet(at);
        let block = self.state_name_at((x, below, z)).and_then(BlockSound::of);
        if let Some(block) = block
            && let Some(sound) = block.called("fall")
        {
            let how = [block.volume * FALL_VOLUME, block.pitch * FALL_PITCH];
            self.play_sound_to_others(source, at, &sound, how, but);
        }
    }
}

#[cfg(test)]
mod tests;
