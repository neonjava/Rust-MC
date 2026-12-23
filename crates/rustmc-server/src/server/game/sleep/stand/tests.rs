//! Places to stand beside a bed, as the official 26.3 server chose them.

use std::collections::HashMap;

use super::*;

/// The head lies north of the foot, like every bed in the measurements.
const BED: Bed = Bed {
    head: (300, -60, 299),
    foot: (300, -60, 300),
    towards: (0, -1),
    is_straw: false,
};

/// The place `beside` finds, relative to the block of the pillow, on a floor
/// of stone with `blocks` around the bed.
fn place(yaw: f32, blocks: &[((i32, i32, i32), &str)]) -> Option<[f64; 3]> {
    let blocks: HashMap<_, _> = blocks.iter().copied().collect();
    let state_at = |x: i32, y: i32, z: i32| {
        let at = (x - BED.head.0, y - BED.head.1, z - BED.head.2);
        let bed = "minecraft:red_bed[facing=north,occupied=false,part=head]";
        Some(match blocks.get(&at) {
            Some(state) => state,
            None if at == (0, 0, 0) || at == (0, 0, 1) => bed,
            None if at.1 < 0 => "minecraft:stone",
            None => "minecraft:air",
        })
    };
    let stand = beside(&BED, yaw, &BlockTags::for_tests(), state_at)?;
    let [x, y, z] = stand.position;
    Some([x - 300.5, y + 60.0, z - 299.5])
}

/// The height of the place east of the pillow with `state` there, `None` when
/// the next one is taken.
fn height_with(state: &str, up: i32) -> Option<f64> {
    let found = place(180.0, &[((1, up, 0), state)]).expect("a place");
    (found[0] == 1.0 && found[2] == 0.0).then_some(found[1])
}

#[test]
fn places_are_tried_around_the_foot_first() {
    let order = [
        [1, 0],
        [1, 1],
        [1, 2],
        [0, 2],
        [-1, 2],
        [-1, 1],
        [-1, 0],
        [-1, -1],
        [0, -1],
        [1, -1],
    ];
    let mut walls = Vec::new();
    for [x, z] in order {
        let expected = Some([f64::from(x), 0.0, f64::from(z)]);
        assert_eq!(place(180.0, &walls), expected);
        walls.push(((x, 0, z), "minecraft:stone"));
    }
    // Then the bed itself, unless there is no room above it either.
    assert_eq!(place(180.0, &walls), Some([0.0, 0.5625, 0.0]));
    walls.push(((0, 2, 0), "minecraft:stone"));
    assert_eq!(place(180.0, &walls), None);
}

#[test]
fn the_side_that_the_player_looks_to_comes_last() {
    for (yaw, side) in [
        (0.0, 1.0),
        (180.0, 1.0),
        (90.0, 1.0),
        (-90.0, -1.0),
        (-1.0, -1.0),
    ] {
        assert_eq!(place(yaw, &[]).expect("place")[0], side, "{yaw}");
    }
}

#[test]
fn low_blocks_carry_and_high_ones_do_not() {
    let half = "minecraft:oak_slab[type=bottom,waterlogged=false]";
    assert_eq!(height_with(half, 0), Some(0.5));
    assert_eq!(height_with("minecraft:soul_sand", 0), Some(0.875));
    assert_eq!(height_with("minecraft:short_grass", 0), Some(0.0));
    assert_eq!(height_with("minecraft:cobweb", 0), Some(0.0));
    assert_eq!(height_with("minecraft:oak_fence", 0), None);
    // Under the place.
    assert_eq!(height_with(half, -1), None);
    assert_eq!(height_with("minecraft:soul_sand", -1), None);
    assert_eq!(height_with("minecraft:air", -1), None);
    assert_eq!(height_with("minecraft:water[level=0]", -1), None);
    // Above it.
    assert_eq!(height_with("minecraft:stone", 1), None);
}

#[test]
fn nobody_wakes_up_in_danger() {
    for state in [
        "minecraft:lava[level=0]",
        "minecraft:fire[age=0]",
        "minecraft:campfire[facing=north,lit=true]",
        "minecraft:powder_snow",
    ] {
        assert_eq!(height_with(state, 0), None, "{state}");
    }
    assert_eq!(height_with("minecraft:magma_block", -1), None);
    assert_eq!(height_with("minecraft:cactus[age=0]", -1), None);
}

#[test]
fn whoever_gets_up_looks_at_the_pillow() {
    let at = |x: f64, z: f64| Stand::facing(&BED, [300.5 + x, -60.0, 299.5 + z]).yaw;
    // The official server sends this very number, not 90.
    assert_eq!(at(1.0, 0.0), 89.999_99);
    for (x, z, yaw) in [(-1.0, 0.0, -90.0), (0.0, 2.0, 180.0), (0.0, -1.0, 0.0)] {
        assert!((at(x, z).abs() - f32::abs(yaw)).abs() < 1e-3, "{x} {z}");
    }
}
