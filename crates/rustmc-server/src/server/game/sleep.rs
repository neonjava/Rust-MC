//! Beds: sleeping, skipping the night, and coming back at a bed after death.
//!
//! Why: players pass the night and choose the place they come back to with beds.
//! Done: lying down with the official refusals in their order, others seeing the
//! sleeper, waking by the client, damage, daylight, a broken bed or a teleport,
//! skipping the night once everybody has slept long enough, the place to stand up
//! (in `stand`), beds as the place to come back to, beds of straw that fall apart,
//! and sleepers in files of the official server.
//! TODO: beds that explode in other
//! dimensions; places set with `spawnpoint`, which are kept but not used; the eye
//! height of somebody asleep (`reach`).
//!
//! Sources: measured on the official Java 26.3 server (docs/provenance/sleeping.md).

mod stand;

use super::game_rules::GameRule;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::movement::in_world;
use super::use_block::{prop, split_state, with_props};
use super::{Game, Player};
use crate::discovery_java::actions::UseItemOn;
use crate::java_packets::play::clientbound;
use crate::java_wire::{put_nbt_translate_with, put_varint};
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::{GameMode, Turn};
use crate::storage::nbt::Tag;

pub use stand::Stand;

type BlockPos = (i32, i32, i32);

const TICKS_PER_DAY: u64 = 24_000;
/// The part of a day in which players can sleep under a clear sky.
const DARK: std::ops::RangeInclusive<u64> = 12_523..=23_477;
/// The same in rain. In a thunderstorm they can always sleep.
const DARK_IN_RAIN: std::ops::RangeInclusive<u64> = 12_002..=23_998;
/// How long players sleep before the night is skipped.
const DEEP_SLEEP_TICKS: u32 = 100;
/// The share of the players who have to sleep, in percent.
const EVERYBODY: u32 = 100;
/// How far from the middle of the bottom of a half of a bed its user may stand,
/// to the sides and up or down.
const NEAR_SIDEWAYS: f64 = 3.0;
const NEAR_UPWARDS: f64 = 2.0;
/// How far around the pillow monsters keep players awake.
const DANGER_SIDEWAYS: f64 = 8.0;
const DANGER_UPWARDS: f64 = 5.0;
/// How high sleepers lie above the bottom of a bed.
const LYING_HEIGHT: f64 = 0.6875;
const LYING_HEIGHT_ON_STRAW: f64 = 0.375;
const STRAW: &str = "minecraft:straw_bed";
/// `Animate` for somebody who gets out of a bed.
const ANIMATION_WAKE: u8 = 0;
/// World Event: a block falls apart without a player who broke it.
const EVENT_BLOCK_FALLS_APART: i32 = 2014;
/// `Game Event`: the place to come back to is gone.
const EVENT_NO_RESPAWN_BLOCK: u8 = 0;
/// How many ticks a dead player waits for the chunks around their bed.
const REVIVAL_PATIENCE: u64 = 200;
/// How far a client may be from its bed before it is put back.
const STRAY: f64 = 1.0;

/// Tags of a player's file.
const RESPAWN_TAG: &str = "respawn";
const SLEEPING_TAG: &str = "sleeping_pos";
const SLEEP_TIMER_TAG: &str = "SleepTimer";
const OVERWORLD: &str = "minecraft:overworld";

/// Somebody who lies in a bed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asleep {
    /// The half with the pillow.
    bed: BlockPos,
    ticks: u32,
    /// Was asleep when they left the game, and gets up once the bed is loaded.
    gets_up: bool,
}

impl Asleep {
    /// The sleeper in the tags of a player's file who is at `position`.
    pub fn restored(tags: &BTreeMap<String, Tag>, position: [f64; 3]) -> Option<Self> {
        let bed = block_pos(tags.get(SLEEPING_TAG)?)?;
        // They cannot move until the bed is loaded, so it has to be here.
        is_near(position, bed).then_some(Self {
            bed,
            ticks: 0,
            gets_up: true,
        })
    }

    /// The half of the bed with the pillow.
    pub fn bed(&self) -> BlockPos {
        self.bed
    }
}

