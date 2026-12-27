//! Particles that the server shows: the marks of blows and the dust of landings.
//!
//! Why: clients draw some particles by themselves, but not those of what others do.
//! Done: the packet, and who gets it.
//!
//! Sources: recordings of critical hits, sweeps and falls on the official 26.3 server
//! (docs/provenance/fights.md).

use std::sync::Arc;

use super::Game;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::server::connection::Outgoing;

/// How far away particles are still shown.
const SEEN_WITHIN: f64 = 32.0;

/// How some particles appear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Puff {
    pub at: [f64; 3],
    /// How far from `at` they begin; of none (a `count` of 0) it is where the one goes.
    pub spread: [f32; 3],
    pub speed: [f32; 3],
    pub count: i32,
}

/// Encodes `Level Particles`; `what` is the number of the particle and what belongs to it.
pub(super) fn particles_packet(what: &[u8], puff: &Puff) -> Packet {
    /// Neither from farther away than usual, nor for clients that show few.
    const NOT_FORCED: [u8; 2] = [0; 2];
    const NO_CHANCE: u8 = 0;
    let mut body = what.to_vec();
    body.extend(NOT_FORCED);
    for part in puff.at {
        body.extend(part.to_be_bytes());
    }
    for part in puff.spread.into_iter().chain(puff.speed) {
        body.extend(part.to_be_bytes());
    }
    put_varint(puff.count as u32, &mut body);
    body.push(NO_CHANCE);
    Packet {
        id: clientbound::LEVEL_PARTICLES,
        body,
    }
}

impl Game {
    /// Shows the green sparks of something that grows, one at `at`.
    pub(super) fn show_growth(&self, at: [f64; 3]) {
        const SPARKS: &str = "minecraft:happy_villager";
        let Some(id) = self.ids.particle_type_id(SPARKS) else {
            return;
        };
        let mut what = Vec::new();
        put_varint(id, &mut what);
        let puff = Puff {
            at,
            spread: [0.0; 3],
            speed: [0.0; 3],
            count: 1,
        };
        self.show_particles(particles_packet(&what, &puff), at);
    }

    /// Sends particles at `at` to everybody who is near enough.
    pub(super) fn show_particles(&self, packet: Packet, at: [f64; 3]) {
        let packet = Arc::new(packet);
        for viewer in self.players.values() {
            let away = (0..3).map(|axis| (viewer.position[axis] - at[axis]).powi(2));
            if away.sum::<f64>() < SEEN_WITHIN.powi(2) {
                viewer.handle.send(Outgoing::Shared(Arc::clone(&packet)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marks of a blow for 4 damage, as recorded.
    #[test]
    fn particles_are_written_like_the_recorded_ones() {
        const MARKS: u8 = 0x0e;
        let puff = Puff {
            at: [-63.5, -59.3, 34.5],
            spread: [0.1, 0.0, 0.1],
            speed: [0.2; 3],
            count: 2,
        };
        let body = particles_packet(&[MARKS], &puff).body;
        let written: String = body.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            written,
            "0e0000c04fc00000000000c04da666666666664041400000000000\
             3dcccccd000000003dcccccd3e4ccccd3e4ccccd3e4ccccd0200"
        );
    }
}
