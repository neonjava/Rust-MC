//! What one player sees: the chunks around them, sent in priority order and
//! paced by the client's batch acknowledgements.
//!
//! Why: streaming must keep up with a moving player without flooding a slow
//! client or the network.
//! Done: a view rounded as on the official server, nearest-first order with the
//! direction of travel first, one batch in flight at a time sized by the
//! client's reported rate, Forget Level Chunk for chunks that leave the view.
//! The view follows the render distance a player chooses, at most once a tick.
//!
//! Source: minecraft.wiki `Java Edition protocol/Packets` — Chunk Batch Start
//! (no fields), Chunk Batch Finished (Batch Size VarInt), Chunk Batch
//! Received (Chunks per tick Float), Unload Chunk (chunk Z Int, chunk X Int).
//! Shape of the view: chunks counted on the official Java 26.3 server
//! (docs/provenance/view-area.md).

use std::collections::HashSet;
use std::sync::Arc;

use super::store::ChunkStore;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::{Packet, Reused};
use crate::server::connection::Outgoing;
use crate::server::join::chunk_cache_center;

/// How far a view reaches past its radius along the axes.
const PAST_RADIUS: i32 = 1;
/// The first chunks to each side do not count for the distance.
const NOT_COUNTED: i32 = 2;

/// Whether a chunk that is so many chunks away along each side is in a view.
fn is_in_view((x, z): (i32, i32), radius: i32) -> bool {
    // Wide, since a player can be teleported from one end of the world to the other.
    let counted = |away: i32| i64::from((away.saturating_abs() - NOT_COUNTED).max(0));
    counted(x).pow(2) + counted(z).pow(2) < i64::from(radius).pow(2)
}

/// The chunks of a view in square shells from the player, with each shell's forward
/// edge first.
///
/// This is the order chunks are sent in; a join at spawn uses direction
/// `(0, 0)`. Public so the generation benchmarks can replay it.
pub fn ordered_view((cx, cz): (i32, i32), radius: i32, (dx, dz): (i32, i32)) -> Vec<(i32, i32)> {
    let reach = radius + PAST_RADIUS;
    let mut positions: Vec<_> = (-reach..=reach)
        .flat_map(|z| (-reach..=reach).map(move |x| (x, z)))
        .filter(|away| is_in_view(*away, radius))
        .map(|(x, z)| (cx + x, cz + z))
        .collect();
    positions.sort_unstable_by_key(|(x, z)| {
        let relative_x = x - cx;
        let relative_z = z - cz;
        (
            relative_x.abs().max(relative_z.abs()),
            -(relative_x * dx + relative_z * dz),
            *z,
            *x,
        )
    });
    positions
}

/// Chunks in the first batch, before the client reports a rate.
pub const INITIAL_BATCH: usize = 9;
/// Most chunks in one batch, whatever rate the client reports; bounds the
/// burst a single player can put on the outbound queue.
pub const MAX_BATCH: usize = 64;

/// Between two looks at the whole view, a look only goes this many places past
/// what was sent, so that waiting for chunks costs little.
const LOOK_AHEAD: usize = MAX_BATCH;
/// How many looks that are.
const LOOKS_AHEAD: u8 = 9;

/// One player's view of the world.
#[derive(Debug)]
pub struct View {
    center: (i32, i32),
    radius: i32,
    /// What the radius becomes in the next tick.
    wanted: i32,
    order: Vec<(i32, i32)>,
    /// Every place in `order` before this one was sent.
    next: usize,
    /// Looks to go until the whole view is asked for again.
    looks_ahead: u8,
    sent: HashSet<(i32, i32)>,
    batch_in_flight: bool,
    batch_size: usize,
}

/// Blocks along each side of a chunk.
const CHUNK_WIDTH: i32 = 16;

/// The chunk a position is in.
pub fn chunk_of(x: f64, z: f64) -> (i32, i32) {
    chunk_of_block((x.floor() as i32, 0, z.floor() as i32))
}

/// The chunk the block at `pos` is in.
pub fn chunk_of_block(pos: (i32, i32, i32)) -> (i32, i32) {
    (pos.0.div_euclid(CHUNK_WIDTH), pos.2.div_euclid(CHUNK_WIDTH))
}

impl View {
    /// The view distance in chunks.
    pub fn distance(&self) -> u8 {
        u8::try_from(self.radius).unwrap_or(u8::MAX)
    }

    pub fn new(center: (i32, i32), radius: u8) -> Self {
        let radius = i32::from(radius);
        Self {
            center,
            radius,
            wanted: radius,
            order: ordered_view(center, radius, (0, 0)),
            next: 0,
            looks_ahead: 0,
            sent: HashSet::new(),
            batch_in_flight: false,
            batch_size: INITIAL_BATCH,
        }
    }

    pub fn center(&self) -> (i32, i32) {
        self.center
    }

    /// Whether `position` is inside the view.
    pub fn contains(&self, (x, z): (i32, i32)) -> bool {
        is_in_view((x - self.center.0, z - self.center.1), self.radius)
    }