/// A whole bed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bed {
    head: BlockPos,
    foot: BlockPos,
    /// From the foot to the pillow.
    towards: (i32, i32),
    is_straw: bool,
}

impl Bed {
    /// The middle of the bottom of the half with the pillow.
    fn pillow(&self) -> [f64; 3] {
        middle(self.head)
    }

    /// How high the bed is.
    fn height(&self) -> f64 {
        const HEIGHT: f64 = 0.5625;
        const STRAW_HEIGHT: f64 = 0.3125;
        if self.is_straw { STRAW_HEIGHT } else { HEIGHT }
    }

    fn lying_place(&self) -> [f64; 3] {
        let [x, y, z] = self.pillow();
        let height = if self.is_straw {
            LYING_HEIGHT_ON_STRAW
        } else {
            LYING_HEIGHT
        };
        [x, y + height, z]
    }
}

/// Why a player cannot sleep, as the key of the message.
type Refusal = &'static str;

/// Whether a player can come back at their bed.
enum Home {
    /// The chunks around it are not loaded yet.
    Loading,
    /// It is gone, or there is no room.
    Gone,
    At(Stand),
}

/// The middle of the bottom of a block.
fn middle((x, y, z): BlockPos) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]
}

fn is_near(position: [f64; 3], half: BlockPos) -> bool {
    let to = middle(half);
    let away = |axis: usize| (position[axis] - to[axis]).abs();
    away(0) <= NEAR_SIDEWAYS && away(1) <= NEAR_UPWARDS && away(2) <= NEAR_SIDEWAYS
}

/// Whether a monster of the given half width and height at `position` reaches
/// into the space around the pillow of `bed`.
fn threatens([x, y, z]: [f64; 3], (half_width, height): (f64, f64), bed: &Bed) -> bool {
    let [px, py, pz] = bed.pillow();
    (x - px).abs() < DANGER_SIDEWAYS + half_width
        && (z - pz).abs() < DANGER_SIDEWAYS + half_width
        && y < py + DANGER_UPWARDS
        && y + height > py - DANGER_UPWARDS
}

/// Whether players can sleep at this time.
fn is_dark(day_time: u64, is_raining: bool) -> bool {
    let dark = if is_raining { DARK_IN_RAIN } else { DARK };
    dark.contains(&(day_time % TICKS_PER_DAY))
}

/// How many of `players` have to sleep.
fn needed(players: usize, percentage: u32) -> usize {
    (players.saturating_mul(percentage as usize))
        .div_ceil(100)
        .max(1)
}

/// The block in a player's file; none if it is not in the world.
fn block_pos(tag: &Tag) -> Option<BlockPos> {
    let Tag::IntArray(at) = tag else {
        return None;
    };
    let &[x, y, z] = at.as_slice() else {
        return None;
    };
    in_world(middle((x, y, z))).then_some((x, y, z))
}

fn block_pos_tag((x, y, z): BlockPos) -> Tag {
    Tag::IntArray(vec![x, y, z])
}

/// The chunks that have to be loaded to look for a place around `bed`.
fn chunks_around((x, _, z): BlockPos) -> impl Iterator<Item = (i32, i32)> {
    /// The places are at most this many blocks away.
    const REACH: i32 = 2;
    let span = |at: i32| ((at - REACH) >> 4)..=((at + REACH) >> 4);
    span(x).flat_map(move |cx| span(z).map(move |cz| (cx, cz)))
}

/// A translated message above the hotbar, or in the chat.
fn message(key: &str, numbers: &[i32], above_hotbar: bool) -> Option<Packet> {
    let mut body = Vec::new();
    put_nbt_translate_with(key, numbers, &mut body).ok()?;
    body.push(u8::from(above_hotbar));
    Some(Packet {
        id: clientbound::SYSTEM_CHAT,
        body,
    })
}

