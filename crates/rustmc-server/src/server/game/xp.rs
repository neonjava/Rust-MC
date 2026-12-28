//! Experience orbs (`minecraft:experience_orb`) and player experience leveling.
//!
//! Why: breeding animals, killing mobs, and dying all leave experience orbs that
//! fly to a player, fill the bar, raise the level, and are kept in `player.dat`.
//! Done: the points of each level; what a player loses by dying; orbs that split,
//! merge, fall, bounce, slide, float in water, go with a stream, hop off lava, follow
//! the player who came near first, burn, and are taken one after the other with the
//! level-up sound; the packets that show them; despawn after five minutes; orbs in the
//! saved world.
//! TODO: `/experience`, spending levels.
//!
//! Sources: tracks of orbs on the official 26.3 server at eight distances from a
//! player, falling from six heights, thrown, in water, beside a wall and in heaps
//! (docs/provenance/hunger-and-experience.md); minecraft.wiki `Experience`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::Game;
use super::combat::{SoundSource, entity_motion_packet};
use super::drops::scorch::{Flames, Way};
use super::drops::{DRAG, glide, in_pickup_box};
use super::entity_files::{ChunkPos, Kept};
use super::fluids::FluidKind;
use super::health::is_in_void;
use super::movement::room::Blocks;
use super::stride::ground::PLAIN_SLIPS;
use super::stride::{Legs, Wet};
use super::tracking::LYING;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::{
    EntitySpawnFields, METADATA_TERMINATOR, RemoveEntitiesPacket, SpawnEntityPacket,
};
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::storage::entities::Placed;
use crate::storage::nbt::Tag;
use crate::storage::orbs::{SavedOrb, new_orb_tags};
use crate::storage::players::PlayerData;

/// Registry name of the experience orb entity type.
pub const XP_ORB_ENTITY_TYPE: &str = "minecraft:experience_orb";

/// Entity metadata index & serializer for `ExperienceOrb.DATA_VALUE` (verified live on 26.3).
const META_ORB_VALUE: u8 = 8;
const META_TYPE_VARINT: u32 = 1;
/// Entity Position Sync path type (0 = Linear).
const PATH_LINEAR: u32 = 0;

/// Width and height of an orb.
pub const ORB_SIZE: f64 = 0.5;
/// Height of an orb's eyes, where explosions push it.
pub const ORB_EYE_HEIGHT: f64 = 0.425;
/// Orb despawn age in ticks (5 minutes).
const ORB_MAX_AGE_TICKS: i16 = 6_000;
/// Range within which an orb accelerates toward a player.
const ORB_ATTRACT_RANGE: f64 = 8.0;
/// How much faster an orb gets in a tick beside the player it follows.
const ORB_PULL: f64 = 0.1;
/// Gravity applied to falling orbs per tick.
const ORB_GRAVITY: f64 = 0.03;
/// Share of its speed with which an orb bounces off the ground.
const ORB_BOUNCE: f64 = 0.4;
/// How orbs rise in water: more in each tick, the most, and how much they keep of
/// their speed to the sides.
const ORB_RISES: f64 = 5.0e-4;
const ORB_RISES_MOST: f64 = 0.06;
const ORB_IN_WATER: f64 = 0.99;
/// The most speed with which lava tosses an orb to each side, and the speed upward.
const ORB_TOSSED: f64 = 0.2;
/// From what depth on a stream pushes it.
const ORB_STREAM_FROM: f64 = 0.01;
/// An orb as something that can be wet.
const ORB_BODY: Legs = Legs {
    half_width: ORB_SIZE / 2.0,
    height: ORB_SIZE,
    flaps: false,
    floats: false,
    hurries: false,
    climbs: false,
    heavier: 0.0,
};
/// Parts of a turn that clients count.
const TURN_PARTS: f32 = 256.0;
/// The most speed of a new orb to each side, and upward.
const ORB_THROWN: [f64; 2] = [0.2, 0.4];
/// Ticks between two updates of a moving orb; clients move it themselves meanwhile.
const ORB_UPDATE_TICKS: i16 = 20;
/// Ticks until a player takes the next orb.
const TAKES_AFTER: u8 = 2;
/// Ticks between two looks for orbs to merge with, how near they are, and of how
/// many successive ids only one may merge with another.
const ORB_MERGE_TICKS: i16 = 20;
const ORB_MERGE_WITHIN: f64 = 0.5;
const ORB_KINDS: i32 = 40;
/// The level-up sound comes every so many levels, not twice within so many ticks,
/// and is as loud as it gets from so high a level on.
const CHIME_LEVELS: u32 = 5;
const CHIME_REST: u64 = 100;
const CHIME_VOLUME: f32 = 0.75;
const CHIME_FULL_LEVEL: f32 = 30.0;

