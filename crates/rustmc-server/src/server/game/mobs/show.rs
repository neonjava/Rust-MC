//! What those who see a mob or a player are told of where it is.
//!
//! Why: the whole position of every mob in every tick was nine tenths of what a
//! player near a farm received.
//! Done: short moves every third tick from its first on, every second for players, and in each
//! tick of a push, turns of body and head by themselves, whole positions after a long way
//! and from time to time, and the speed after a blow or a push. Viewers who come later are
//! shown the place the others know, so that the short moves fit for all of them.
//! What happens to a mob between two ticks is told before its next step.
//! TODO: nothing known. The official server also sends the speed with every plain step; that
//! is left out on purpose, since nobody sees a difference.
//!
//! Sources: the layout of the packets from minecraft.wiki `Java Edition
//! protocol/Packets`; when each is sent from recordings of the official 26.3
//! server, whose bytes the tests use (docs/provenance/mob-behaviour.md and visible-players.md).

use std::collections::HashMap;
use std::sync::Arc;

use super::super::Player;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::velocity::put_velocity;
use crate::protocol::entity_spawn::{RemoveEntitiesPacket, angle_to_byte};
use crate::server::connection::{ConnectionId, Outgoing};

/// When the moves of something are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Beat {
    /// Ticks between two reports, unless something hit or pushed it.
    every: u64,
    /// After how many reports the whole position is told again, if ever.
    whole_after: Option<u32>,
}

const OF_MOBS: Beat = Beat {
    every: 3,
    whole_after: Some(400),
};
const OF_PLAYERS: Beat = Beat {
    every: 2,
    whole_after: None,
};
/// Parts of a block in which moves are counted.
const UNITS: f64 = 4096.0;
/// The number of steps begins at this bit of the properties of a move; the one
/// below it says that the mob stands on the ground.
const STEPS_SHIFT: u32 = 1;
/// The kind of a whole position that lists places with their ticks.
const PATH_STEPPED: u32 = 1;

/// How a mob stands now.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) struct Pose {
    pub entity_id: i32,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head: f32,
    pub on_ground: bool,
    /// Whether viewers are told its speed with every move, so that they see it glide
    /// on between two reports.
    pub glides: bool,
}

/// What viewers know of a mob.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::server::game) struct Told {
    place: [i64; 3],
    pub yaw: u8,
    pub pitch: u8,
    pub head: u8,
    on_ground: bool,
    velocity: [f64; 3],
    beat: Beat,
    /// The tick in which it came, from which the reports are counted, and that of the last one.
    since: u64,
    at: u64,
    /// Reports since the last whole position.
    reports: u32,
}

/// Whether viewers hear of a mob before it is its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Hurry {
    None,
    /// They are told something else about it, and get its place with that.
    Changed,
    /// It was struck, pushed or leapt: they also get its speed.
    Jolted,
}

impl Hurry {
    /// That of a mob that was `jolted`, or of which something else `changed`.
    pub fn of(jolted: bool, changed: bool) -> Self {
        match (jolted, changed) {
            (true, _) => Self::Jolted,
            (false, true) => Self::Changed,
            (false, false) => Self::None,
        }
    }
}

/// When in a tick viewers are told of mobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Pass {
    /// Before they step: only of what players, arrows and others did to them since their last
    /// step, with the place where that happened.
    BeforeSteps,
    AfterSteps,
}

impl Pass {
    /// Whether it is the turn of a mob that `is_changed` or not.
    pub fn tells(self, is_changed: bool) -> bool {
        is_changed || self == Self::AfterSteps
    }

    /// The tick of the last step that viewers are told of in `tick`.
    pub fn tick(self, tick: u64) -> u64 {
        match self {
            Self::BeforeSteps => tick.saturating_sub(1),
            Self::AfterSteps => tick,
        }
    }
}

/// Adds the entity data to the `news` of a mob, which come before the turn of its head.
pub(in crate::server::game) fn put_before_head(news: &mut Vec<Packet>, data: Packet) {
    let turns = |packet: &Packet| packet.id == clientbound::ROTATE_HEAD;
    let at = news.iter().position(turns).unwrap_or(news.len());
    news.insert(at, data);
}

fn units(position: [f64; 3]) -> [i64; 3] {
    position.map(|part| (part * UNITS).round() as i64)
}

fn angle(degrees: f32) -> u8 {
    angle_to_byte(f64::from(degrees))
}

