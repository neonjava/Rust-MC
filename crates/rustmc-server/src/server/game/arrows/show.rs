//! What players are told about arrows.
//!
//! Why: clients draw the flight themselves, so they need the start and every
//! turn, but no message each tick.
//! Done: arrows that come into view and leave it, the trail of a critical one,
//! being stuck, and who picked it up.
//!
//! Sources: packets of the official Java 26.3 server (docs/provenance/bows.md).

use std::sync::Arc;

use super::{Arrow, Kept};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::{
    EntitySpawnFields, METADATA_TERMINATOR, RemoveEntitiesPacket, SpawnEntityPacket, angle_to_byte,
};
use crate::server::connection::Outgoing;
use crate::server::game::Game;
use crate::server::game::combat::entity_motion_packet;
use crate::server::game::effects::{Particle, SOLID};
use crate::storage::arrows::SavedArrow;

/// Entity data of an arrow: a byte whose first bit is the critical trail,
/// whether it is stuck, and the colour of the swirls behind it.
const FLAGS: u8 = 8;
const IS_STUCK: u8 = 10;
const COLOR: u8 = 11;
const TYPE_BYTE: u8 = 0;
const TYPE_VARINT: u8 = 1;
const TYPE_BOOLEAN: u8 = 8;
/// `Entity Position Sync` with a straight way.
const PATH_LINEAR: u32 = 0;

fn spawn_packet(arrow: &Arrow, entity_type: i32) -> Option<Packet> {
    let shooter = arrow.shooter.as_ref();
    let spawn = SpawnEntityPacket::new(EntitySpawnFields {
        entity_id: arrow.entity_id,
        uuid: arrow.uuid(),
        entity_type,
        position: arrow.position(),
        pitch: angle_to_byte(f64::from(arrow.is.pitch)),
        yaw: angle_to_byte(f64::from(arrow.is.yaw)),
        head_yaw: 0,
        data: shooter.map_or(0, |shooter| shooter.entity_id),
    })
    .ok()?
    .with_velocity(arrow.is.placed.velocity);
    let mut body = Vec::new();
    spawn.encode_payload(&mut body);
    Some(Packet {
        id: clientbound::ADD_ENTITY,
        body,
    })
}

fn data_packet(arrow: &Arrow) -> Packet {
    let mut body = Vec::with_capacity(12);
    put_varint(arrow.entity_id as u32, &mut body);
    body.extend([FLAGS, TYPE_BYTE, u8::from(arrow.is.is_critical)]);
    body.extend([IS_STUCK, TYPE_BOOLEAN, u8::from(arrow.is.is_stuck)]);
    if let Some((effect, _)) = arrow.effect
        && let Particle::Swirl(color) = effect.particle()
    {
        body.extend([COLOR, TYPE_VARINT]);
        put_varint(SOLID | color, &mut body);
    }
    body.push(METADATA_TERMINATOR);
    Packet {
        id: clientbound::SET_ENTITY_DATA,
        body,
    }
}

/// Where something that flies is, and where it points.
pub(in crate::server::game) fn position_packet(
    entity_id: i32,
    position: [f64; 3],
    (yaw, pitch): (f32, f32),
) -> Packet {
    let mut body = Vec::with_capacity(40);
    put_varint(entity_id as u32, &mut body);
    put_varint(PATH_LINEAR, &mut body);
    for part in position {
        body.extend(part.to_be_bytes());
    }
    body.extend(yaw.to_be_bytes());
    body.extend(pitch.to_be_bytes());
    body.push(0);
    Packet {
        id: clientbound::ENTITY_POSITION_SYNC,
        body,
    }
}

fn remove_packet(entity_id: i32) -> Packet {
    let mut body = Vec::new();
    RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
    Packet {
        id: clientbound::REMOVE_ENTITIES,
        body,
    }
}

impl Game {
    /// The entity type that `item` flies as, if it is an arrow.
    pub(in crate::server::game) fn arrow_type(&self, item: &str) -> Option<i32> {
        let kind = SavedArrow::kind_of(item)?;
        self.ids.entity_type_id(kind)?.try_into().ok()
    }

    /// Takes an arrow that is gone from everybody's view.
    pub(super) fn hide_arrow(&mut self, entity_id: i32) {
        let packet = Arc::new(remove_packet(entity_id));
        for viewer in self.players.values_mut() {
            if viewer.seen.remove(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Shows how a player picks an arrow up.
    pub(super) fn show_taken(&self, entity_id: i32, taker: i32) {
        let mut body = Vec::new();
        for number in [entity_id as u32, taker as u32, 1] {
            put_varint(number, &mut body);
        }
        let packet = Arc::new(Packet {
            id: clientbound::TAKE_ITEM_ENTITY,
            body,
        });
        for viewer in self.players.values() {
            if viewer.seen.contains(&entity_id) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Tells everybody who sees an arrow what is new about it.
    pub(super) fn show_arrow(&mut self, arrow: &mut Arrow) {
        let entity_type = self.arrow_type(arrow.is.stack.item());
        let (id, chunk) = (arrow.entity_id, arrow.chunk());
        let mut news = Vec::new();
        if std::mem::take(&mut arrow.moved) {
            let velocity = arrow.is.placed.velocity;
            news.push(Arc::new(position_packet(
                id,
                arrow.position(),
                (arrow.is.yaw, arrow.is.pitch),
            )));
            news.push(Arc::new(entity_motion_packet(id, velocity)));
        }
        if std::mem::take(&mut arrow.changed) {
            news.push(Arc::new(data_packet(arrow)));
        }
        for viewer in self.players.values_mut() {
            let visible = viewer.view.has_sent(chunk);
            let known = viewer.seen.contains(&id);
            if visible && !known {
                let Some(spawn) = entity_type.and_then(|kind| spawn_packet(arrow, kind)) else {
                    continue;
                };
                viewer.handle.send(Outgoing::Packet(spawn));
                if arrow.is.is_critical || arrow.is.is_stuck || arrow.effect.is_some() {
                    viewer.handle.send(Outgoing::Packet(data_packet(arrow)));
                }
                viewer.seen.insert(id);
            } else if !visible && known {
                viewer.seen.remove(&id);
                viewer.handle.send(Outgoing::Packet(remove_packet(id)));
            } else if visible {
                for packet in &news {
                    viewer.handle.send(Outgoing::Shared(Arc::clone(packet)));
                }
            }
        }
    }
}