/// Vanilla XP orb value split thresholds (descending).
const ORB_SPLITS: &[u32] = &[2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];

/// Experience points needed to advance from `level` to `level + 1` (vanilla formula).
pub fn xp_needed_for_level(level: u32) -> u32 {
    if level >= 31 {
        9 * level - 158
    } else if level >= 16 {
        5 * level - 38
    } else {
        2 * level + 7
    }
}

/// Splits a total XP amount into vanilla-sized orb values.
pub fn split_xp_values(mut total: u32) -> Vec<u32> {
    let mut out = Vec::new();
    while total > 0 {
        let chunk = ORB_SPLITS
            .iter()
            .copied()
            .find(|&v| total >= v)
            .unwrap_or(1);
        out.push(chunk);
        total -= chunk;
    }
    out
}

/// Per-player experience state.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlayerXp {
    pub level: u32,
    pub progress: f32,
    pub total: u32,
}

impl PlayerXp {
    pub fn from_data(data: &PlayerData) -> Self {
        Self {
            level: data.xp_level,
            progress: data.xp_progress.clamp(0.0, 0.99999),
            total: data.xp_total,
        }
    }

    /// Adds `points`, and returns the first level it reaches that is heard.
    pub fn add(&mut self, points: u32) -> Option<u32> {
        let needed = |level| xp_needed_for_level(level) as f32;
        self.total = self.total.saturating_add(points);
        self.progress += points as f32 / needed(self.level);
        let mut heard = None;
        while self.progress >= 1.0 {
            self.progress = (self.progress - 1.0) * needed(self.level);
            self.level = self.level.saturating_add(1);
            self.progress /= needed(self.level);
            if self.level.is_multiple_of(CHIME_LEVELS) {
                heard = heard.or(Some(self.level));
            }
        }
        heard
    }

    /// Vanilla XP dropped when a player dies (`min(level * 7, 100)`).
    pub fn death_drop_xp(&self) -> u32 {
        self.level.saturating_mul(7).min(100)
    }

    pub fn reset(&mut self) {
        self.level = 0;
        self.progress = 0.0;
        self.total = 0;
    }

    /// Encodes clientbound `Set Experience` (packet `105`):
    /// `progress: f32`, `level: VarInt`, `total: VarInt`.
    pub fn packet(&self) -> Packet {
        let mut body = Vec::with_capacity(14);
        body.extend(self.progress.to_be_bytes());
        put_varint(self.level, &mut body);
        put_varint(self.total, &mut body);
        Packet {
            id: clientbound::SET_EXPERIENCE,
            body,
        }
    }
}

/// What limits how a player takes orbs.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Taking {
    wait: u8,
    /// When their last level-up was heard.
    chimed: Option<u64>,
}

/// One live experience orb entity in the world.
#[derive(Debug, Clone)]
pub(super) struct XpOrb {
    pub entity_id: i32,
    pub uuid: [u8; 16],
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub value: u32,
    /// How many orbs of that value it is.
    count: u32,
    age: i16,
    health: i16,
    flames: Flames,
    /// The water or lava that it is in.
    wet: Option<Wet>,
    /// How it is turned, as clients read it.
    yaw: u8,
    follows: Option<ConnectionId>,
    on_ground: bool,
    /// Where viewers were told that it is.
    told: [f64; 3],
    /// An explosion pushed it.
    pushed: bool,
    /// The tags that RustMC does not use.
    other: BTreeMap<String, Tag>,
    /// The chunk whose entity file has it.
    saved_in: Option<ChunkPos>,
}

/// What moves an orb besides its own speed.
#[derive(Debug, Clone, Copy, Default)]
struct Pulls {
    /// The middle of the player it follows.
    to: Option<[f64; 3]>,
    /// Whether its eyes are in water.
    floats: bool,
    /// What a stream adds to its speed.
    stream: [f64; 3],
    /// The speed that lava gives it.
    tossed: Option<[f64; 3]>,
}

impl Kept for XpOrb {
    fn uuid(&self) -> [u8; 16] {
        self.uuid
    }