/// A short move of something that does not turn, by so many parts of a block in so many
/// ticks; `None` for one that is too long to be told like that.
pub(in crate::server::game) fn step_packet(
    entity_id: i32,
    way: [i64; 3],
    ticks: u32,
    on_ground: bool,
) -> Option<Packet> {
    let [Ok(x), Ok(y), Ok(z)] = way.map(i16::try_from) else {
        return None;
    };
    let mut body = Vec::with_capacity(16);
    put_varint(entity_id as u32, &mut body);
    put_varint(1 << STEPS_SHIFT | u32::from(on_ground), &mut body);
    put_varint(ticks, &mut body);
    for part in [x, y, z] {
        body.extend(part.to_be_bytes());
    }
    Some(Packet {
        id: clientbound::MOVE_ENTITY_POS,
        body,
    })
}

impl Told {
    pub fn new(pose: &Pose, tick: u64) -> Self {
        Self::with(OF_MOBS, pose, tick)
    }

    pub fn of_player(pose: &Pose, tick: u64) -> Self {
        Self::with(OF_PLAYERS, pose, tick)
    }

    fn with(beat: Beat, pose: &Pose, tick: u64) -> Self {
        Self {
            beat,
            place: units(pose.position),
            yaw: angle(pose.yaw),
            pitch: angle(pose.pitch),
            head: angle(pose.head),
            on_ground: pose.on_ground,
            velocity: pose.velocity,
            since: tick,
            at: tick,
            reports: 0,
        }
    }

    /// The place viewers know.
    pub fn position(&self) -> [f64; 3] {
        self.place.map(|part| part as f64 / UNITS)
    }

    /// What to tell viewers in `tick`, which is not every one without a `hurry`.
    pub fn news(&mut self, pose: &Pose, tick: u64, hurry: Hurry) -> Vec<Packet> {
        let age = tick.saturating_sub(self.since);
        let jolted = hurry == Hurry::Jolted;
        if hurry == Hurry::None && !age.is_multiple_of(self.beat.every) {
            return Vec::new();
        }
        let ticks = tick.saturating_sub(self.at).clamp(1, self.beat.every) as u32;
        self.at = tick;
        self.reports = self.reports.saturating_add(1);
        let mut packets = Vec::new();
        let packet = |id, write: &dyn Fn(&mut Vec<u8>)| {
            let mut body = Vec::with_capacity(16);
            put_varint(pose.entity_id as u32, &mut body);
            write(&mut body);
            Packet { id, body }
        };
        if jolted || pose.glides && pose.velocity != self.velocity {
            self.velocity = pose.velocity;
            packets.push(packet(clientbound::SET_ENTITY_MOTION, &|body| {
                put_velocity(pose.velocity, body);
            }));
        }

        let place = units(pose.position);
        let way: [i64; 3] = std::array::from_fn(|axis| place[axis] - self.place[axis]);
        let (yaw, pitch) = (angle(pose.yaw), angle(pose.pitch));
        let turned = (yaw, pitch) != (self.yaw, self.pitch);
        let moved = way != [0; 3];
        let short = way.map(i16::try_from);
        let is_due = self
            .beat
            .whole_after
            .is_some_and(|after| self.reports > after);
        let landed = pose.on_ground != self.on_ground;
        if let [Ok(x), Ok(y), Ok(z)] = short
            && !(moved && is_due)
            && !landed
        {
            let step = |body: &mut Vec<u8>| {
                put_varint(1 << STEPS_SHIFT | u32::from(pose.on_ground), body);
                put_varint(ticks, body);
                for part in [x, y, z] {
                    body.extend(part.to_be_bytes());
                }
            };
            if moved && turned {
                packets.push(packet(clientbound::MOVE_ENTITY_POS_ROT, &|body| {
                    step(body);
                    body.extend([yaw, pitch]);
                }));
            } else if moved {
                packets.push(packet(clientbound::MOVE_ENTITY_POS, &step));
            } else if turned {
                packets.push(packet(clientbound::MOVE_ENTITY_ROT, &|body| {
                    body.extend([u8::from(pose.on_ground), yaw, pitch]);
                }));
            }
        } else {
            packets.push(packet(clientbound::ENTITY_POSITION_SYNC, &|body| {
                put_varint(PATH_STEPPED, body);
                put_varint(1, body);
                for part in pose.position {
                    body.extend(part.to_be_bytes());
                }
                put_varint(ticks, body);
                for part in [pose.yaw, pose.pitch] {
                    body.extend(part.to_be_bytes());
                }
                body.push(u8::from(pose.on_ground));
            }));
            self.reports = 0;
        }
        let head = angle(pose.head);
        if head != self.head {
            packets.push(packet(clientbound::ROTATE_HEAD, &|body| body.push(head)));
        }
        self.place = place;
        (self.yaw, self.pitch, self.head) = (yaw, pitch, head);
        self.on_ground = pose.on_ground;
        packets
    }
}

