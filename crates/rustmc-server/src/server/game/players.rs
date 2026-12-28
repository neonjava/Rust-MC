//! Players seeing each other: the tab list, player entities that appear and
//! disappear with each viewer's loaded chunks, and their movement.
//!
//! Why: multiplayer needs every client to know who is online and where the
//! players it can see are; the game loop is the only place that knows both.
//! Done: Player Info Update for every player (the joining one included) and
//! Player Info Remove on leaving, with a line in the chat; a player's entity is spawned for a viewer
//! while the viewer has the chunk it stands in and removed otherwise;
//! moves told every second tick (`mobs::show`). All of it goes by chunk, so a
//! crowd costs little. Only spectators are told of spectators. The latency in
//! the tab list is told every half a minute. Poses, swings, equipment and skin
//! layers are in `appearance`.
//! TODO: the old name of a player who changed it, in the line about joining.
//!
//! Sources: minecraft.wiki `Java Edition protocol/Packets` for 26.3, protocol
//! 777 (Player Info Update, Player Info Remove, Spawn Entity, Remove Entities,
//! Teleport Entity `entity_position_sync`, Set Head Rotation); packet ids are
//! checked against the official packet report in `java_packets` tests.

use std::collections::HashMap;
use std::sync::Arc;

use super::mobs::{Hurry, Pose, Told};
use super::{Game, Player};
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::net::identity::GameProfile;
use crate::protocol::chat::player_notice;
use crate::protocol::entity_spawn::{EntitySpawnAngles, RemoveEntitiesPacket, SpawnEntityPacket};
use crate::protocol::player_info::{
    ChatSessionData, GameMode as InfoGameMode, PlayerInfoAction, PlayerInfoEntry,
    PlayerInfoUpdatePacket, ProfileProperty,
};
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::join::GameMode;
use crate::server::world::view::chunk_of;

/// The registry name of the player entity type.
pub const PLAYER_ENTITY_TYPE: &str = "minecraft:player";

/// Player Info Update actions sent for a new player: added, game mode,
/// listed in the tab list and latency.
const JOIN_ACTIONS: u8 = PlayerInfoAction::ADD_PLAYER
    | PlayerInfoAction::INITIALIZE_CHAT
    | PlayerInfoAction::UPDATE_GAME_MODE
    | PlayerInfoAction::UPDATE_LISTED
    | PlayerInfoAction::UPDATE_LATENCY;

/// Ticks between two updates of the latency of everybody, measured on the official server.
pub(super) const LATENCY_INTERVAL_TICKS: u64 = 601;

/// What the chat says when a player comes or goes, as keys the client
/// translates.
const JOINED: &str = "multiplayer.player.joined";
const LEFT: &str = "multiplayer.player.left";

fn shown_latency(player: &Player) -> i32 {
    i32::try_from(player.keepalive.latency_ms()).unwrap_or(i32::MAX)
}

fn notice(text: &str, profile: &GameProfile) -> Option<Packet> {
    let body = player_notice(text, &profile.name, &profile.uuid).ok()?;
    Some(Packet {
        id: clientbound::SYSTEM_CHAT,
        body,
    })
}

impl Game {
    /// The tab-list entry for one player.
    fn info_entry(&self, id: ConnectionId) -> Option<PlayerInfoEntry> {
        let player = self.players.get(&id)?;
        let properties = player
            .profile
            .properties
            .iter()
            .map(|p| match &p.signature {
                Some(signature) => ProfileProperty::signed(&p.name, &p.value, signature),
                None => ProfileProperty::unsigned(&p.name, &p.value),
            })
            .collect();
        let game_mode = InfoGameMode::from_id(player.game_mode as i32).ok()?;
        let mut entry = PlayerInfoEntry::new(player.profile.uuid, &player.profile.name)
            .with_properties(properties)
            .with_game_mode(game_mode)
            .with_listed(true)
            .with_latency(shown_latency(player));
        // A key that has ended is of no use to anybody.
        entry.chat_session = player
            .chat_session
            .as_ref()
            .filter(|session| !session.has_ended())
            .map(|session| ChatSessionData {
                session_id: session.sent.session_id,
                expires_at: session.sent.expires_at,
                public_key: session.sent.public_key.clone(),
                key_signature: session.sent.key_signature.clone(),
            });
        Some(entry)
    }