    /// Whether a chunk is in the view or beside it, where it may be needed to
    /// light one in the view.
    pub fn touches(&self, (x, z): (i32, i32)) -> bool {
        (-1..=1).any(|dz| (-1..=1).any(|dx| self.contains((x + dx, z + dz))))
    }

    /// Whether the client already has `position`.
    pub fn has_sent(&self, position: (i32, i32)) -> bool {
        // Most of what is asked about is far away, which is quick to tell.
        self.contains(position) && self.sent.contains(&position)
    }

    /// Moves the view; returns the centre update and the forgets for chunks
    /// that left it.
    pub fn recenter(&mut self, center: (i32, i32)) -> Vec<Outgoing> {
        if center == self.center {
            return Vec::new();
        }
        let direction = (
            (center.0 - self.center.0).signum(),
            (center.1 - self.center.1).signum(),
        );
        self.center = center;
        let mut out = vec![Outgoing::Packet(chunk_cache_center(center.0, center.1))];
        out.extend(self.look_again(direction));
        out
    }

    /// Asks for another view distance, which `resize` makes true.
    pub fn want_distance(&mut self, radius: u8) {
        self.wanted = i32::from(radius);
    }

    /// Takes up the view distance that was asked for; returns the forgets for chunks
    /// that are too far now. To be called once a tick, since it costs more than a
    /// packet that asks for it.
    pub fn resize(&mut self) -> Vec<Outgoing> {
        if self.wanted == self.radius {
            return Vec::new();
        }
        self.radius = self.wanted;
        self.look_again((0, 0))
    }

    /// Puts the chunks of a changed view in order, and forgets those that left it.
    fn look_again(&mut self, direction: (i32, i32)) -> Vec<Outgoing> {
        self.order = ordered_view(self.center, self.radius, direction);
        self.next = 0;
        self.looks_ahead = 0;
        let mut out = Vec::new();
        let gone: Vec<(i32, i32)> = self
            .sent
            .iter()
            .copied()
            .filter(|p| !self.contains(*p))
            .collect();
        for (x, z) in gone {
            self.sent.remove(&(x, z));
            let mut body = z.to_be_bytes().to_vec();
            body.extend(x.to_be_bytes());
            out.push(Outgoing::Packet(Packet {
                id: clientbound::FORGET_LEVEL_CHUNK,
                body,
            }));
        }
        out
    }

    /// The client acknowledged a batch and asks for `chunks_per_tick`.
    pub fn batch_received(&mut self, chunks_per_tick: f32) {
        self.batch_in_flight = false;
        if chunks_per_tick.is_finite() && chunks_per_tick > 0.0 {
            self.batch_size = (chunks_per_tick.ceil() as usize).clamp(1, MAX_BATCH);
        }
    }

    /// The next batch to send, if the client is ready for one. Missing
    /// columns ahead of the cursor are requested from `store`.
    pub fn next_batch(&mut self, store: &mut ChunkStore) -> Option<Vec<Outgoing>> {
        if self.batch_in_flight || self.sent.len() == self.order.len() {
            return None;
        }
        let sent_already = |place: &&(i32, i32)| self.sent.contains(*place);
        self.next += self.order[self.next..]
            .iter()
            .take_while(sent_already)
            .count();
        let end = if self.looks_ahead == 0 {
            self.looks_ahead = LOOKS_AHEAD;
            self.order.len()
        } else {
            self.looks_ahead -= 1;
            self.order.len().min(self.next + LOOK_AHEAD)
        };
        // Send in strict priority order: once a position is not generated
        // yet, later ones wait, so nearer chunks never arrive after farther
        // ones. The whole view is requested at once, nearest first, so
        // generation never waits for the client to acknowledge a batch.
        let mut chunks: Vec<Arc<Reused>> = Vec::new();
        let mut waiting = false;
        for &position in &self.order[self.next..end] {
            if self.sent.contains(&position) {
                continue;
            }
            match store.packet(position) {
                Some(packet) if !waiting && chunks.len() < self.batch_size => {
                    chunks.push(packet);
                    self.sent.insert(position);
                }
                Some(_) => {}
                None => {
                    waiting = true;
                    store.request(position);
                }
            }
        }
        if chunks.is_empty() {
            return None;
        }
        self.batch_in_flight = true;
        let count = chunks.len();
        let mut out = Vec::with_capacity(count + 2);
        out.push(Outgoing::Packet(Packet {
            id: clientbound::CHUNK_BATCH_START,
            body: Vec::new(),
        }));
        out.extend(chunks.into_iter().map(Outgoing::Reused));
        let mut size = Vec::new();
        put_varint(count as u32, &mut size);
        out.push(Outgoing::Packet(Packet {
            id: clientbound::CHUNK_BATCH_FINISHED,
            body: size,
        }));
        Some(out)
    }
}

#[cfg(test)]
mod tests;