    fn position(&self) -> [f64; 3] {
        self.position
    }

    fn saved_in(&mut self) -> &mut Option<ChunkPos> {
        &mut self.saved_in
    }

    fn tag(&self) -> Option<Tag> {
        let orb = SavedOrb {
            placed: Placed {
                uuid: self.uuid,
                position: self.position,
                velocity: self.velocity,
                on_ground: self.on_ground,
            },
            yaw: f32::from(self.yaw) * 360.0 / TURN_PARTS,
            value: i16::try_from(self.value).unwrap_or(i16::MAX),
            count: i32::try_from(self.count).unwrap_or(i32::MAX),
            age: self.age,
            health: self.health,
            fire: self.flames.left(),
            other: self.other.clone(),
        };
        // One without orbs is about to vanish.
        (self.count > 0).then(|| orb.tag())
    }
}

impl XpOrb {
    /// Takes `damage` from its health. Returns whether anything is left of it.
    fn hurt(&mut self, damage: f32) -> bool {
        // What is left of a point is lost.
        self.health = (f32::from(self.health) - damage) as i16;
        self.health > 0
    }

    /// Moves it for one tick.
    fn advance(&mut self, pulls: Pulls, blocks: &mut impl Blocks) {
        let velocity = &mut self.velocity;
        for (speed, part) in velocity.iter_mut().zip(pulls.stream) {
            *speed += part;
        }
        if pulls.floats {
            velocity[0] *= ORB_IN_WATER;
            velocity[1] = (velocity[1] + ORB_RISES).min(ORB_RISES_MOST);
            velocity[2] *= ORB_IN_WATER;
        } else {
            velocity[1] -= ORB_GRAVITY;
        }
        if let Some(tossed) = pulls.tossed {
            *velocity = tossed;
        }
        if let Some(to) = pulls.to {
            let way: [f64; 3] = std::array::from_fn(|axis| to[axis] - self.position[axis]);
            let away = way.iter().map(|part| part * part).sum::<f64>().sqrt();
            if away < ORB_ATTRACT_RANGE && away > 0.0 {
                let pull = (1.0 - away / ORB_ATTRACT_RANGE).powi(2) * ORB_PULL;
                for (speed, part) in velocity.iter_mut().zip(way) {
                    *speed += part / away * pull;
                }
            }
        }
        let fell = velocity[1];
        self.on_ground = glide(
            &mut self.position,
            velocity,
            (ORB_SIZE / 2.0, ORB_SIZE),
            blocks,
        );
        let sideways = if self.on_ground {
            DRAG * PLAIN_SLIPS
        } else {
            DRAG
        };
        velocity[0] *= sideways;
        velocity[2] *= sideways;
        velocity[1] = if self.on_ground {
            -fell * ORB_BOUNCE
        } else {
            velocity[1] * DRAG
        };
    }
}

fn orb_metadata_packet(entity_id: i32, value: u32, flames: Flames) -> Packet {
    let mut body = Vec::with_capacity(10);
    put_varint(entity_id as u32, &mut body);
    body.push(META_ORB_VALUE);
    put_varint(META_TYPE_VARINT, &mut body);
    put_varint(value, &mut body);
    flames.put(&mut body);
    body.push(METADATA_TERMINATOR);
    Packet {
        id: clientbound::SET_ENTITY_DATA,
        body,
    }
}

fn orb_spawn_packets(orb: &XpOrb, entity_type: i32) -> Option<[Packet; 2]> {
    let spawn = SpawnEntityPacket::new(EntitySpawnFields {
        entity_id: orb.entity_id,
        uuid: orb.uuid,
        entity_type,
        position: orb.position,
        pitch: 0,
        yaw: orb.yaw,
        head_yaw: 0,
        data: 0,
    })
    .ok()?
    .with_velocity(orb.velocity);
    let mut body = Vec::new();
    spawn.encode_payload(&mut body);
    Some([
        Packet {
            id: clientbound::ADD_ENTITY,
            body,
        },
        orb_metadata_packet(orb.entity_id, orb.value, orb.flames),
    ])
}

fn orb_position_packet(orb: &XpOrb) -> Packet {
    let mut body = Vec::with_capacity(40);
    put_varint(orb.entity_id as u32, &mut body);
    put_varint(PATH_LINEAR, &mut body);
    for coord in orb.position {
        body.extend(coord.to_be_bytes());
    }
    body.extend(0.0f32.to_be_bytes());
    body.extend(0.0f32.to_be_bytes());
    body.push(u8::from(orb.on_ground));
    Packet {
        id: clientbound::ENTITY_POSITION_SYNC,
        body,
    }
}

