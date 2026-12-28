//! Mobs on ice, slime, soul sand, honey and beds, and in webs, bushes and powder snow.
//!
//! Why: traps and farms are timed by these blocks.
//! Sources: cows and zombies on the official Java 26.3 server
//! (docs/provenance/mob-behaviour.md).

use super::super::super::explosion::shapes::Cuboid;
use super::super::{Legs, Stance, stride};
use super::*;

const COW: Legs = Legs {
    half_width: 0.45,
    height: 1.4,
    flaps: false,
    floats: true,
    hurries: false,
    climbs: false,
    heavier: 0.0,
};
const CLOSE: f64 = 0.002;

/// A floor of one kind of block with its top at 0, and another kind in all cells above it.
struct Yard {
    floor: &'static str,
    above: &'static str,
}

impl Blocks for Yard {
    fn each_box(&mut self, cell: [i32; 3], take: &mut dyn FnMut(&Cuboid)) {
        if cell[1] < 0 {
            take(&Cuboid::WHOLE);
        }
    }

    fn footing(&mut self, cell: [i32; 3]) -> Option<Ground> {
        (cell[1] < 0).then(|| Ground::of(self.floor))
    }

    fn hampers(&mut self, cell: [i32; 3]) -> Option<[f64; 3]> {
        hampered(if cell[1] < 0 { self.floor } else { self.above })
    }
}

fn on(floor: &'static str) -> Yard {
    let above = "minecraft:air";
    Yard { floor, above }
}

fn within(above: &'static str) -> Yard {
    let floor = "minecraft:stone";
    Yard { floor, above }
}

/// The places of a cow after each tick, which began with `velocity` at `height`.
fn track(yard: &mut Yard, height: f64, velocity: [f64; 3], ticks: usize) -> Vec<[f64; 3]> {
    let mut cow = Stance {
        position: [0.5, height, 0.5],
        velocity,
        on_ground: height == 0.0,
    };
    let places = (0..ticks).map(|_| {
        stride(&mut cow, COW, [0.0; 2], true, None, yard);
        cow.position
    });
    places.collect()
}

#[test]
fn zombies_cross_ground_as_fast_as_on_the_official_server() {
    /// The way of a hunting zombie in a tick, and long enough to reach its speed.
    const WAY: f64 = 14.0 / 120.0;
    const LONG: usize = 400;
    for (floor, ticks) in [
        ("minecraft:grass_block", 120.0),
        ("minecraft:ice", 126.0),
        ("minecraft:blue_ice", 120.0),
        ("minecraft:soul_sand", 207.0),
        ("minecraft:honey_block", 207.0),
    ] {
        let mut mob = Stance {
            position: [0.5, 0.0, 0.5],
            velocity: [0.0; 3],
            on_ground: true,
        };
        let mut last = 0.0;
        for _ in 0..LONG {
            last = mob.position[0];
            stride(&mut mob, COW, [WAY, 0.0], false, None, &mut on(floor));
        }
        let needs = 14.0 / (mob.position[0] - last);
        assert!((needs / ticks - 1.0).abs() < 0.05, "{floor}: {needs}");
    }
}

#[test]
fn slime_and_beds_throw_a_cow_up_as_high_as_on_the_official_server() {
    /// The cow fell from 5 blocks above the floor, and a bed is lower than a block.
    const FROM: f64 = 5.0;
    const BED: f64 = 0.5625;
    for (floor, low, official) in [
        (
            "minecraft:slime_block",
            0.0,
            [1.426, 2.882, 3.561, 3.509, 2.768, 1.378, 0.0, 1.673],
        ),
        (
            "minecraft:red_bed[part=foot]",
            BED,
            [1.852, 2.375, 2.175, 1.295, 0.886, 1.355, 1.105, 0.764],
        ),
        ("minecraft:hay_block", 0.0, [0.0; 8]),
    ] {
        let places = track(&mut on(floor), FROM - low, [0.0; 3], 40);
        // It was told every three ticks.
        for (height, place) in official.iter().zip(places.iter().skip(14).step_by(3)) {
            let there = place[1] + low;
            assert!((there - height).abs() < 0.005, "{floor}: {there} {height}");
        }
    }
}

#[test]
fn blows_carry_as_far_as_on_the_official_server() {
    // How far a cow was in the third tick after a blow.
    for (floor, far) in [
        ("minecraft:grass_block", 0.817),
        ("minecraft:soul_sand", 0.567),
        ("minecraft:honey_block", 0.567),
    ] {
        let there = track(&mut on(floor), 0.0, [0.0, 0.361, 0.4], 3)[2][2] - 0.5;
        assert!((there - far).abs() < CLOSE, "{floor}: {there}");
    }
}

#[test]
fn webs_bushes_and_powder_snow_take_a_part_of_each_step() {
    // How deep a cow sinks in a tick, and how far a blow carries it.
    for (block, sinks, far) in [
        ("minecraft:cobweb", 0.00392, 0.1),
        ("minecraft:sweet_berry_bush[age=1]", 0.0588, 0.32),
        ("minecraft:powder_snow", 0.1176, 0.36),
    ] {
        let fall = track(&mut within(block), 5.0, [0.0; 3], 4);
        let there = fall[2][1] - fall[3][1];
        assert!((there - sinks).abs() < 1.0e-4, "{block}: {there}");
        let there = track(&mut within(block), 0.0, [0.0, 0.361, 0.4], 5)[4][2] - 0.5;
        assert!((there - far).abs() < CLOSE, "{block}: {there}");
    }
}

#[test]
fn a_mob_on_an_edge_stands_on_what_carries_it() {
    /// Ice beside a drop.
    struct Edge;
    impl Blocks for Edge {
        fn each_box(&mut self, _: [i32; 3], _: &mut dyn FnMut(&Cuboid)) {}

        fn footing(&mut self, cell: [i32; 3]) -> Option<Ground> {
            (cell[0] < 0).then(|| Ground::of("minecraft:ice"))
        }
    }
    let there = |x: f64| ground_below([x, 0.0, 0.5], COW.half_width, &mut Edge);
    let ice = Ground::of("minecraft:ice");
    assert_eq!(there(-0.2), ice);
    assert_eq!(there(0.2), ice, "its middle is beyond the edge");
    assert_eq!(there(0.6), Ground::PLAIN);
}

#[test]
fn mobs_jump_half_as_high_from_honey() {
    assert_eq!(Ground::of("minecraft:honey_block").jumps, 0.5);
    assert_eq!(Ground::of("minecraft:soul_sand").jumps, 1.0);
}
