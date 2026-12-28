//! Lightning: where it strikes in a thunderstorm, and what a bolt does.
//!
//! Why: a thunderstorm is a danger to players in the open, starts fires, and
//! makes charged creepers; lightning rods keep a village safe.
//!
//! Each chunk near a player is struck once in a long while. The bolt goes to a
//! lightning rod if one is near, else to a living being in the open close to
//! the place. A bolt is an entity that lives for a few ticks. It is bright for
//! two ticks, then flashes again up to three times, and hurts whoever is near
//! it each time.
//!
//! Done: the above, fire, charged creepers, copper that is cleaned and rods
//! that are powered (`lightning/copper.rs`), and `/summon lightning_bolt`.
//! TODO: pigs that become zombified piglins, villagers that become witches,
//! mooshrooms that change colour and skeleton horse traps come with those
//! mobs; the signal of a struck rod comes with redstone.
//!
//! Clients play the thunder and light up the sky themselves when the entity
//! appears.
//!
//! Sources: strikes and bolts measured on the official Java 26.3 server
//! (docs/provenance/lightning.md); minecraft.wiki `Thunderstorm` and
//! `Lightning Rod` for the chance and the range.

mod copper;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) use copper::is_rod;

use super::Game;
use super::combat::Difficulty;
use super::explosion::blast::{Body, Target};
use super::falling::split_state;
use super::harm::{Hazard, Source};
use super::health::takes_damage;
use crate::chunk_adapter::RegistryTables;
use crate::java_packets::play::clientbound;
use crate::net::crypto::random_bytes;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::{EntitySpawnFields, RemoveEntitiesPacket, SpawnEntityPacket};
use crate::server::connection::Outgoing;
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;
use crate::vanilla::random::RandomSource;

type Pos = (i32, i32, i32);

pub(super) const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
/// A chunk is struck in one of this many ticks of a thunderstorm.
const STRIKE_TIME: u32 = 100_000;
/// Only chunks with their middle this near to a player, seen from above, are
/// struck.
const PLAYER_RANGE: f64 = 128.0;
/// How far a lightning rod draws lightning, in blocks.
const ROD_RANGE: i32 = 128;
/// How many chunks are read for lightning rods in a tick.
const CHUNKS_READ: u32 = 8;
/// How far around the struck block lightning finds someone to strike.
const DRAWN_WITHIN: f64 = 3.0;

/// Ticks for which a bolt is bright.
const BRIGHT_TICKS: u32 = 2;
/// A bolt flashes again at least once and at most this many times.
const MOST_FLASHES: u32 = 3;
/// In the first dark tick the next flash comes with a chance of one in so
/// many, and one more for each tick after that.
const DARK_CHANCE: u32 = 10;
/// How far a bolt reaches to the sides, down and up.
const REACH_ASIDE: f64 = 3.0;
const REACH_DOWN: f64 = 3.0;
const REACH_UP: f64 = 9.0;
const DAMAGE: f32 = 5.0;
/// How often a bolt tries to light a fire next to its own on Normal and Hard.
const MORE_FIRES: u32 = 4;

/// What a bolt does in a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Strikes,
    Waits,
    Ends,
}

/// One bolt in the world. It is not saved: it is over in a second.
#[derive(Debug)]
struct Bolt {
    uuid: [u8; 16],
    position: [f64; 3],
    is_new: bool,
    /// Bright ticks that are still to come in this flash.
    bright: u32,
    /// Ticks since the last flash.
    dark: u32,
    flashes: u32,
}

impl Bolt {
    fn new(uuid: [u8; 16], position: [f64; 3], random: &mut RandomSource) -> Self {
        Self {
            uuid,
            position,
            is_new: true,
            bright: BRIGHT_TICKS,
            dark: 0,
            flashes: 1 + random.next_int_bounded(MOST_FLASHES),
        }
    }

    fn turn(&mut self, random: &mut RandomSource) -> Turn {
        if self.bright > 0 {
            self.bright -= 1;
            return Turn::Strikes;
        }
        if self.flashes == 0 {
            return Turn::Ends;
        }
        if random.next_int_bounded(DARK_CHANCE) > self.dark {
            self.dark += 1;
            return Turn::Waits;
        }
        self.flashes -= 1;
        self.dark = 0;
        self.bright = BRIGHT_TICKS - 1;
        Turn::Strikes
    }

    /// The block it stands in.
    fn block(&self) -> Pos {
        let [x, y, z] = self.position.map(|part| part.floor() as i32);
        (x, y, z)
    }

    fn reaches(&self, body: &Body) -> bool {
        let [x, y, z] = self.position;
        touches(
            body,
            [x - REACH_ASIDE, y - REACH_DOWN, z - REACH_ASIDE],
            [x + REACH_ASIDE, y + REACH_UP, z + REACH_ASIDE],
        )
    }