fn remove_orb_packet(entity_id: i32) -> Packet {
    let mut body = Vec::new();
    RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
    Packet {
        id: clientbound::REMOVE_ENTITIES,
        body,
    }
}

impl Game {
    /// Sends a player their current experience level and progress bar.
    pub(super) fn send_experience(&self, id: ConnectionId) {
        if let Some(player) = self.players.get(&id) {
            player.handle.send(Outgoing::Packet(player.xp.packet()));
        }
    }

    /// Spawns one or more experience orbs totaling `total_xp` at `pos`.
    pub(super) fn spawn_xp_orbs(&mut self, pos: [f64; 3], total_xp: u32) {
        for value in split_xp_values(total_xp) {
            self.spawn_orb(pos, value);
        }
    }

    /// Spawns one orb worth `value` at `pos`.
    pub(super) fn spawn_orb(&mut self, pos: [f64; 3], value: u32) {
        let mut uuid = [0u8; 16];
        if self.xp_orb_entity_type.is_none() || random_bytes(&mut uuid).is_err() {
            return;
        }
        let entity_id = self.take_entity_id();
        let [sideways, up] = ORB_THROWN;
        let mut to_a_side = || (self.random.next_double() * 2.0 - 1.0) * sideways;
        let [vx, vz] = [to_a_side(), to_a_side()];
        let orb = XpOrb {
            entity_id,
            uuid,
            position: pos,
            velocity: [vx, self.random.next_double() * up, vz],
            value,
            count: 1,
            age: 0,
            health: SavedOrb::HEALTH,
            flames: Flames::default(),
            wet: None,
            yaw: self.random.next_int() as u8,
            follows: None,
            on_ground: false,
            told: pos,
            pushed: false,
            other: new_orb_tags(),
            saved_in: None,
        };
        self.entity_work.note(entity_id, orb.chunk());
        self.xp_orbs.insert(entity_id, orb);
        // Seen where it appears, before it flies.
        self.track_orbs(Some(entity_id));
    }

    /// Puts an orb of an entity file into the world.
    pub(super) fn add_saved_orb(&mut self, orb: SavedOrb, saved_in: Option<ChunkPos>) {
        let entity_id = self.take_entity_id();
        let turn = (orb.yaw / 360.0).rem_euclid(1.0);
        let orb = XpOrb {
            entity_id,
            uuid: orb.placed.uuid,
            position: orb.placed.position,
            velocity: orb.placed.velocity,
            value: orb.value.max(0).unsigned_abs().into(),
            count: orb.count.max(1).unsigned_abs(),
            age: orb.age,
            health: orb.health,
            flames: Flames::saved(orb.fire),
            wet: None,
            yaw: (turn * TURN_PARTS) as u8,
            follows: None,
            on_ground: orb.placed.on_ground,
            told: orb.placed.position,
            pushed: false,
            other: orb.other,
            saved_in,
        };
        self.xp_orbs.insert(entity_id, orb);
    }

    /// Hurts and pushes an orb in an explosion, which may destroy it.
    pub(super) fn blast_orb(&mut self, entity_id: i32, damage: f32, push: [f64; 3]) {
        let Some(orb) = self.xp_orbs.get_mut(&entity_id) else {
            return;
        };
        for (speed, push) in orb.velocity.iter_mut().zip(push) {
            *speed += push;
        }
        orb.pushed = true;
        let chunk = orb.chunk();
        if orb.hurt(damage) {
            self.entity_work.note(entity_id, chunk);
        } else {
            self.remove_orb(entity_id);
        }
    }