    /// Announces a player who just joined: everyone learns about them, and
    /// they learn about everyone (themselves included). Only the others are
    /// told in the chat.
    pub(super) fn announce(&mut self, id: ConnectionId) {
        if let Some(player) = self.players.get(&id)
            && let Some(notice) = notice(JOINED, &player.profile)
        {
            self.broadcast_to(notice, |other| {
                other.entity_id != player.entity_id && other.chat_mode.shows_system()
            });
        }
        let Some(entry) = self.info_entry(id) else {
            return;
        };
        let everyone: Vec<PlayerInfoEntry> = self
            .players
            .keys()
            .filter_map(|other| self.info_entry(*other))
            .collect();
        if let Some(packet) = info_packet(PlayerInfoUpdatePacket::new(JOIN_ACTIONS, everyone))
            && let Some(player) = self.players.get(&id)
        {
            player.handle.send(Outgoing::Packet(packet));
        }
        let Some(packet) = info_packet(PlayerInfoUpdatePacket::single(JOIN_ACTIONS, entry)) else {
            return;
        };
        let shared = Arc::new(packet);
        for (other, player) in &self.players {
            if *other != id {
                player.handle.send(Outgoing::Shared(Arc::clone(&shared)));
            }
        }
    }

    /// Tells everybody how long the answers of each player take.
    pub(super) fn tell_latencies(&self) {
        let entries = self.players.values().map(|player| {
            PlayerInfoEntry::new(player.profile.uuid, &player.profile.name)
                .with_latency(shown_latency(player))
        });
        let action = PlayerInfoAction::UPDATE_LATENCY;
        let packet = PlayerInfoUpdatePacket::new(action, entries.collect());
        if let Some(packet) = info_packet(packet).filter(|_| !self.players.is_empty()) {
            self.broadcast(packet);
        }
    }

    /// Gives every player the chat key of a player.
    pub(super) fn announce_chat_key(&mut self, id: ConnectionId) {
        if let Some(entry) = self.info_entry(id)
            && let Some(packet) = info_packet(PlayerInfoUpdatePacket::single(
                PlayerInfoAction::INITIALIZE_CHAT,
                entry,
            ))
        {
            self.broadcast(packet);
        }
    }

    /// Tells every player a player's new game mode.
    pub(super) fn announce_game_mode(&mut self, id: ConnectionId) {
        if let Some(entry) = self.info_entry(id)
            && let Some(packet) = info_packet(PlayerInfoUpdatePacket::single(
                PlayerInfoAction::UPDATE_GAME_MODE,
                entry,
            ))
        {
            self.broadcast(packet);
        }
    }

    /// Tells the remaining players that this player (entity `entity_id`) left.
    pub(super) fn depart(&mut self, profile: &GameProfile, entity_id: i32) {
        if let Some(notice) = notice(LEFT, profile) {
            self.tell_all(notice);
        }
        let mut body = Vec::new();
        put_varint(1, &mut body);
        body.extend(profile.uuid);
        let removed = Arc::new(Packet {
            id: clientbound::PLAYER_INFO_REMOVE,
            body,
        });
        for player in self.players.values_mut() {
            player.handle.send(Outgoing::Shared(Arc::clone(&removed)));
            if player.seen.remove(&entity_id) {
                player
                    .handle
                    .send(Outgoing::Packet(remove_entity(entity_id)));
            }
        }
    }

