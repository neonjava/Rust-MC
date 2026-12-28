//! What the blocks under and around a body do to its steps.
//!
//! Why: ice and slime make traps and fast ways, soul sand and honey slow ones, and a web
//! keeps a mob where it is.
//!
//! Done: how much grip the ground gives and how much speed it leaves; slime and beds that
//! throw up whoever falls on them; webs, berry bushes and powder snow around a body.
//! TODO: powder snow that carries light animals, bubble columns.
//!
//! Sources: cows that fell on and were struck on patches of these blocks and zombies that
//! crossed strips of them on the official Java 26.3 server
//! (docs/provenance/mob-behaviour.md); minecraft.wiki `Slipperiness` for the kinds of ice.

use super::super::falling::split_state;
use super::super::movement::room::Blocks;

/// The share of its speed that something keeps on most blocks, before the drag of the air.
pub(in crate::server::game) const PLAIN_SLIPS: f64 = 0.6;
/// The share that the air leaves of the speed to the sides.
const AIR: f64 = 0.91;
/// How far below the feet the block lies that slows a body or lets it slip.
pub(in crate::server::game) const BELOW: f64 = 0.5;
/// How far below them the one lies that throws it up.
const UNDERFOOT: f64 = 0.2;
/// The share of its speed that is left on soul sand and honey.
const STICKY: f64 = 0.4;
/// How high mobs jump from honey.
const LOW_JUMP: f64 = 0.5;
/// The share of its speed that a mob keeps when it walks on slime, how much more by its speed
/// up or down, and from what speed on slime does not hold it.
const SLIMY: f64 = 0.4;
const LESS_SLIMY: f64 = 0.2;
const SLIME_HOLDS: f64 = 0.1;
/// The part of a fall that slime and beds give back.
const SPRING: f64 = 1.0;
const BED_SPRING: f64 = 0.75;
/// The part of each step that is left in a web, a berry bush and powder snow. More than 1
/// lets a body sink faster than it falls in the first tick.
const WEB: [f64; 3] = [0.25, 0.05, 0.25];
const BUSH: [f64; 3] = [0.8, 0.75, 0.8];
const SNOW: [f64; 3] = [0.9, 1.5, 0.9];
/// Bodies do not touch what is this near to their sides.
const TOUCH: f64 = 1.0e-5;

/// What the block below a body does to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::server::game) struct Ground {
    /// The share of its speed that a body keeps on it, before the drag of the air.
    pub slips: f64,
    /// The share of its speed that it keeps on it and right above it.
    pub sticks: f64,
    /// How high it jumps from it, as a part of a jump from other blocks.
    pub jumps: f64,
    /// The part of a fall that it gives back.
    springs: f64,
    /// Whether it slows who walks on it, but not who bounces.
    is_slimy: bool,
}

impl Ground {
    pub(in crate::server::game) const PLAIN: Self = Self {
        slips: PLAIN_SLIPS,
        sticks: 1.0,
        jumps: 1.0,
        springs: 0.0,
        is_slimy: false,
    };

    pub(in crate::server::game) fn of(state: &str) -> Self {
        let name = split_state(state).0;
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let plain = Self::PLAIN;
        match name {
            "ice" | "packed_ice" | "frosted_ice" => Self {
                slips: 0.98,
                ..plain
            },
            "blue_ice" => Self {
                slips: 0.989,
                ..plain
            },
            "slime_block" => Self {
                slips: 0.8,
                springs: SPRING,
                is_slimy: true,
                ..plain
            },
            "soul_sand" => Self {
                sticks: STICKY,
                ..plain
            },
            "honey_block" => Self {
                sticks: STICKY,
                jumps: LOW_JUMP,
                ..plain
            },
            _ if name.ends_with("_bed") => Self {
                springs: BED_SPRING,
                ..plain
            },
            _ => plain,
        }
    }

    /// The share of its speed to the sides that a mob keeps after a tick on it.
    pub(super) fn keeps(&self) -> f64 {
        self.slips * AIR
    }

    /// How well feet push on it, as a part of what they do on other blocks.
    pub(super) fn grips(&self) -> f64 {
        (PLAIN_SLIPS / self.slips).powi(3)
    }

    /// The speed up or down of who came down on it with the speed `fall`, of which only
    /// `done` was left until it touched. `faster` gives the speed of a tick later in the air.
    pub(in crate::server::game) fn throws(
        &self,
        fall: f64,
        done: f64,
        faster: impl Fn(f64) -> f64,
    ) -> f64 {
        if self.springs == 0.0 || fall >= 0.0 {
            return 0.0;
        }
        // It gets faster on the way down, also within the tick.
        let next = faster(fall);
        -(fall + done / fall * (next - fall)) * self.springs
    }

    /// The share of its speed to the sides that is left of who stands on it and moves up or
    /// down as fast as `speed`.
    pub(super) fn holds(&self, speed: f64) -> f64 {
        if self.is_slimy && speed.abs() < SLIME_HOLDS {
            SLIMY + LESS_SLIMY * speed.abs()
        } else {
            1.0
        }
    }
}

/// The part of a step that the block `state` leaves to who is in it.
pub(in crate::server::game) fn hampered(state: &str) -> Option<[f64; 3]> {
    let name = split_state(state).0;
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "cobweb" => Some(WEB),
        "sweet_berry_bush" => Some(BUSH),
        "powder_snow" => Some(SNOW),
        _ => None,
    }
}

/// The block `depth` below the feet of a body, or of those beside it that carry the body the
/// one nearest to its middle.
fn ground_at([x, y, z]: [f64; 3], half: f64, depth: f64, blocks: &mut impl Blocks) -> Ground {
    let cell = |at: f64| at.floor() as i32;
    let below = cell(y - depth);
    if let Some(ground) = blocks.footing([cell(x), below, cell(z)]) {
        return ground;
    }
    let sides = |at: f64| cell(at - half + TOUCH)..=cell(at + half - TOUCH);
    let away = |at: f64, cell: i32| (at - f64::from(cell) - 0.5).powi(2);
    sides(x)
        .flat_map(|cx| sides(z).map(move |cz| (cx, cz)))
        .filter_map(|(cx, cz)| {
            let ground = blocks.footing([cx, below, cz])?;
            Some((away(x, cx) + away(z, cz), ground))
        })
        .min_by(|(near, _), (far, _)| near.total_cmp(far))
        .map_or(Ground::PLAIN, |(_, ground)| ground)
}

/// What slows a body with its feet at `position` or lets it slip.
pub(in crate::server::game) fn ground_below(
    position: [f64; 3],
    half_width: f64,
    blocks: &mut impl Blocks,
) -> Ground {
    ground_at(position, half_width, BELOW, blocks)
}

/// What a body stands on.
pub(in crate::server::game) fn underfoot(
    position: [f64; 3],
    half: f64,
    blocks: &mut impl Blocks,
) -> Ground {
    ground_at(position, half, UNDERFOOT, blocks)
}

/// The part of its step that the blocks around a body leave to it.
pub(super) fn hampers(
    [x, y, z]: [f64; 3],
    (half, height): (f64, f64),
    blocks: &mut impl Blocks,
) -> Option<[f64; 3]> {
    let cells = |from: f64, to: f64| (from + TOUCH).floor() as i32..=(to - TOUCH).floor() as i32;
    let mut found = None;
    for cy in cells(y, y + height) {
        for cx in cells(x - half, x + half) {
            for cz in cells(z - half, z + half) {
                found = blocks.hampers([cx, cy, cz]).or(found);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