impl Player {
    /// The bed the player comes back to, and the direction they looked in when
    /// they chose it.
    fn home(&self) -> Option<(BlockPos, f32)> {
        let tag = self.other_tags.get(RESPAWN_TAG)?;
        let is_here = matches!(tag.get("dimension"), Some(Tag::String(name)) if name == OVERWORLD);
        let is_forced = tag.get("forced").and_then(Tag::as_i32).unwrap_or(0) != 0;
        if !is_here || is_forced {
            return None;
        }
        let yaw = match tag.get("yaw") {
            Some(Tag::Float(yaw)) if yaw.is_finite() => *yaw,
            _ => 0.0,
        };
        Some((block_pos(tag.get("pos")?)?, yaw))
    }

    fn set_home(&mut self, bed: Option<BlockPos>) {
        let tags = Arc::make_mut(&mut self.other_tags);
        let Some(bed) = bed else {
            tags.remove(RESPAWN_TAG);
            return;
        };
        let home = [
            ("pos", block_pos_tag(bed)),
            ("yaw", Tag::Float(self.yaw)),
            ("pitch", Tag::Float(self.pitch)),
            ("dimension", Tag::String(OVERWORLD.to_owned())),
        ];
        let home = home.map(|(name, tag)| (name.to_owned(), tag));
        tags.insert(RESPAWN_TAG.to_owned(), Tag::Compound(home.into()));
    }

    /// Changes who is asleep, for the server and for the player's file.
    fn set_asleep(&mut self, asleep: Option<Asleep>) {
        self.asleep = asleep;
        let tags = Arc::make_mut(&mut self.other_tags);
        tags.remove(SLEEP_TIMER_TAG);
        match asleep {
            Some(asleep) => tags.insert(SLEEPING_TAG.to_owned(), block_pos_tag(asleep.bed)),
            None => tags.remove(SLEEPING_TAG),
        };
    }

    /// Reads from the player's file whether they were asleep.
    pub(super) fn restore_sleep(&mut self) {
        let asleep = Asleep::restored(&self.other_tags, self.position);
        self.set_asleep(asleep);
    }

    /// Whether the player is dead and waits for the chunk to come back in.
    pub(super) fn waits_for(&self, chunk: (i32, i32)) -> bool {
        self.revives_since.is_some()
            && self
                .home()
                .is_some_and(|(bed, _)| chunks_around(bed).any(|around| around == chunk))
    }

    /// Whether the client of somebody asleep has gone too far from the bed.
    pub(super) fn has_strayed(&self, position: [f64; 3]) -> bool {
        let away: f64 = (0..3)
            .map(|axis| (position[axis] - self.position[axis]).powi(2))
            .sum();
        away > STRAY * STRAY
    }
}

impl Game {
    /// The half of the bed for the feet of a player who sleeps.
    pub(super) fn foot_of_sleeper(&self, asleep: &Asleep) -> Option<BlockPos> {
        self.bed_at(asleep.bed).map(|bed| bed.foot)
    }

    /// The bed one half of which is at `pos`, if both are there.
    fn bed_at(&self, pos: BlockPos) -> Option<Bed> {
        let state = self.state_name_at(pos)?;
        let (base, props) = split_state(state);
        if !self.block_tags.contains("minecraft:beds", base) && base != STRAW {
            return None;
        }
        let towards = match prop(props, "facing")? {
            "north" => (0, -1),
            "south" => (0, 1),
            "west" => (-1, 0),
            "east" => (1, 0),
            _ => return None,
        };
        let is_head = prop(props, "part")? == "head";
        let step = if is_head { -1 } else { 1 };
        let other = (pos.0 + towards.0 * step, pos.1, pos.2 + towards.1 * step);
        let (other_base, other_props) = split_state(self.state_name_at(other)?);
        if other_base != base || prop(other_props, "facing") != prop(props, "facing") {
            return None;
        }
        if (prop(other_props, "part") == Some("head")) == is_head {
            return None;
        }
        let (head, foot) = if is_head { (pos, other) } else { (other, pos) };
        Some(Bed {
            head,
            foot,
            towards,
            is_straw: base == STRAW,
        })
    }

