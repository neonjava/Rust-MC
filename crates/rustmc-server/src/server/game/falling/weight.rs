//! What falling anvils and stalactites do to those below, and anvils to themselves.
//!
//! Why: anvils and stalactites are weapons in traps, and an anvil that falls often enough
//! breaks.
//! Done: the harm by the height of the fall and the length of a stalactite, the wear of
//! anvils, and what is seen and heard when one lands.
//! TODO: nothing known.
//!
//! Measured on the official 26.3 server (docs/provenance/fluids-and-falling-blocks.md):
//! - An anvil takes 2 health for each block of its fall but the first, and a stalactite 6, or
//!   as much as it has blocks if that is more; neither takes more than 40.
//! - Only the tip of a stalactite hurts, also one that touched a stalagmite.
//! - Anything on the head takes a quarter off; helmets wear by it.
//! - Out of 100 anvils that fall 2, 5, 10 and 18 blocks, 15, 24, 46 and 87 wear by one stage.
//!
//! Sources: the recordings named above; the damage types and their tags in the data files of
//! the official 26.3 server.

use std::f64::consts::TAU;

use super::super::Game;
use super::super::combat::Push;
use super::super::dying::{Cause, How, Who};
use super::super::explosion::blast::Target;
use super::super::harm::Striker;
use super::{FallingBlock, split_state};
use crate::vanilla::random::RandomSource;

/// What anvils and stalactites take for each block that they fall.
const ANVIL_HARM: f32 = 2.0;
const LEAST_TIP_HARM: f32 = 6.0;
const MOST_HARM: f32 = 40.0;
/// How far a block falls before it counts.
const HARMLESS_FALL: f64 = 1.0;
/// How likely an anvil wears that falls at all, and by how much more for each block.
const WEAR_CHANCE: f32 = 0.05;
/// Half the width of a falling block, and its height.
const HALF_WIDTH: f64 = 0.49;
const HEIGHT: f64 = 0.98;
/// So close to the middle of the block somebody is right below it.
const RIGHT_BELOW: f64 = 0.01;
/// How hard a blow by a falling block pushes a mob.
const PUSH: f64 = 0.4;

/// World Events: an anvil lands or breaks, a stalactite or a hanging spike lands.
const EVENT_ANVIL_BREAKS: i32 = 1029;
const EVENT_ANVIL_LANDS: i32 = 1031;
const EVENT_STALACTITE_LANDS: i32 = 1045;
const EVENT_SPIKE_LANDS: i32 = 1052;

/// The stages of an anvil from new to broken.
const ANVILS: [&str; 3] = [
    "minecraft:anvil",
    "minecraft:chipped_anvil",
    "minecraft:damaged_anvil",
];

/// Whether `block` hangs from ceilings and shatters when it falls.
pub(super) fn is_spike(block: &str) -> bool {
    matches!(
        block,
        "minecraft:pointed_dripstone" | "minecraft:sulfur_spike"
    )
}

/// What the tip of a hanging column of `length` blocks takes for each block of its fall.
pub(super) fn tip_harm(length: usize) -> f32 {
    (length as f32).max(LEAST_TIP_HARM)
}

/// What the block `key` takes for each block of its fall if it falls alone.
pub(super) fn harm_of(key: &str) -> f32 {
    if ANVILS.contains(&split_state(key).0) {
        ANVIL_HARM
    } else {
        0.0
    }
}

/// How many blocks of a fall count.
fn counted_blocks(fallen: f64) -> f32 {
    (fallen - HARMLESS_FALL).ceil().max(0.0) as f32
}

/// What becomes of an anvil that lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wear {
    /// It stays as it is, as does every other block.
    None,
    /// It has a new stage, under this state key.
    Next(String),
    Breaks,
}

/// Wears the block `key` after a fall, if it is an anvil and `random` wills it.
pub(super) fn wear(key: &str, fallen: f64, random: &mut RandomSource) -> Wear {
    let (block, rest) = key.split_at(split_state(key).0.len());
    let blocks = counted_blocks(fallen);
    let Some(stage) = ANVILS.iter().position(|anvil| *anvil == block) else {
        return Wear::None;
    };
    if blocks <= 0.0 || random.next_float() >= WEAR_CHANCE + WEAR_CHANCE * blocks {
        return Wear::None;
    }
    let next = ANVILS.get(stage + 1);
    next.map_or(Wear::Breaks, |next| Wear::Next(format!("{next}{rest}")))
}