    fn spawn_packet(&self, entity_id: i32, entity_type: i32) -> Option<Packet> {
        let spawn = SpawnEntityPacket::new(EntitySpawnFields {
            entity_id,
            uuid: self.uuid,
            entity_type,
            position: self.position,
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        })
        .ok()?;
        let mut body = Vec::new();
        spawn.encode_payload(&mut body);
        Some(Packet {
            id: clientbound::ADD_ENTITY,
            body,
        })
    }
}

/// Whether `body` reaches into the box between two corners.
fn touches(body: &Body, from: [f64; 3], to: [f64; 3]) -> bool {
    let half = body.width / 2.0;
    let [x, y, z] = body.feet;
    let low = [x - half, y, z - half];
    let high = [x + half, y + body.height, z + half];
    (0..3).all(|axis| low[axis] < to[axis] && high[axis] > from[axis])
}

/// The bolts in the world, and which blocks draw lightning.
#[derive(Debug)]
pub(super) struct Lightning {
    bolts: BTreeMap<i32, Bolt>,
    /// For each block state whether it is a lightning rod.
    rods: Vec<bool>,
}

impl Lightning {
    pub fn new(tables: &RegistryTables) -> Self {
        let is_rod = |key: &str| is_rod(split_state(key).0);
        Self {
            bolts: BTreeMap::new(),
            rods: (0..tables.state_count())
                .map(|state| tables.state_name(state).is_some_and(is_rod))
                .collect(),
        }
    }

    fn is_rod(&self, state: u32) -> bool {
        self.rods.get(state as usize).copied().unwrap_or(false)
    }
}

impl Game {
    pub(super) fn tick_lightning(&mut self) {
        if self.weather.is_thundering() {
            self.look_for_rods();
            self.maybe_strike();
        }
        if !self.lightning.bolts.is_empty() {
            self.tick_bolts();
        }
    }

    /// Finds the sections with lightning rods in a few of the chunks whose turn
    /// it is, so that a strike does not have to read them all at once.
    fn look_for_rods(&mut self) {
        let lightning = &self.lightning;
        let mut left = CHUNKS_READ;
        for chunk in self.growing.chunks_in_turn(self.tick) {
            if self.store.knows_rods(chunk) {
                continue;
            }
            self.store
                .rod_sections(chunk, |state| lightning.is_rod(state));
            left -= 1;
            if left == 0 {
                return;
            }
        }
    }

    /// Lets lightning strike in one of the chunks near players, now and then.
    fn maybe_strike(&mut self) {
        // One number for all chunks: each is met as often as with its own.
        let number = self.random.next_int_bounded(STRIKE_TIME) as usize;
        let Some(chunk) = self.growing.chunk(number) else {
            return;
        };
        if self.store.is_loaded(chunk)
            && self.is_near_player(chunk)
            && let Some((x, y, z)) = self.struck_place(chunk)
            && self.rains_at((x, y, z))
        {
            self.add_bolt([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]);
        }
    }

    fn is_near_player(&self, (x, z): (i32, i32)) -> bool {
        let middle = [x, z].map(|part| f64::from(part * 16 + 8));
        self.players.values().any(|player| {
            let [x, _, z] = player.position;
            let away = (x - middle[0]).powi(2) + (z - middle[1]).powi(2);
            player.game_mode != GameMode::Spectator && away < PLAYER_RANGE * PLAYER_RANGE
        })
    }

    /// Where lightning in a chunk goes: into the air above the highest block of
    /// a random column, or where something draws it.
    fn struck_place(&mut self, chunk: (i32, i32)) -> Option<Pos> {
        let mut inside = || self.random.next_int_bounded(16) as i32;
        let (x, z) = (chunk.0 * 16 + inside(), chunk.1 * 16 + inside());
        let ground = self
            .store
            .highest(x, z, |state| self.stops_rain(state))
            .map(|y| (x, y + 1, z))?;
        if let Some((x, y, z)) = self.nearest_rod(ground) {
            return Some((x, y + 1, z));
        }
        Some(self.someone_near(ground).unwrap_or(ground))
    }

    /// The nearest lightning rod with nothing above it.
    fn nearest_rod(&mut self, (x, y, z): Pos) -> Option<Pos> {
        let lightning = &self.lightning;
        let air = self.source.tables.air_state();
        let chunks = |at: i32| (at - ROD_RANGE).div_euclid(16)..=(at + ROD_RANGE).div_euclid(16);
        let mut nearest = None;
        let mut least = ROD_RANGE.pow(2);
        for chunk in chunks(x).flat_map(|x| chunks(z).map(move |z| (x, z))) {
            let is_rod = |state| lightning.is_rod(state);
            let sections = self.store.rod_sections(chunk, is_rod);
            if sections == 0 {
                continue;
            }
            let Some(column) = self.store.column(chunk) else {
                continue;
            };
            for rod in column.positions_of(sections, is_rod) {
                let away = [rod.0 - x, rod.1 - y, rod.2 - z];
                let away: i32 = away.map(|part| part.saturating_pow(2)).into_iter().sum();
                let top = || self.store.highest(rod.0, rod.2, |state| state != air);
                if away <= least && top() == Some(rod.1) {
                    least = away;
                    nearest = Some(rod);
                }
            }
        }
        nearest
    }