    /// Lies down in the clicked bed or says why not; `false` when there is no
    /// bed.
    pub(super) fn try_use_bed(&mut self, id: ConnectionId, action: &UseItemOn, base: &str) -> bool {
        if !self.block_tags.contains("minecraft:beds", base) && base != STRAW {
            return false;
        }
        // Half a bed takes the click and does nothing, and so does any other bed
        // for somebody who sleeps.
        let slept_in = self.players.get(&id).and_then(|player| player.asleep);
        let bed = self
            .bed_at(action.pos)
            .filter(|bed| slept_in.is_none_or(|own| own.bed == bed.head) || self.is_occupied(bed));
        if let Some(bed) = bed {
            if let Err(refusal) = self.lie_down(id, &bed) {
                self.tell(id, refusal, true);
            }
            if let Some(hand) = super::appearance::Hand::from_protocol(action.hand) {
                self.show_own_swing(id, hand);
            }
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.acknowledge(action.sequence);
        }
        true
    }

    /// Shows one player a message without numbers.
    fn tell(&self, id: ConnectionId, key: &str, above_hotbar: bool) {
        if let Some(player) = self.players.get(&id)
            && let Some(packet) = message(key, &[], above_hotbar)
        {
            player.handle.send(Outgoing::Packet(packet));
        }
    }

    /// Whether players can sleep now.
    fn is_dark_enough(&self) -> bool {
        self.weather.is_thundering() || is_dark(self.day_time, self.weather.is_raining())
    }

    fn lie_down(&mut self, id: ConnectionId, bed: &Bed) -> Result<(), Refusal> {
        let Some(player) = self.players.get(&id) else {
            return Ok(());
        };
        let position = player.position;
        let creative = player.game_mode == GameMode::Creative;
        if self.is_occupied(bed) {
            return Err("block.minecraft.bed.occupied");
        }
        if !is_near(position, bed.head) && !is_near(position, bed.foot) {
            return Err("block.minecraft.bed.too_far_away");
        }
        if self.is_covered(bed.head) || self.is_covered(bed.foot) {
            return Err("block.minecraft.bed.obstructed");
        }
        if !bed.is_straw {
            self.choose_home(id, bed.head);
        }
        if !self.is_dark_enough() {
            return Err("block.minecraft.bed.no_sleep");
        }
        if !creative && self.is_in_danger(bed) {
            return Err("block.minecraft.bed.not_safe");
        }
        self.fall_asleep(id, bed);
        Ok(())
    }

    fn is_occupied(&self, bed: &Bed) -> bool {
        self.state_name_at(bed.head)
            .is_some_and(|state| prop(split_state(state).1, "occupied") == Some("true"))
    }

    /// Whether the block above takes the breath of somebody in the bed.
    fn is_covered(&self, (x, y, z): BlockPos) -> bool {
        self.state_name_at((x, y + 1, z))
            .is_some_and(|state| super::harm::suffocates(state, &self.block_tags))
    }

    /// Whether a monster reaches into the space around the pillow.
    fn is_in_danger(&self, bed: &Bed) -> bool {
        self.monsters
            .values()
            .any(|monster| threatens(monster.position, monster.bounds(), bed))
    }

