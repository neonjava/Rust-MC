//! Unit tests for coordinates.
//!
//! Why: a wrong sign sends players the wrong way.

use super::Coordinate::{Absolute, Local, Relative};
use super::*;

const ORIGIN: [f64; 3] = [10.0, 20.0, 30.0];

fn place(numbers: [Coordinate; 3], look: [f32; 2]) -> [f64; 3] {
    let [x, y, z] = numbers;
    let place = Coordinates3 { x, y, z }.resolve_with_rotation(ORIGIN, look);
    // Sines of right angles are not quite 0.
    place.map(|number| (number * 1e6).round() / 1e6)
}

#[test]
fn numbers_count_from_the_world_or_from_the_sender() {
    let numbers = [Absolute(5.0), Relative(-2.0), Relative(0.0)];
    assert_eq!(place(numbers, [90.0, 45.0]), [5.0, 18.0, 30.0]);
}

/// Left, up and ahead for somebody who looks south, west and straight down.
#[test]
fn local_numbers_follow_the_look() {
    let left = [Local(1.0), Local(0.0), Local(0.0)];
    let up = [Local(0.0), Local(1.0), Local(0.0)];
    let ahead = [Local(0.0), Local(0.0), Local(1.0)];
    for (look, to_left, to_top, to_front) in [
        (
            [0.0, 0.0],
            [11.0, 20.0, 30.0],
            [10.0, 21.0, 30.0],
            [10.0, 20.0, 31.0],
        ),
        (
            [90.0, 0.0],
            [10.0, 20.0, 31.0],
            [10.0, 21.0, 30.0],
            [9.0, 20.0, 30.0],
        ),
        (
            [0.0, 90.0],
            [11.0, 20.0, 30.0],
            [10.0, 20.0, 31.0],
            [10.0, 19.0, 30.0],
        ),
    ] {
        assert_eq!(place(left, look), to_left, "{look:?}");
        assert_eq!(place(up, look), to_top, "{look:?}");
        assert_eq!(place(ahead, look), to_front, "{look:?}");
    }
}