/// Tells everyone about the mob `entity_id` at `position`, which is seen from `range`
/// blocks away: its `news` to who knows it, `spawn` to who does not see it yet, and that it
/// is gone to who no longer does.
pub(in crate::server::game) fn show(
    players: &mut HashMap<ConnectionId, Player>,
    entity_id: i32,
    (position, range): ([f64; 3], f64),
    news: &[Arc<Packet>],
    spawn: impl Fn() -> Vec<Packet>,
) {
    let mut look: Option<Vec<Arc<Packet>>> = None;
    for viewer in players.values_mut() {
        let visible = viewer.is_shown(position, range);
        let known = viewer.seen.contains(&entity_id);
        let packets = match (visible, known) {
            (true, true) => news,
            (true, false) => {
                viewer.seen.insert(entity_id);
                let look = look.get_or_insert_with(|| spawn().into_iter().map(Arc::new).collect());
                viewer.handle.send(Outgoing::Together(look.clone()));
                continue;
            }
            (false, true) => {
                viewer.seen.remove(&entity_id);
                let mut body = Vec::new();
                RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
                let id = clientbound::REMOVE_ENTITIES;
                viewer.handle.send(Outgoing::Packet(Packet { id, body }));
                continue;
            }
            (false, false) => continue,
        };
        for packet in packets {
            viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(position: [f64; 3]) -> Pose {
        Pose {
            entity_id: 39,
            position,
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            head: 0.0,
            on_ground: true,
            glides: false,
        }
    }

    fn ids(packets: &[Packet]) -> Vec<u32> {
        packets.iter().map(|packet| packet.id).collect()
    }

    #[test]
    fn moves_are_the_bytes_the_official_server_sent() {
        // 39: a step in three ticks of -1217/4096 and -1161/4096.
        let mut told = Told::new(&pose([0.0; 3]), 0);
        let mut next = pose([-1217.0 / UNITS, 0.0, -1161.0 / UNITS]);
        let packets = told.news(&next, 3, Hurry::None);
        assert_eq!(ids(&packets), [clientbound::MOVE_ENTITY_POS]);
        let sent = [0x27, 0x03, 0x03, 0xfb, 0x3f, 0x00, 0x00, 0xfb, 0x77];
        assert_eq!(packets[0].body, sent);

        next.position[0] += -1091.0 / UNITS;
        next.position[2] += -755.0 / UNITS;
        next.yaw = angle_of(0x5e);
        let packets = told.news(&next, 6, Hurry::None);
        assert_eq!(ids(&packets), [clientbound::MOVE_ENTITY_POS_ROT]);
        let sent = [
            0x27, 0x03, 0x03, 0xfb, 0xbd, 0x00, 0x00, 0xfd, 0x0d, 0x5e, 0x00,
        ];
        assert_eq!(packets[0].body, sent);
    }

    fn angle_of(byte: u8) -> f32 {
        f32::from(byte) * 360.0 / 256.0
    }

    #[test]
    fn moves_are_counted_from_when_it_came() {
        let mut told = Told::new(&pose([0.0; 3]), 100);
        let mut now = pose([0.0; 3]);
        let told_at: Vec<u64> = (101..111)
            .filter(|tick| {
                now.position[0] += 0.1;
                !told.news(&now, *tick, Hurry::None).is_empty()
            })
            .collect();
        assert_eq!(told_at, [103, 106, 109]);
    }

    #[test]
    fn players_are_told_every_second_tick_and_only_mobs_whole_again() {
        let start = pose([0.0; 3]);
        let whole_at = |mut told: Told| -> Vec<u64> {
            let mut now = start;
            (1..=2_500)
                .filter(|tick| {
                    now.position[0] += 0.1;
                    let news = told.news(&now, *tick, Hurry::None);
                    ids(&news).contains(&clientbound::ENTITY_POSITION_SYNC)
                })
                .collect()
        };
        // The official server told them 1,203 ticks apart.
        assert_eq!(whole_at(Told::new(&start, 0)), [1_203, 2_406]);
        assert!(whole_at(Told::of_player(&start, 0)).is_empty());

        // A step of a player who walks, as the official server sent it.
        let mut told = Told::of_player(&start, 0);
        let walked = pose([-1768.0 / UNITS, 0.0, 0.0]);
        assert!(told.news(&walked, 1, Hurry::None).is_empty());
        let packets = told.news(&walked, 2, Hurry::None);
        assert_eq!(ids(&packets), [clientbound::MOVE_ENTITY_POS]);
        assert_eq!(packets[0].body[1..], [3, 2, 0xf9, 0x18, 0, 0, 0, 0]);
    }

    #[test]
    fn a_mob_that_stands_costs_nothing_and_its_head_little() {
        let mut told = Told::new(&pose([1.5; 3]), 0);
        let mut now = pose([1.5; 3]);
        assert!((1..40).all(|tick| told.news(&now, tick, Hurry::None).is_empty()));
        now.head = 90.0;
        assert_eq!(
            ids(&told.news(&now, 42, Hurry::None)),
            [clientbound::ROTATE_HEAD]
        );
        now.pitch = -10.0;
        let packets = told.news(&now, 45, Hurry::None);
        assert_eq!(ids(&packets), [clientbound::MOVE_ENTITY_ROT]);
    }

    #[test]
    fn viewers_never_drift_from_the_mob() {
        let mut told = Told::new(&pose([0.1, 64.0, -0.3]), 0);
        let mut seen = told.position();
        for tick in 1..1_000_u64 {
            let far = tick as f64 * 0.0877;
            let now = pose([0.1 + far, 64.0, -0.3 - far]);
            for packet in told.news(&now, tick, Hurry::None) {
                if packet.id == clientbound::ENTITY_POSITION_SYNC {
                    let part =
                        |at: usize| f64::from_be_bytes(packet.body[at..at + 8].try_into().unwrap());
                    seen = [part(3), part(11), part(19)];
                } else {
                    let part =
                        |at: usize| i16::from_be_bytes([packet.body[at], packet.body[at + 1]]);
                    let by = [part(3), part(5), part(7)].map(f64::from);
                    seen = std::array::from_fn(|axis| {
                        ((seen[axis] * UNITS).round() + by[axis]) / UNITS
                    });
                }
                let off = seen[0] - now.position[0];
                assert!(off.abs() < 1.0 / UNITS, "{tick}: {off}");
            }
        }
    }

    #[test]
    fn the_speed_of_one_that_glides_is_told_with_its_moves() {
        let mut bird = pose([0.0, 80.0, 0.0]);
        let mut told = Told::new(&bird, 0);
        for (tick, glides) in [(3, false), (6, true)] {
            bird.position[0] += 0.5;
            bird.velocity[0] += 0.5;
            bird.glides = glides;
            let mut expected = vec![clientbound::MOVE_ENTITY_POS];
            if glides {
                expected.insert(0, clientbound::SET_ENTITY_MOTION);
            }
            assert_eq!(ids(&told.news(&bird, tick, Hurry::None)), expected);
        }
        // The same speed is not told again.
        assert!(ids(&told.news(&bird, 9, Hurry::None)).is_empty());
    }

    #[test]
    fn a_blow_is_told_at_once_and_a_long_way_in_whole() {
        let mut told = Told::new(&pose([0.0; 3]), 0);
        let mut now = pose([0.0, 0.36, 0.4]);
        assert!(told.news(&now, 1, Hurry::None).is_empty());
        let motion = clientbound::SET_ENTITY_MOTION;
        let packets = told.news(&now, 1, Hurry::Changed);
        assert_eq!(ids(&packets), [clientbound::MOVE_ENTITY_POS]);
        now.position[0] += 0.1;
        let packets = told.news(&now, 1, Hurry::Jolted);
        assert_eq!(ids(&packets), [motion, clientbound::MOVE_ENTITY_POS]);
        assert_eq!(packets[1].body[2], 1, "after one tick");
        now.position[0] = 9.0;
        let packets = told.news(&now, 3, Hurry::None);
        assert_eq!(ids(&packets), [clientbound::ENTITY_POSITION_SYNC]);
    }
}