    /// Spawns and removes player entities so each viewer sees exactly the
    /// players standing in chunks it has, then sends this tick's movement.
    pub(super) fn track_players(&mut self) {
        let Some(entity_type) = self.player_entity_type else {
            return;
        };
        // Who has a chunk sees everybody in it, so players are looked at by
        // chunk and not one by one.
        let tick = self.tick;
        let mut crowds: HashMap<((i32, i32), bool), Crowd> = HashMap::new();
        for (id, player) in &mut self.players {
            // The body of a dead player lies there for a while, and is gone until they respawn.
            if player.health.dead && player.lies_until.is_none() {
                player.told = None;
                continue;
            }
            let is_ghost = player.game_mode == GameMode::Spectator;
            let chunk = chunk_of(player.position[0], player.position[2]);
            let pose = pose_of(player);
            let told = player
                .told
                .get_or_insert_with(|| Told::of_player(&pose, tick));
            // Who begins to see them is shown the place the others know, and told the move after it.
            let snapshot = Snapshot::of(player.entity_id, player.profile.uuid, told);
            let hurry = Hurry::of(false, std::mem::take(&mut player.is_changed));
            let news = told.news(&pose, tick, hurry);
            player.head = player.yaw;
            let crowd = crowds.entry((chunk, is_ghost)).or_default();
            crowd
                .moves
                .extend(news.into_iter().map(|packet| (snapshot.entity_id, packet)));
            crowd.members.push((*id, snapshot));
        }
        let crowds: Vec<_> = crowds
            .into_iter()
            .map(|(place, crowd)| (place, crowd.members, Arc::new(crowd.moves)))
            .collect();

        // Who starts or stops seeing whom; most ticks change nothing.
        let mut changes: Vec<(ConnectionId, ConnectionId, &Snapshot, bool)> = Vec::new();
        for (viewer_id, viewer) in &self.players {
            for (place, members, _) in &crowds {
                let visible = viewer.sees_crowd(*place);
                changes.extend(
                    members
                        .iter()
                        .filter(|(id, member)| {
                            id != viewer_id && viewer.seen.contains(&member.entity_id) != visible
                        })
                        .map(|(id, member)| (*viewer_id, *id, member, visible)),
                );
            }
        }
        // What a player looks like is built once for all who start seeing them.
        let mut looks: HashMap<ConnectionId, Vec<Arc<Packet>>> = HashMap::new();
        for (_, id, _, _) in changes.iter().filter(|(.., visible)| *visible) {
            if let Some(player) = self.players.get(id) {
                looks.entry(*id).or_insert_with(|| {
                    let look = self.appearance_packets(player);
                    look.into_iter().map(Arc::new).collect()
                });
            }
        }
        for (viewer_id, id, member, visible) in changes {
            let Some(viewer) = self.players.get_mut(&viewer_id) else {
                continue;
            };
            if !visible {
                viewer.seen.remove(&member.entity_id);
                let gone = remove_entity(member.entity_id);
                viewer.handle.send(Outgoing::Packet(gone));
            } else if let Some(packet) = spawn_packet(member, entity_type) {
                viewer.seen.insert(member.entity_id);
                let mut packets = vec![Arc::new(packet)];
                packets.extend(looks.get(&id).into_iter().flatten().cloned());
                viewer.handle.send(Outgoing::Together(packets));
            }
        }
        // Moves come behind the packets that make a player appear.
        for viewer in self.players.values() {
            for (place, _, moves) in &crowds {
                if !moves.is_empty() && viewer.sees_crowd(*place) {
                    viewer.handle.send(Outgoing::About {
                        packets: Arc::clone(moves),
                        except: viewer.entity_id,
                    });
                }
            }
        }
    }
}

impl Player {
    /// Whether the player sees those in a chunk, who are spectators or not. Only spectators see
    /// spectators.
    fn sees_crowd(&self, (chunk, are_ghosts): ((i32, i32), bool)) -> bool {
        !self.is_gone()
            && self.view.has_sent(chunk)
            && (!are_ghosts || self.game_mode == GameMode::Spectator)
    }
}

/// How a player stands. Their head follows a tick later, as on the official server.
fn pose_of(player: &Player) -> Pose {
    Pose {
        entity_id: player.entity_id,
        position: player.position,
        velocity: player.sway.velocity,
        yaw: player.yaw,
        pitch: player.pitch,
        head: player.head,
        on_ground: player.on_ground,
        glides: false,
    }
}

/// The players in one chunk.
#[derive(Default)]
struct Crowd {
    members: Vec<(ConnectionId, Snapshot)>,
    /// This tick's movement packets of those who moved, by entity.
    moves: Vec<(i32, Packet)>,
}

/// How a player appears to those who begin to see them.
struct Snapshot {
    entity_id: i32,
    uuid: [u8; 16],
    position: [f64; 3],
    /// Yaw, pitch and yaw of the head, as they are sent.
    turns: [u8; 3],
}

impl Snapshot {
    fn of(entity_id: i32, uuid: [u8; 16], told: &Told) -> Self {
        Self {
            entity_id,
            uuid,
            position: told.position(),
            turns: [told.yaw, told.pitch, told.head],
        }
    }
}

fn info_packet(packet: PlayerInfoUpdatePacket) -> Option<Packet> {
    Some(Packet {
        id: clientbound::PLAYER_INFO_UPDATE,
        body: packet.encode_payload().ok()?,
    })
}

pub(super) fn remove_entity(entity_id: i32) -> Packet {
    let mut body = Vec::new();
    RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
    Packet {
        id: clientbound::REMOVE_ENTITIES,
        body,
    }
}

fn spawn_packet(player: &Snapshot, entity_type: u32) -> Option<Packet> {
    let [yaw, pitch, head] = player.turns;
    let degrees = |turn: u8| f64::from(turn) * 360.0 / 256.0;
    let spawn = SpawnEntityPacket::with_angles(EntitySpawnAngles {
        entity_id: player.entity_id,
        uuid: player.uuid,
        entity_type: i32::try_from(entity_type).ok()?,
        position: player.position,
        pitch_deg: degrees(pitch),
        yaw_deg: degrees(yaw),
        head_yaw_deg: degrees(head),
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