    /// Makes a bed the place a player comes back to, and tells them if it was
    /// not before.
    fn choose_home(&mut self, id: ConnectionId, bed: BlockPos) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let is_new = player.home().is_none_or(|(home, _)| home != bed);
        player.set_home(Some(bed));
        self.note_player_change(id);
        if is_new {
            self.tell(id, "block.minecraft.set_spawn", false);
        }
    }

    fn fall_asleep(&mut self, id: ConnectionId, bed: &Bed) {
        self.cancel_dig(id);
        self.stop_using(id);
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.set_asleep(Some(Asleep {
            bed: bed.head,
            ticks: 0,
            gets_up: false,
        }));
        player.statistics.time_since_rest = 0;
        player.sprinting = false;
        let turns = [player.yaw, player.pitch].map(Turn::To);
        self.teleport_player(id, bed.lying_place(), turns);
        if let Some(player) = self.players.get_mut(&id) {
            player.pitch = 0.0;
        }
        self.note_player_change(id);
        if self.sleep_share() > EVERYBODY {
            self.tell(id, "sleep.not_possible", true);
        }
        self.announce_sleepers();
        self.set_occupied(bed, true);
    }

    fn set_occupied(&mut self, bed: &Bed, occupied: bool) {
        let occupied = if occupied { "true" } else { "false" };
        for half in [bed.foot, bed.head] {
            let next = self.state_name_at(half).and_then(|state| {
                let (base, props) = split_state(state);
                let next = with_props(base, props, &[("occupied", occupied)]);
                self.source.tables.state(&next).ok().map(|state| state.id)
            });
            if let Some(next) = next {
                self.set_block(half, next);
            }
        }
    }

    /// Players who count for skipping the night, and those of them asleep.
    fn sleepers(&self) -> (usize, usize) {
        let counts = |player: &&Player| player.game_mode != GameMode::Spectator;
        let players = self.players.values().filter(counts);
        players.fold((0, 0), |(all, asleep), player| {
            (all + 1, asleep + usize::from(player.asleep.is_some()))
        })
    }

    /// How many of a hundred players have to sleep; more than all of them if
    /// the night cannot be skipped.
    fn sleep_share(&self) -> u32 {
        self.game_rules.count(GameRule::PlayersSleepingPercentage)
    }

    /// Tells everybody how many sleep, after that changed.
    pub(super) fn announce_sleepers(&self) {
        let (all, asleep) = self.sleepers();
        let share = self.sleep_share();
        let needed = needed(all, share);
        if share > EVERYBODY {
            return;
        }
        let packet = if asleep >= needed {
            message("sleep.skipping_night", &[], true)
        } else {
            let numbers = [asleep, needed].map(|number| number as i32);
            message("sleep.players_sleeping", &numbers, true)
        };
        if let Some(packet) = packet {
            self.broadcast(packet);
        }
    }

    /// Wakes a player who is asleep and tells everybody.
    pub(super) fn wake(&mut self, id: ConnectionId) {
        if self.get_up(id) {
            self.announce_sleepers();
        }
    }

    /// Takes a player out of their bed; `false` when they were not asleep.
    pub(super) fn get_up(&mut self, id: ConnectionId) -> bool {
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        let Some(asleep) = player.asleep else {
            return false;
        };
        player.set_asleep(None);
        let (entity_id, yaw, lying) = (player.entity_id, player.yaw, player.position);
        self.note_player_change(id);
        let mut body = Vec::with_capacity(6);
        put_varint(entity_id as u32, &mut body);
        body.push(ANIMATION_WAKE);
        let animate = Arc::new(Packet {
            id: clientbound::ANIMATE,
            body,
        });
        self.send_about(id, entity_id, &animate, true);

        let taken = |other: &Player| other.asleep.is_some_and(|other| other.bed == asleep.bed);
        let bed = self
            .bed_at(asleep.bed)
            .filter(|_| !self.players.values().any(taken));
        let Some(bed) = bed else {
            self.teleport_player(id, lying, [Turn::To(yaw), Turn::To(0.0)]);
            return true;
        };
        let stand = self
            .stand_beside(&bed, yaw)
            .unwrap_or_else(|| stand::on_pillow(&bed));
        self.teleport_player(id, stand.position, [Turn::To(stand.yaw), Turn::To(0.0)]);
        if bed.is_straw {
            self.fall_apart(&bed);
        } else {
            self.set_occupied(&bed, false);
        }
        true
    }

    fn stand_beside(&self, bed: &Bed, yaw: f32) -> Option<Stand> {
        let state_at = |x, y, z| self.state_name_at((x, y, z));
        stand::beside(bed, yaw, &self.block_tags, state_at)
    }

    /// A bed of straw does not outlast its first sleeper.
    fn fall_apart(&mut self, bed: &Bed) {
        self.play_block_sound(
            "minecraft:block.straw_bed.break_leave",
            bed.head,
            1.0,
            1.0,
            None,
        );
        self.set_occupied(bed, false);
        if let Some(state) = self.store.block(bed.foot.0, bed.foot.1, bed.foot.2) {
            self.broadcast_level_event(EVENT_BLOCK_FALLS_APART, bed.foot, state as i32, false);
        }
        let air = self.source.tables.air_state();
        for half in [bed.foot, bed.head] {
            self.set_block(half, air);
        }
    }

    /// Wakes who can sleep no longer, and skips the night once enough players
    /// have slept for long enough.
    pub(super) fn tick_sleep(&mut self) {
        for player in self.players.values_mut() {
            if player.asleep.is_none() {
                player.statistics.stay_awake();
            }
        }
        if self.players.values().all(|player| player.asleep.is_none()) {
            return;
        }
        let dark = self.is_dark_enough();
        let mut waking = Vec::new();
        let mut deep = 0;
        for (&id, player) in &mut self.players {
            let Some(asleep) = &mut player.asleep else {
                continue;
            };
            asleep.ticks = (asleep.ticks + 1).min(DEEP_SLEEP_TICKS);
            let is_deep = asleep.ticks >= DEEP_SLEEP_TICKS;
            deep += usize::from(is_deep && player.game_mode != GameMode::Spectator);
            waking.push((id, *asleep));
        }
        let (all, _) = self.sleepers();
        if deep >= needed(all, self.sleep_share()) {
            if self.game_rules.is_on(GameRule::AdvanceTime) {
                self.day_time = (self.day_time / TICKS_PER_DAY + 1) * TICKS_PER_DAY;
                self.tell_time();
            }
            if self.game_rules.is_on(GameRule::AdvanceWeather) {
                self.weather.wake_up();
            }
            for (id, _) in waking {
                self.bring_gifts(id);
                self.get_up(id);
            }
            return;
        }
        for (id, asleep) in waking {
            let is_loaded = chunks_around(asleep.bed).all(|chunk| self.store.is_loaded(chunk));
            let wakes = asleep.gets_up || !dark || self.bed_at(asleep.bed).is_none();
            if is_loaded && wakes {
                self.wake(id);
            }
        }
    }

    /// Where a dead player comes back who chose a bed: `Err` while its chunks
    /// are loading, `Ok(None)` when it is the world's spawn.
    pub(super) fn come_home(&mut self, id: ConnectionId) -> Result<Option<Stand>, ()> {
        let Some(player) = self.players.get(&id) else {
            return Ok(None);
        };
        let Some((bed, yaw)) = player.home() else {
            return Ok(None);
        };
        match self.look_home(bed, yaw) {
            Home::At(stand) => Ok(Some(stand)),
            Home::Loading => {
                let since = player.revives_since.unwrap_or(self.tick);
                // Better the world's spawn than no way back at all.
                if self.tick - since > REVIVAL_PATIENCE {
                    return Ok(None);
                }
                for chunk in chunks_around(bed) {
                    self.store.request(chunk);
                }
                if let Some(player) = self.players.get_mut(&id) {
                    player.revives_since = Some(since);
                }
                Err(())
            }
            Home::Gone => {
                if let Some(player) = self.players.get_mut(&id) {
                    player.set_home(None);
                    let mut body = vec![EVENT_NO_RESPAWN_BLOCK];
                    body.extend(0.0_f32.to_be_bytes());
                    player.handle.send(Outgoing::Packet(Packet {
                        id: clientbound::GAME_EVENT,
                        body,
                    }));
                }
                self.note_player_change(id);
                Ok(None)
            }
        }
    }

    /// Brings back who waited for the chunks around their bed.
    pub(super) fn tick_revivals(&mut self) {
        let waiting: Vec<ConnectionId> = self
            .players
            .iter()
            .filter(|(_, player)| player.revives_since.is_some())
            .map(|(&id, _)| id)
            .collect();
        for id in waiting {
            self.respawn_player(id);
        }
    }

    fn look_home(&self, bed: BlockPos, yaw: f32) -> Home {
        if !chunks_around(bed).all(|chunk| self.store.is_loaded(chunk)) {
            return Home::Loading;
        }
        self.bed_at(bed)
            .filter(|found| found.head == bed)
            .and_then(|bed| self.stand_beside(&bed, yaw))
            .map_or(Home::Gone, Home::At)
    }
}

#[cfg(test)]
mod tests;