    /// One tick of all orbs: players take them, they move, and merge.
    pub(super) fn tick_xp_orbs(&mut self) {
        for player in self.players.values_mut() {
            player.orbs.wait = player.orbs.wait.saturating_sub(1);
        }
        if self.xp_orbs.is_empty() {
            return;
        }
        self.take_orbs();
        let mut gone = Vec::new();
        let mut orbs = std::mem::take(&mut self.xp_orbs);
        let mut watched = BTreeMap::new();
        for (entity_id, orb) in &mut orbs {
            let chunk = orb.chunk();
            if !self.is_watched(chunk, &mut watched) {
                continue;
            }
            self.entity_work.note_age(chunk);
            if !self.tick_orb(orb) {
                gone.push(*entity_id);
            } else if orb.chunk() != chunk {
                self.entity_work
                    .note_crossing(*entity_id, chunk, orb.chunk());
            }
        }
        let merged = merge(&mut orbs);
        for id in merged.grown {
            if let Some(orb) = orbs.get(&id) {
                self.entity_work.note(id, orb.chunk());
            }
        }
        gone.extend(merged.gone);
        self.xp_orbs = orbs;
        for entity_id in gone {
            self.remove_orb(entity_id);
        }
        self.track_orbs(None);
    }

    /// Moves an orb that somebody could see, and returns whether it is still there.
    fn tick_orb(&mut self, orb: &mut XpOrb) -> bool {
        orb.age = orb.age.saturating_add(1);
        if orb.age >= ORB_MAX_AGE_TICKS || is_in_void(orb.position[1]) {
            return false;
        }
        let from = orb.position;
        let [x, y, z] = from;
        if orb.wet.is_none() && self.is_fluid_at(from) {
            orb.wet = self.wet_at(from, ORB_BODY);
        }
        let was = orb.wet;
        let stream = was
            .filter(|wet| wet.depth > ORB_STREAM_FROM)
            .map(|wet| wet.stream.map(|part| part * wet.pushes()));
        let pulls = Pulls {
            to: self.followed_by(orb),
            floats: self.is_wet_at([x, y + ORB_EYE_HEIGHT, z]),
            stream: stream.unwrap_or_default(),
            tossed: self.tosses(from),
        };
        orb.advance(pulls, &mut self.walls());
        orb.wet = self.wet_at(orb.position, ORB_BODY);
        let way = Way {
            entity_id: orb.entity_id,
            from,
            to: orb.position,
            half_width: ORB_SIZE / 2.0,
            height: ORB_SIZE,
            wet: [was, orb.wet],
            is_fireproof: false,
        };
        let scorched = self.scorch(&mut orb.flames, &way);
        if scorched.in_lava {
            self.play_scorched_thing(orb.position);
        }
        let is_left = scorched.damage == 0.0 || orb.hurt(scorched.damage);
        if let Some(news) = scorched.news.filter(|_| is_left) {
            self.tell_who_sees(orb.entity_id, news);
        }
        is_left
    }

    /// The speed that lava around the feet of an orb at `position` gives it.
    fn tosses(&mut self, position: [f64; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = position.map(|part| part.floor() as i32);
        let fluid = self.fluid_at((x, y, z))?;
        (fluid.kind == FluidKind::Lava).then(|| {
            let mut to_a_side = || (self.random.next_double() * 2.0 - 1.0) * ORB_TOSSED;
            [to_a_side(), ORB_TOSSED, to_a_side()]
        })
    }

    /// The middle of the player whom an orb follows: the nearest one when it began,
    /// until they are too far away.
    fn followed_by(&self, orb: &mut XpOrb) -> Option<[f64; 3]> {
        let attracts = |id: &ConnectionId| {
            let player = self.players.get(id)?;
            let away: f64 = (0..3)
                .map(|axis| (player.position[axis] - orb.position[axis]).powi(2))
                .sum();
            let is_there = !player.health.dead && player.game_mode != GameMode::Spectator;
            (is_there && away <= ORB_ATTRACT_RANGE.powi(2)).then_some(away)
        };
        if orb.follows.is_none_or(|id| attracts(&id).is_none()) {
            let near = self
                .players
                .keys()
                .filter_map(|id| attracts(id).map(|away| (*id, away)));
            orb.follows = near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id);
        }
        let player = self.players.get(&orb.follows?)?;
        let [x, y, z] = player.position;
        Some([x, y + player.eye_height() / 2.0, z])
    }

