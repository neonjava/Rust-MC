//! Where somebody stands who gets out of a bed or comes back at it.
//!
//! Why: beds stand against walls and over holes, and nobody may wake up inside
//! a block or fall into lava.
//! Done: the ten places around a bed in the official order, on ground at most
//! half a block higher than the bed's own and never lower, else on the pillow.
//! TODO: blocks that burn or slow down and are not in [`UNSAFE`] were not all
//! tried on the official server.
//!
//! Sources: measured on the official Java 26.3 server (docs/provenance/sleeping.md).

use super::super::animals::physics::is_passable_block;
use super::super::explosion::shapes::cuboids;
use super::super::falling::split_state;
use super::super::harm::{Body, body_that_fits};
use super::Bed;
use crate::vanilla::feature::BlockTags;

/// Nobody wakes up in or on these.
const UNSAFE: [&str; 8] = [
    "minecraft:fire",
    "minecraft:soul_fire",
    "minecraft:lava",
    "minecraft:campfire",
    "minecraft:soul_campfire",
    "minecraft:magma_block",
    "minecraft:cactus",
    "minecraft:powder_snow",
];
/// Degrees in a radian as the official server rounds it.
const DEGREES: f32 = 57.295_776;

/// Where somebody stands, and the direction they look in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stand {
    pub position: [f64; 3],
    pub yaw: f32,
}

impl Stand {
    /// At `position`, looking at the pillow of `bed`.
    fn facing(bed: &Bed, position: [f64; 3]) -> Self {
        let [x, _, z] = bed.pillow();
        let angle = (z - position[2]).atan2(x - position[0]);
        Self {
            position,
            yaw: (angle * f64::from(DEGREES) - 90.0) as f32,
        }
        .wrapped()
    }

    fn wrapped(mut self) -> Self {
        if self.yaw < -180.0 {
            self.yaw += 360.0;
        }
        self
    }
}

/// The parts of a full turn that count.
const TURN: i32 = 1 << 16;

/// The sine of an angle in parts of a full turn. For half a turn it is a little
/// more than zero, and none for no turn: that decides the side for somebody who
/// looks exactly along the bed, as measured in all directions.
fn sine(parts: i32) -> f64 {
    (f64::from(parts.rem_euclid(TURN)) / f64::from(TURN) * std::f64::consts::TAU).sin()
}

/// The steps from the pillow to the places around a bed, in the order they are
/// tried by somebody who looks along `yaw`: from the side of the bed they do
/// not look to, around its foot, and behind the pillow last.
fn around(bed: &Bed, yaw: f32) -> [(i32, i32); 10] {
    let (dx, dz) = bed.towards;
    let turned = (yaw / 360.0 * TURN as f32) as i32;
    let to_right = sine(turned) * f64::from(dz) + sine(turned + TURN / 4) * f64::from(dx);
    let (sx, sz) = if to_right > 0.0 { (dz, -dx) } else { (-dz, dx) };
    [
        (1, 0),
        (1, -1),
        (1, -2),
        (0, -2),
        (-1, -2),
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ]
    .map(|(side, along)| (sx * side + dx * along, sz * side + dz * along))
}

/// The height of the ground in a cell at the height of a bed, seen from the
/// bottom of the cell; `None` where nobody can stand.
fn ground<'a>(
    (x, y, z): (i32, i32, i32),
    tags: &BlockTags,
    state_at: impl Fn(i32, i32, i32) -> Option<&'a str>,
) -> Option<f64> {
    let top = |state: &str| {
        let (base, _) = split_state(state);
        // Ladders and scaffolding are no ground, and neither is grass.
        if is_passable_block(state) || tags.contains("minecraft:climbable", base) {
            return None;
        }
        let boxes = cuboids(state, tags);
        boxes
            .iter()
            .map(|part| part.corners().1[1])
            .reduce(f64::max)
    };
    let (own, below) = (state_at(x, y, z)?, state_at(x, y - 1, z)?);
    if [own, below]
        .iter()
        .any(|state| UNSAFE.contains(&split_state(state).0))
    {
        return None;
    }
    match top(own) {
        Some(height) => (height < 1.0).then_some(height),
        None => top(below)
            .map(|height| height - 1.0)
            .filter(|height| *height >= 0.0),
    }
}

/// Where somebody can stand at `bed`, who looks along `yaw`.
pub fn beside<'a>(
    bed: &Bed,
    yaw: f32,
    tags: &BlockTags,
    state_at: impl Fn(i32, i32, i32) -> Option<&'a str> + Copy,
) -> Option<Stand> {
    let (x, y, z) = bed.head;
    let fits = |stand: &Stand| {
        body_that_fits(stand.position, Body::Standing, tags, state_at) == Some(Body::Standing)
    };
    around(bed, yaw)
        .into_iter()
        .find_map(|(dx, dz)| {
            let cell = (x + dx, y, z + dz);
            let height = ground(cell, tags, state_at)?;
            let position = [
                f64::from(cell.0) + 0.5,
                f64::from(y) + height,
                f64::from(cell.2) + 0.5,
            ];
            Some(Stand::facing(bed, position)).filter(fits)
        })
        .or_else(|| Some(on_pillow(bed)).filter(fits))
}

/// On top of the bed, for somebody who has no other place.
pub fn on_pillow(bed: &Bed) -> Stand {
    let [x, y, z] = bed.pillow();
    Stand::facing(bed, [x, y + bed.height(), z])
}

#[cfg(test)]
mod tests;
