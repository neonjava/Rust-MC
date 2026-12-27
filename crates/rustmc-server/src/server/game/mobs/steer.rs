//! How fast mobs go, how they turn, and what a blow does to them.
//!
//! Why: each kind has a pace of its own, by which players judge whether they can
//! outrun it.
//! Done: the pace from the speed attribute of a kind and what it is doing; the
//! direction of the body and the feet that follow it; the flight from a blow; leaps.
//! TODO: nothing known.
//!
//! Sources: `movement_speed` of each kind from minecraft.wiki; all fourteen paces
//! measured on the official 26.3 server fit `speed`, and the height of the
//! flight from a blow `knocked` (docs/provenance/mob-behaviour.md).

use crate::vanilla::random::RandomSource;

/// Blocks a tick for the square of a speed attribute.
pub(in crate::server::game) const PACE: f64 = 2.2026;
/// The part of its speed that a blow leaves, and how fast one upwards is at most.
const KEPT: f64 = 0.5;
const HIGHEST: f64 = 0.4;
/// Closer than this there is no direction to push in.
const TOO_CLOSE: f64 = 0.001;

/// From how far mobs leap at somebody, in one of how many ticks, and how fast.
const LEAP_FROM: std::ops::RangeInclusive<f64> = 2.0..=4.0;
const LEAP_SELDOM: u32 = 5;
const LEAP: f64 = 0.4;
/// How fast upwards: spiders, wolves and foxes, and cats and ocelots.
pub(in crate::server::game) const LEAP_UP: f64 = 0.4;
pub(in crate::server::game) const LEAP_UP_OF_CATS: f64 = 0.3;
/// The part of its speed that a leap takes along.
const LEAP_KEEPS: f64 = 0.2;

/// Blocks a tick of a mob with that speed `attribute` that hurries by `factor`.
pub(in crate::server::game) fn speed(attribute: f64, factor: f64) -> f64 {
    PACE * (attribute * factor).powi(2)
}

/// The speed attribute of a mob that goes so many blocks a tick, with its hurry.
pub(in crate::server::game) fn attribute_of(pace: f64) -> f64 {
    (pace / PACE).sqrt()
}

/// An angle from -180 up to 180 degrees. Half a turn is -180, so that a mob turns right
/// around by its left.
pub(super) fn wrapped(angle: f32) -> f32 {
    (angle + 180.0).rem_euclid(360.0) - 180.0
}

/// `from` turned towards `to`, by `most` degrees at most.
pub(in crate::server::game) fn turned(from: f32, to: f32, most: f32) -> f32 {
    wrapped(from + wrapped(to - from).clamp(-most, most))
}

/// The yaw of a body that goes along `way`, unless it stands.
pub(in crate::server::game) fn yaw_along([x, z]: [f64; 2]) -> Option<f32> {
    /// Slower than this it only makes the last bit of its way, for which it
    /// does not turn. The slowest pace is three times as fast.
    const STANDS: f64 = 0.03;
    (x.hypot(z) > STANDS).then(|| (-x).atan2(z).to_degrees() as f32)
}

/// Where a mob that wants to go along `way` goes while its body points to `yaw`: feet only
/// walk ahead, so one that turns round takes its first step to the side.
pub(in crate::server::game) fn ahead(way: [f64; 2], yaw: f32) -> [f64; 2] {
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    [-sin, cos].map(|part| part * way[0].hypot(way[1]))
}

/// The speed of a mob at `at` after a blow from `from` with this `force`. Only one
/// `on_ground` is thrown upwards.
pub(in crate::server::game) fn knocked(
    velocity: [f64; 3],
    from: [f64; 3],
    (at, on_ground): ([f64; 3], bool),
    force: f64,
) -> [f64; 3] {
    let up = if on_ground {
        (velocity[1] * KEPT + force).min(HIGHEST)
    } else {
        velocity[1]
    };
    let [x, z] = [at[0] - from[0], at[2] - from[2]];
    let length = x.hypot(z).max(TOO_CLOSE);
    [
        velocity[0] * KEPT + x / length * force,
        up,
        velocity[2] * KEPT + z / length * force,
    ]
}