    /// Gives each player an orb that they touch, if they can take one now.
    fn take_orbs(&mut self) {
        let mut taken = Vec::new();
        let tick = self.tick;
        for (id, player) in &mut self.players {
            if player.orbs.wait > 0 || player.health.dead || player.game_mode == GameMode::Spectator
            {
                continue;
            }
            let touched = self.xp_orbs.values_mut().find(|orb| {
                orb.count > 0 && in_pickup_box(player.position, orb.position, ORB_SIZE / 2.0)
            });
            let Some(orb) = touched else {
                continue;
            };
            orb.count -= 1;
            player.orbs.wait = TAKES_AFTER;
            let heard = player.xp.add(orb.value).filter(|_| {
                let last = player.orbs.chimed;
                last.is_none_or(|last| tick - last > CHIME_REST)
            });
            if heard.is_some() {
                player.orbs.chimed = Some(tick);
            }
            self.entity_work.note(orb.entity_id, orb.chunk());
            taken.push((*id, orb.entity_id, orb.count == 0, heard));
        }
        for (id, orb, is_last, heard) in taken {
            let Some(player) = self.players.get(&id) else {
                continue;
            };
            let (entity_id, at) = (player.entity_id, player.position);
            // Its client plays the sound of taking it.
            self.show_taken(orb, entity_id, 1);
            if let Some(level) = heard {
                let volume = (level as f32 / CHIME_FULL_LEVEL).min(1.0) * CHIME_VOLUME;
                let sound = "minecraft:entity.player.levelup";
                self.play_sound(SoundSource::Players, at, sound, volume, 1.0);
            }
            self.send_experience(id);
            if is_last {
                self.remove_orb(orb);
            }
        }
    }

    /// Shows orbs to who came near, moves them, and hides them: all, or `only` one.
    fn track_orbs(&mut self, only: Option<i32>) {
        let Some(entity_type) = self.xp_orb_entity_type.and_then(|t| i32::try_from(t).ok()) else {
            return;
        };
        let (one, all) = match only {
            Some(id) => (self.xp_orbs.get_mut(&id), None),
            None => (None, Some(self.xp_orbs.values_mut())),
        };
        for orb in one.into_iter().chain(all.into_iter().flatten()) {
            let is_due = orb.age > 0 && orb.age % ORB_UPDATE_TICKS == 0;
            let moved = orb.pushed || is_due && orb.position != orb.told;
            let moves = moved.then(|| {
                let motion = entity_motion_packet(orb.entity_id, orb.velocity);
                [motion, orb_position_packet(orb)].map(Arc::new)
            });
            if moved {
                (orb.pushed, orb.told) = (false, orb.position);
            }
            for viewer in self.players.values_mut() {
                let visible = viewer.is_shown(orb.position, LYING);
                let known = viewer.seen.contains(&orb.entity_id);
                if visible && !known {
                    if let Some(packets) = orb_spawn_packets(orb, entity_type) {
                        let packets = packets.map(Arc::new).to_vec();
                        viewer.handle.send(Outgoing::Together(packets));
                    }
                    viewer.seen.insert(orb.entity_id);
                } else if !visible && known {
                    viewer.seen.remove(&orb.entity_id);
                    viewer
                        .handle
                        .send(Outgoing::Packet(remove_orb_packet(orb.entity_id)));
                } else if visible && let Some(moves) = &moves {
                    for packet in moves {
                        viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
                    }
                }
            }
        }
    }

    /// Takes an orb out of the world and the view of players.
    fn remove_orb(&mut self, entity_id: i32) {
        let Some(mut orb) = self.xp_orbs.remove(&entity_id) else {
            return;
        };
        self.entity_work.note_gone(entity_id, &mut orb);
        let packet = Arc::new(remove_orb_packet(entity_id));
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }
}

/// Orbs that took in others, and those others.
#[derive(Debug, Default)]
struct Merged {
    grown: Vec<i32>,
    gone: Vec<i32>,
}

