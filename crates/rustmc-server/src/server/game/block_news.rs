//! Tells players which blocks changed, once per tick.
//!
//! Why: one fill, explosion or door changes many blocks at once. A packet for
//! each of them would cost every viewer much more than one for all.
//! Done: changes are collected and sent together: one block of a section alone
//! as Block Update, several as Section Blocks Update, and after them what is
//! written on signs. A block that changed twice is sent once, as it is then.
//!
//! Sources: what the official 26.3 server sent for fills, doors, signs, falling
//! blocks and explosions (docs/provenance/blocks.md).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::Game;
use crate::java_packets::play::clientbound;
use crate::java_wire::{pack_block_position, put_varint, put_varlong};
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::placement::BlockPos;
use crate::server::world::view::chunk_of_block;

/// Blocks along each side of a section.
const SIDE: i32 = 16;
/// The blocks of a section, in words of one bit each.
const WORDS: usize = 64;

/// A section: the chunk's x and z, then its height, so that a chunk's sections are together.
type SectionPos = (i32, i32, i32);

/// The blocks that changed since players were last told.
#[derive(Default)]
pub(super) struct BlockNews {
    sections: BTreeMap<SectionPos, Changed>,
    signs: BTreeSet<BlockPos>,
}

/// Which blocks of a section changed, one bit each.
struct Changed([u64; WORDS]);

impl Changed {
    /// The place of a block in its section, as Section Blocks Update numbers them.
    fn number((x, y, z): BlockPos) -> usize {
        let inside = |at: i32| at.rem_euclid(SIDE) as usize;
        inside(x) << 8 | inside(z) << 4 | inside(y)
    }

    fn add(&mut self, pos: BlockPos) {
        let number = Self::number(pos);
        self.0[number / 64] |= 1 << (number % 64);
    }

    fn numbers(&self) -> impl Iterator<Item = usize> {
        let is_set = |number: &usize| self.0[number / 64] >> (number % 64) & 1 == 1;
        (0..WORDS * 64).filter(is_set)
    }
}

impl BlockNews {
    pub(super) fn add_block(&mut self, pos: BlockPos) {
        let section = [pos.0, pos.2, pos.1].map(|at| at.div_euclid(SIDE));
        let changed = self.sections.entry(section.into());
        changed.or_insert(Changed([0; WORDS])).add(pos);
    }

    /// What is written on the sign at `pos` changed.
    pub(super) fn add_sign(&mut self, pos: BlockPos) {
        self.add_block(pos);
        self.signs.insert(pos);
    }
}

pub(super) fn block_update((x, y, z): BlockPos, state: u32) -> Packet {
    let mut body = pack_block_position(x, y, z).to_be_bytes().to_vec();
    put_varint(state, &mut body);
    Packet {
        id: clientbound::BLOCK_UPDATE,
        body,
    }
}

/// Several blocks of a section, each with its number there and its state.
fn section_update((x, z, y): SectionPos, blocks: &[(usize, u32)]) -> Packet {
    const ACROSS: u64 = (1 << 22) - 1;
    const UP: u64 = (1 << 20) - 1;
    let place = (x as u64 & ACROSS) << 42 | (z as u64 & ACROSS) << 20 | (y as u64 & UP);
    let mut body = place.to_be_bytes().to_vec();
    put_varint(blocks.len() as u32, &mut body);
    for &(number, state) in blocks {
        put_varlong(u64::from(state) << 12 | number as u64, &mut body);
    }
    Packet {
        id: clientbound::SECTION_BLOCKS_UPDATE,
        body,
    }
}

impl Game {
    /// Tells everybody what changed since the last time, as far as they have the chunks.
    pub(super) fn tell_changed_blocks(&mut self) {
        let news = std::mem::take(&mut self.block_news);
        for (section, changed) in news.sections {
            let corner = (section.0 * SIDE, section.2 * SIDE, section.1 * SIDE);
            let at = |number: usize| {
                let inside = |shift: usize| (number >> shift) as i32 % SIDE;
                (
                    corner.0 + inside(8),
                    corner.1 + inside(0),
                    corner.2 + inside(4),
                )
            };
            // A chunk that was given up meanwhile has no blocks and no viewers.
            let state = |number: usize| {
                let (x, y, z) = at(number);
                Some((number, self.store.block(x, y, z)?))
            };
            let blocks: Vec<(usize, u32)> = changed.numbers().filter_map(state).collect();
            let packet = match blocks[..] {
                [] => continue,
                [(number, state)] => block_update(at(number), state),
                _ => section_update(section, &blocks),
            };
            self.send_to_viewers_of((section.0, section.1), packet);
        }
        for pos in news.signs {
            if let Some(packet) = self.sign_text_packet(pos) {
                self.send_to_viewers_of(chunk_of_block(pos), packet);
            }
        }
    }

    fn send_to_viewers_of(&self, chunk: (i32, i32), packet: Packet) {
        let packet = Arc::new(packet);
        for player in self.players.values() {
            if player.view.has_sent(chunk) {
                player.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }

    /// Tells a player at once which blocks are at `places`, as far as they have them.
    pub(super) fn send_blocks<const N: usize>(&self, id: ConnectionId, places: [BlockPos; N]) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        for pos in places {
            if player.view.has_sent(chunk_of_block(pos))
                && let Some(state) = self.store.block(pos.0, pos.1, pos.2)
            {
                let update = block_update(pos, state);
                player.handle.send(Outgoing::Packet(update));
            }
        }
    }
}

#[cfg(test)]
mod tests;
