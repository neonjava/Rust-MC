//! How items and experience orbs burn.
//!
//! Why: lava and fire destroy what falls into them, and what came through a fire burns on.
//! Done: damage by fire, soul fire, lava and cactus; burning on; water and rain that put it
//! out; the flames that viewers see.
//!
//! Sources: items and orbs in, beside and after fire and lava, tick by tick on the official
//! Java 26.3 server (docs/provenance/items-on-the-ground.md).

use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::METADATA_TERMINATOR;
use crate::server::game::Game;
use crate::server::game::appearance::{FLAG_ON_FIRE, META_ENTITY_FLAGS, TYPE_BYTE};
use crate::server::game::combat::SoundSource;
use crate::server::game::falling::split_state;
use crate::server::game::fluids::FluidKind;
use crate::server::game::stride::Wet;

/// The damage of a tick in fire, soul fire, lava, at a cactus and by burning on.
const FIRE: f32 = 1.0;
const SOUL_FIRE: f32 = 2.0;
const LAVA: f32 = 4.0;
const CACTUS: f32 = 1.0;
const BURNING: f32 = 1.0;
/// Ticks for which something burns after a fire and after lava.
const BURNS_AFTER_FIRE: i16 = 160;
const BURNS_AFTER_LAVA: i16 = 300;
/// Burning hurts once in so many ticks.
const BURNS_EVERY: i16 = 20;
/// The sound of what lava burns: its volume, least pitch and how much higher it can be.
const SCORCHED: [f32; 3] = [0.4, 2.0, 0.4];

/// How long something burns on, and whether viewers see it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::server::game) struct Flames {
    left: i16,
    seen: bool,
}

impl Flames {
    /// Of something that was saved while it burned for `left` more ticks.
    pub(in crate::server::game) fn saved(left: i16) -> Self {
        Self {
            left: left.max(0),
            seen: false,
        }
    }

    /// Ticks for which it burns on.
    pub(in crate::server::game) const fn left(self) -> i16 {
        self.left
    }

    /// Burns for a tick; what that takes of its health.
    fn burn(&mut self) -> f32 {
        if self.left == 0 {
            return 0.0;
        }
        let hurts = self.left % BURNS_EVERY == 0;
        self.left -= 1;
        if hurts { BURNING } else { 0.0 }
    }

    /// Adds the flames to the metadata of something that appears.
    pub(in crate::server::game) fn put(self, metadata: &mut Vec<u8>) {
        if self.seen {
            metadata.extend([META_ENTITY_FLAGS, TYPE_BYTE, FLAG_ON_FIRE]);
        }
    }

    /// What viewers of `entity_id` are told when they come or go.
    fn news(self, entity_id: i32) -> Packet {
        let flags = if self.seen { FLAG_ON_FIRE } else { 0 };
        let mut body = Vec::new();
        put_varint(entity_id as u32, &mut body);
        body.extend([META_ENTITY_FLAGS, TYPE_BYTE, flags, METADATA_TERMINATOR]);
        Packet {
            id: clientbound::SET_ENTITY_DATA,
            body,
        }
    }
}

/// Something small on its way through a tick.
#[derive(Debug, Clone, Copy)]
pub(in crate::server::game) struct Way {
    pub entity_id: i32,
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub half_width: f64,
    pub height: f64,
    /// What it was in before and after its move.
    pub wet: [Option<Wet>; 2],
    pub is_fireproof: bool,
}

/// What a tick did to it.
#[derive(Debug)]
pub(in crate::server::game) struct Scorched {
    /// What it loses of its health.
    pub damage: f32,
    pub in_lava: bool,
    /// What viewers have to be told.
    pub news: Option<Packet>,
}

impl Game {
    /// Burns something small for a tick, and lights it or puts it out.
    pub(in crate::server::game) fn scorch(&mut self, flames: &mut Flames, way: &Way) -> Scorched {
        let is_in = |kind| way.wet.iter().flatten().any(|wet| wet.kind == kind);
        let mut damage = flames.burn();
        let burns = flames.left > 0;
        let news = (burns != flames.seen).then(|| {
            flames.seen = burns;
            flames.news(way.entity_id)
        });
        let (fire, cactus) = self.pricks_and_burns(way);
        damage += cactus;
        let in_lava = is_in(FluidKind::Lava) && !way.is_fireproof;
        if !way.is_fireproof && fire > 0.0 {
            damage += fire;
            flames.left = flames.left.max(BURNS_AFTER_FIRE);
        }
        if in_lava {
            damage += LAVA;
            flames.left = flames.left.max(BURNS_AFTER_LAVA);
        }
        if flames.left > 0 {
            if is_in(FluidKind::Water) {
                flames.left = 0;
                self.play_extinguished(way.to);
            } else if self.rains_on(way.to, way.height) {
                // Silently, unlike with mobs.
                flames.left = 0;
            }
        }
        Scorched {
            damage,
            in_lava,
            news,
        }
    }

    /// The damage of the worst fire and of a cactus that something touched on its way.
    fn pricks_and_burns(&self, way: &Way) -> (f32, f32) {
        let cells = |axis: usize, below: f64, above: f64| {
            let (a, b) = (way.from[axis], way.to[axis]);
            (a.min(b) - below).floor() as i32..=(a.max(b) + above).floor() as i32
        };
        let half = way.half_width;
        let (mut fire, mut cactus) = (0.0_f32, 0.0);
        for y in cells(1, 0.0, way.height) {
            for x in cells(0, half, half) {
                for z in cells(2, half, half) {
                    let Some(state) = self.state_name_at((x, y, z)) else {
                        continue;
                    };
                    match split_state(state).0 {
                        "minecraft:fire" => fire = fire.max(FIRE),
                        "minecraft:soul_fire" => fire = fire.max(SOUL_FIRE),
                        "minecraft:cactus" => cactus = CACTUS,
                        _ => {}
                    }
                }
            }
        }
        (fire, cactus)
    }

    /// Lets others hear that lava burned something at that place.
    pub(in crate::server::game) fn play_scorched_thing(&mut self, at: [f64; 3]) {
        let [volume, low, more] = SCORCHED;
        let pitch = low + self.random.next_float() * more;
        let sound = "minecraft:entity.generic.burn";
        self.play_sound(SoundSource::Ambient, at, sound, volume, pitch);
    }
}

#[cfg(test)]
mod tests;