    /// The block of a random living being under the open sky that is near the
    /// column above `place`.
    fn someone_near(&mut self, (x, y, z): Pos) -> Option<Pos> {
        let corner = [x, y, z].map(f64::from);
        let from = corner.map(|part| part - DRAWN_WITHIN);
        let mut to = corner.map(|part| part + 1.0 + DRAWN_WITHIN);
        to[1] = f64::INFINITY;
        let mut near: Vec<Pos> = self
            .bodies()
            .into_iter()
            .filter(|(target, body)| self.is_living(*target) && touches(body, from, to))
            .map(|(_, body)| {
                let [x, y, z] = body.feet.map(|part| part.floor() as i32);
                (x, y, z)
            })
            .collect();
        near.retain(|&(x, y, z)| {
            self.store
                .is_open_above(x, y, z, |state| !self.stops_rain(state))
        });
        let count = u32::try_from(near.len()).ok().filter(|count| *count > 0)?;
        near.get(self.random.next_int_bounded(count) as usize)
            .copied()
    }

    fn is_living(&self, target: Target) -> bool {
        match target {
            Target::Player(_) => true,
            Target::Animal(id) => self.animals.get(&id).is_some_and(|mob| mob.is_alive()),
            Target::Monster(id) => self.monsters.get(&id).is_some_and(|mob| mob.is_alive()),
            Target::Item(_) | Target::Orb(_) => false,
        }
    }

    /// Puts a bolt at `position`. Returns whether it is there.
    pub(super) fn add_bolt(&mut self, position: [f64; 3]) -> bool {
        let mut uuid = [0; 16];
        if self.lightning_type.is_none() || random_bytes(&mut uuid).is_err() {
            return false;
        }
        let bolt = Bolt::new(uuid, position, &mut self.random);
        let entity_id = self.take_entity_id();
        self.show_bolt(entity_id, &bolt);
        self.lightning.bolts.insert(entity_id, bolt);
        true
    }

    fn tick_bolts(&mut self) {
        let mut bolts = std::mem::take(&mut self.lightning.bolts);
        bolts.retain(|&entity_id, bolt| {
            self.show_bolt(entity_id, bolt);
            match bolt.turn(&mut self.random) {
                Turn::Strikes => self.flash(bolt),
                Turn::Waits => {}
                Turn::Ends => {
                    self.hide_bolt(entity_id);
                    return false;
                }
            }
            true
        });
        // None were added meanwhile: only the weather and commands do that.
        self.lightning.bolts = bolts;
    }

    /// A bright tick of a bolt.
    fn flash(&mut self, bolt: &mut Bolt) {
        if std::mem::take(&mut bolt.is_new) {
            let more = match self.difficulty {
                Difficulty::Peaceful | Difficulty::Easy => 0,
                Difficulty::Normal | Difficulty::Hard => MORE_FIRES,
            };
            self.light_by_lightning(bolt.block(), more);
            let (x, y, z) = bolt.block();
            self.strike_copper((x, y - 1, z));
        }
        let hit = self.bodies().into_iter();
        let hit: Vec<Target> = hit
            .filter_map(|(target, body)| bolt.reaches(&body).then_some(target))
            .collect();
        for target in hit {
            self.hurt_by_lightning(target);
        }
    }

    fn hurt_by_lightning(&mut self, target: Target) {
        let source = Source::World(Hazard::Lightning);
        match target {
            Target::Player(id) => {
                let player = self.players.get(&id);
                if player.is_some_and(|player| takes_damage(player.game_mode)) {
                    self.hurt_by_world(id, DAMAGE, Hazard::Lightning);
                }
            }
            Target::Animal(id) => {
                self.hurt_animal(id, DAMAGE, source);
            }
            Target::Monster(id) => {
                self.charge_monster(id);
                self.hurt_monster(id, DAMAGE, source);
            }
            Target::Item(id) => self.blast_item(id, DAMAGE, [0.0; 3]),
            Target::Orb(id) => self.blast_orb(id, DAMAGE, [0.0; 3]),
        }
    }

    /// Shows a bolt to those who have its chunk and do not see it yet.
    fn show_bolt(&mut self, entity_id: i32, bolt: &Bolt) {
        let entity_type = self
            .lightning_type
            .and_then(|kind| i32::try_from(kind).ok());
        let Some(packet) = entity_type.and_then(|kind| bolt.spawn_packet(entity_id, kind)) else {
            return;
        };
        let packet = Arc::new(packet);
        let chunk = chunk_of(bolt.position[0], bolt.position[2]);
        for viewer in self.players.values_mut() {
            if viewer.view.has_sent(chunk) && viewer.seen.insert(entity_id) {
                let packets = vec![Arc::clone(&packet)];
                viewer.handle.send(Outgoing::Together(packets));
            }
        }
    }

    fn hide_bolt(&mut self, entity_id: i32) {
        let mut body = Vec::new();
        RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
        let packet = Arc::new(Packet {
            id: clientbound::REMOVE_ENTITIES,
            body,
        });
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }
}