/// Merges orbs that lie together. Big heaps of them, as below a mob farm, become a few.
fn merge(orbs: &mut HashMap<i32, XpOrb>) -> Merged {
    let looks = |orb: &XpOrb| orb.age % ORB_MERGE_TICKS == 1 % ORB_MERGE_TICKS;
    if !orbs.values().any(looks) {
        return Merged::default();
    }
    let kind_of = |orb: &XpOrb| (orb.value, orb.entity_id.rem_euclid(ORB_KINDS));
    let mut heaps: HashMap<_, Vec<i32>> = HashMap::new();
    for orb in orbs.values() {
        heaps.entry(kind_of(orb)).or_default().push(orb.entity_id);
    }
    let mut merged = Merged::default();
    for heap in heaps.values_mut().filter(|heap| heap.len() > 1) {
        heap.sort_unstable();
        for (at, id) in heap.iter().enumerate() {
            let Some(orb) = orbs.get(id).filter(|orb| looks(orb) && orb.count > 0) else {
                continue;
            };
            let here = orb.position;
            for other in heap.iter().enumerate().filter(|(i, _)| *i != at) {
                let Some(other) = orbs.get_mut(other.1).filter(|other| other.count > 0) else {
                    continue;
                };
                let reach = ORB_SIZE + ORB_MERGE_WITHIN;
                if (0..3).any(|axis| (other.position[axis] - here[axis]).abs() >= reach) {
                    continue;
                }
                let (count, age) = (other.count, other.age);
                other.count = 0;
                merged.gone.push(other.entity_id);
                merged.grown.push(*id);
                if let Some(orb) = orbs.get_mut(id) {
                    orb.count = orb.count.saturating_add(count);
                    orb.age = orb.age.min(age);
                }
            }
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::game::explosion::shapes::Cuboid;

    #[test]
    fn vanilla_level_thresholds_and_set_experience_match_official_26_3() {
        assert_eq!(xp_needed_for_level(0), 7);
        assert_eq!(xp_needed_for_level(15), 37);
        assert_eq!(xp_needed_for_level(16), 42);
        assert_eq!(xp_needed_for_level(30), 112);
        assert_eq!(xp_needed_for_level(31), 121);

        // Verified live on Official 26.3: 5 XP -> progress = 5/7 (3f36db6e), level = 0, total = 5.
        let mut xp = PlayerXp::default();
        assert_eq!(xp.add(5), None);
        assert_eq!(xp.level, 0);
        assert_eq!(xp.total, 5);
        assert_eq!(xp.packet().body, vec![0x3f, 0x36, 0xdb, 0x6e, 0x00, 0x05]);

        // 2 more XP reaches level 1; reaching level 5 is heard.
        assert_eq!(xp.add(2), None);
        assert_eq!(xp.level, 1);
        assert_eq!(xp.add(48), Some(5)); // total 55 XP = level 5 exact (7+9+11+13+15=55)
        assert_eq!(xp.level, 5);
        assert_eq!(xp.death_drop_xp(), 35);
    }

    #[test]
    fn a_heavy_orb_fills_the_bar_as_on_the_official_server() {
        for (points, level, bar, heard) in [
            (7, 1, 0x0000_0000, None),
            (60, 5, 0x3e96_9695, Some(5)),
            (200, 11, 0x3ee5_8461, Some(5)),
            (2_000, 34, 0x3f32_29ad, Some(5)),
        ] {
            let mut xp = PlayerXp::default();
            assert_eq!(xp.add(points), heard, "{points}");
            assert_eq!((xp.level, xp.progress.to_bits()), (level, bar), "{points}");
        }
    }

    fn orb(entity_id: i32, position: [f64; 3], velocity: [f64; 3]) -> XpOrb {
        XpOrb {
            entity_id,
            uuid: [0; 16],
            position,
            velocity,
            value: 1,
            count: 1,
            age: 0,
            health: SavedOrb::HEALTH,
            flames: Flames::default(),
            wet: None,
            yaw: 0,
            follows: None,
            on_ground: false,
            told: position,
            pushed: false,
            other: new_orb_tags(),
            saved_in: None,
        }
    }

    /// Whole blocks wherever this says so for an x and a y.
    struct Rock<F>(F);

    impl<F: Fn(i32, i32) -> bool> Blocks for Rock<F> {
        fn each_box(&mut self, cell: [i32; 3], take: &mut dyn FnMut(&Cuboid)) {
            if self.0(cell[0], cell[1]) {
                take(&Cuboid::WHOLE);
            }
        }
    }

    /// Where an orb over flat ground is after 20 and 40 ticks.
    fn track(
        position: [f64; 3],
        velocity: [f64; 3],
        to: Option<[f64; 3]>,
        floats: bool,
    ) -> [f64; 4] {
        let pulls = Pulls {
            to,
            floats,
            ..Pulls::default()
        };
        let mut orb = orb(1, position, velocity);
        let mut told = Vec::new();
        for _ in 0..2 {
            for _ in 0..ORB_UPDATE_TICKS {
                orb.advance(pulls, &mut Rock(|_, y| y < 0));
            }
            told.extend([orb.position[0], orb.position[1]]);
        }
        std::array::from_fn(|at| (told[at] * 1_000.0).round() / 1_000.0)
    }

    #[test]
    fn orbs_fly_to_a_player_fall_and_float_as_on_the_official_server() {
        let still = [0.0; 3];
        // The middle of a player at 0 0 0.
        let player = Some([0.0, 0.81, 0.0]);
        for (away, soon, later) in [
            (5.0, 4.286, 3.043),
            (6.0, 5.703, 5.269),
            (7.0, 6.933, 6.849),
        ] {
            let [x, _, x_later, _] = track([away, 0.0, 0.0], still, player, false);
            assert_eq!([x, x_later], [soon, later], "from {away}");
        }
        for (height, soon, later) in [
            (3.0, 0.315, 0.0),
            (4.0, 0.335, 0.0),
            (8.0, 2.431, 0.0),
            (12.0, 6.431, 1.041),
            (16.0, 10.431, 0.91),
            (20.0, 14.431, 0.741),
        ] {
            let [_, y, _, y_later] = track([0.0, height, 0.0], still, None, false);
            assert_eq!([y, y_later], [soon, later], "from {height}");
        }
        let thrown = track([0.0; 3], [0.2, 0.4, 0.0], None, false);
        assert_eq!(thrown, [3.324, 1.079, 4.519, 0.0]);
        let floats = track([0.0; 3], still, None, true);
        assert_eq!(floats, [0.0, 0.093, 0.0, 0.321]);
    }

    #[test]
    fn a_wall_stops_an_orb() {
        let mut orb = orb(1, [4.0, 0.0, 0.0], [0.0; 3]);
        for _ in 0..ORB_UPDATE_TICKS {
            let pulls = Pulls {
                to: Some([0.0, 0.81, 0.0]),
                ..Pulls::default()
            };
            orb.advance(pulls, &mut Rock(|x, y| y < 0 || x < 3));
        }
        assert!((3.25..3.3).contains(&orb.position[0]), "{:?}", orb.position);
    }

    #[test]
    fn sixty_orbs_in_a_heap_become_forty() {
        let mut orbs: HashMap<i32, XpOrb> = (100..160)
            .map(|id| (id, orb(id, [0.0; 3], [0.0; 3])))
            .collect();
        orbs.insert(500, orb(500, [3.0, 0.0, 0.0], [0.0; 3]));
        for orb in orbs.values_mut() {
            orb.age = 1;
        }
        let gone = merge(&mut orbs).gone;
        assert_eq!(gone.len(), 20);
        orbs.retain(|id, _| !gone.contains(id));
        assert_eq!(orbs.values().map(|orb| orb.count).sum::<u32>(), 61);
        assert!(merge(&mut orbs).gone.is_empty());
        for orb in orbs.values_mut() {
            orb.age = 2;
        }
        assert!(
            merge(&mut orbs).gone.is_empty(),
            "they look only every second"
        );
    }

    #[test]
    fn orb_metadata_and_value_splitting_match_official_26_3() {
        // Verified live on Official 26.3: index 8, serializer 1 (VarInt), value 5 -> `08 01 05 ff`.
        let meta = orb_metadata_packet(1, 5, Flames::default());
        assert_eq!(&meta.body[1..], &[0x08, 0x01, 0x05, 0xff]);
        assert_eq!(split_xp_values(10), vec![7, 3]);
        assert_eq!(split_xp_values(5), vec![3, 1, 1]);
    }

    #[test]
    fn streams_and_lava_move_orbs_as_on_the_official_server() {
        let mut orb = orb(1, [0.5, 0.0, 0.5], [0.0; 3]);
        let stream = Pulls {
            floats: true,
            stream: [0.014, 0.0, 0.0],
            ..Pulls::default()
        };
        let mut told = Vec::new();
        for _ in 0..10 {
            orb.advance(stream, &mut Rock(|_, y| y < 0));
            told.push(orb.position[0]);
        }
        // The official server's after five and ten ticks.
        assert!((told[4] - 0.6998).abs() < 0.003, "{told:?}");
        assert!((told[9] - 1.198).abs() < 0.01, "{told:?}");

        let tossed = Pulls {
            tossed: Some([0.1, ORB_TOSSED, 0.0]),
            ..Pulls::default()
        };
        orb.velocity = [0.0, -0.2193, 0.0];
        let from = orb.position;
        orb.advance(tossed, &mut Rock(|_, y| y < -5));
        assert!((orb.position[1] - from[1] - 0.2).abs() < 1.0e-9);
        assert!((orb.velocity[1] - 0.196).abs() < 1.0e-9);
    }
}