/// The speed of a mob on the ground at `at` that leaps at somebody at `feet`, now and
/// then, if they are at the right distance; `up` is how fast it goes upwards.
pub(in crate::server::game) fn leap_towards(
    at: [f64; 3],
    velocity: [f64; 3],
    (feet, up): ([f64; 3], f64),
    random: &mut RandomSource,
) -> Option<[f64; 3]> {
    let [dx, dy, dz] = [0, 1, 2].map(|axis| feet[axis] - at[axis]);
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    if !LEAP_FROM.contains(&distance) || random.next_int_bounded(LEAP_SELDOM) != 0 {
        return None;
    }
    let away = dx.hypot(dz);
    (away >= f64::EPSILON).then(|| {
        [
            dx / away * LEAP + velocity[0] * LEAP_KEEPS,
            up,
            dz / away * LEAP + velocity[2] * LEAP_KEEPS,
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_turns_round_steps_to_the_side_first() {
        let back = [0.0, -0.2];
        let half = turned(0.0, yaw_along(back).expect("a yaw"), 90.0);
        let [x, z] = ahead(back, half);
        assert!((x.abs() - 0.2).abs() < 1e-9 && z.abs() < 1e-9, "{x} {z}");
        let [x, z] = ahead(back, turned(half, 180.0, 90.0));
        assert!(x.abs() < 1e-6 && (z + 0.2).abs() < 1e-9, "{x} {z}");
    }

    #[test]
    fn the_measured_paces() {
        let measured = [
            (0.2, 1.0, 0.088),   // a cow
            (0.2, 2.0, 0.352),   // that flees
            (0.25, 1.0, 0.138),  // a pig, a chicken, a skeleton
            (0.25, 1.25, 0.215), // a pig that flees
            (0.23, 1.0, 0.117),  // a sheep or a zombie
            (0.23, 1.25, 0.182), // a sheep that flees
            (0.25, 0.8, 0.088),  // a creeper that wanders
            (0.3, 0.8, 0.127),   // a spider
            (0.3, 1.0, 0.198),   // that hunts
        ];
        for (attribute, factor, pace) in measured {
            assert!((speed(attribute, factor) - pace).abs() < 0.001, "{pace}");
        }
    }

    #[test]
    fn angles_turn_the_short_way() {
        assert_eq!(turned(170.0, -170.0, 90.0), -170.0);
        assert_eq!(turned(170.0, -170.0, 10.0), -180.0);
        // Whoever is right behind it, it turns to by its left.
        assert_eq!(turned(0.0, 180.0, 90.0), -90.0);
        assert_eq!(turned(0.0, -120.0, 90.0), -90.0);
        assert_eq!(yaw_along([0.0, 1.0]), Some(0.0));
        assert_eq!(yaw_along([-1.0, 0.0]), Some(90.0));
        assert_eq!(yaw_along([0.0, 0.0]), None);
    }

    #[test]
    fn a_blow_lifts_who_stands_as_high_as_measured() {
        let mut speed = knocked([0.0, -0.0784, 0.0], [0.0; 3], ([0.0, 0.0, 2.0], true), 0.4);
        assert_eq!((speed[0], speed[2]), (0.0, 0.4));
        let (mut height, mut highest) = (0.0_f64, 0.0_f64);
        for _ in 0..12 {
            height += speed[1];
            highest = highest.max(height);
            speed[1] = (speed[1] - 0.08) * 0.98;
        }
        assert!((highest - 0.965).abs() < 0.001, "{highest}");
    }

    #[test]
    fn a_blow_in_the_air_only_pushes() {
        let hop = [0.1, 0.33, 0.0];
        let pushed = knocked(hop, [0.0; 3], ([2.0, 1.0, 0.0], false), 0.4);
        assert_eq!(pushed, [0.45, 0.33, 0.0]);
    }
}