/// What is seen and heard when `block` lands, or breaks for good.
pub(super) fn landing_event(block: &str, is_gone: bool) -> Option<i32> {
    match block {
        "minecraft:pointed_dripstone" => Some(EVENT_STALACTITE_LANDS),
        "minecraft:sulfur_spike" => Some(EVENT_SPIKE_LANDS),
        _ if !ANVILS.contains(&block) => None,
        _ if is_gone => Some(EVENT_ANVIL_BREAKS),
        _ => Some(EVENT_ANVIL_LANDS),
    }
}

impl Game {
    /// Hurts everybody whom a heavy block meets where it lands, at the height `floor`.
    pub(super) fn crush(&mut self, block: &FallingBlock, floor: f64) {
        let damage = (counted_blocks(block.fallen) * block.harm).floor();
        let damage = damage.min(MOST_HARM);
        if damage <= 0.0 {
            return;
        }
        let Some(key) = self.source.tables.state_name(block.block_state) else {
            return;
        };
        let name = split_state(key).0.to_owned();
        let how = if is_spike(&name) {
            How::Stalactite
        } else {
            How::Anvil
        };
        let [x, _, z] = block.position();
        let from = [x, floor, z];
        let meets = |feet: [f64; 3], width: f64, height: f64| {
            let reach = HALF_WIDTH + width / 2.0;
            (feet[0] - x).abs() < reach
                && (feet[2] - z).abs() < reach
                && feet[1] < floor + HEIGHT
                && floor < feet[1] + height
        };
        let bodies = self.bodies().into_iter();
        let below = bodies.filter(|(_, body)| meets(body.feet, body.width, body.height));
        let below: Vec<_> = below
            .map(|(target, body)| (target, [body.feet[0] - x, body.feet[2] - z]))
            .collect();
        for (target, [away_x, away_z]) in below {
            // Who is right below is thrown to any side.
            let from = if away_x.hypot(away_z) < RIGHT_BELOW {
                let (sin, cos) = (self.random.next_double() * TAU).sin_cos();
                [x + sin, floor, z + cos]
            } else {
                from
            };
            let striker = Striker::falling(block.entity_id, from, how == How::Stalactite);
            let struck_mob = match target {
                Target::Player(id) => {
                    let who = Who::Block {
                        name: name.clone(),
                        uuid: block.uuid,
                    };
                    let cause = Cause::By(how, who);
                    self.damage_player_from_entity(id, damage, striker, Push::ByBlock, cause);
                    None
                }
                Target::Animal(id) => {
                    let hurts = self.strike_animal(id, damage, striker, PUSH, false);
                    hurts.then_some(id)
                }
                Target::Monster(id) => {
                    let hurts = self.strike_monster(id, damage, striker, PUSH, false);
                    hurts.then_some(id)
                }
                Target::Item(_) | Target::Orb(_) => None,
            };
            if let Some(id) = struck_mob {
                self.note_push(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_anvils_wear_and_the_last_stage_breaks() {
        let mut random = RandomSource::from_world_seed(7);
        let mut worn = |key: &str, fallen: f64| {
            let all = (0..1_000).map(|_| wear(key, fallen, &mut random));
            all.filter(|wear| *wear != Wear::None).collect::<Vec<_>>()
        };
        assert!(worn("minecraft:sand", 20.0).is_empty());
        assert!(worn("minecraft:anvil[facing=east]", 1.0).is_empty());
        let after_five = worn("minecraft:anvil[facing=east]", 5.0);
        assert!(
            (180..320).contains(&after_five.len()),
            "{}",
            after_five.len()
        );
        let next = Wear::Next("minecraft:chipped_anvil[facing=east]".to_owned());
        assert!(after_five.iter().all(|wear| *wear == next));
        let broken = worn("minecraft:damaged_anvil[facing=east]", 40.0);
        assert_eq!(broken, vec![Wear::Breaks; 1_000]);
    }

    #[test]
    fn long_stalactites_hurt_more() {
        assert_eq!([1, 6, 7].map(tip_harm), [6.0, 6.0, 7.0]);
        assert_eq!(harm_of("minecraft:damaged_anvil[facing=east]"), 2.0);
        assert_eq!(harm_of("minecraft:sand"), 0.0);
    }
}
