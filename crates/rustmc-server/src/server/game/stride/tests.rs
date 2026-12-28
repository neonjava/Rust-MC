//! Mobs on their legs among blocks of every shape.
//!
//! Why: a cow that floats over a slab or a zombie that jumps a fence is seen at
//! once, and a fast fall must not pass through a floor.
//! Done: walls, steps, jumps, fences, slabs, thin floors, chickens, spiders, ladders
//! and water.
//! Sources: the heights of the blocks (docs/provenance/explosions.md) and the
//! step height (docs/provenance/movement-checks.md); climbing (docs/provenance/climbing.md).

use std::collections::{HashMap, HashSet};

use super::*;
use crate::server::game::explosion::shapes::{Cuboid, cuboids};
use crate::server::game::fluids::FluidKind;
use crate::vanilla::feature::BlockTags;

const COW: Legs = Legs {
    half_width: 0.45,
    height: 1.4,
    flaps: false,
    floats: true,
    hurries: false,
    climbs: false,
    heavier: 0.0,
};

/// Named blocks over a floor of whole blocks below height 0.
struct Scene {
    boxes: HashMap<[i32; 3], Vec<Cuboid>>,
    ladders: HashSet<[i32; 3]>,
}

impl Scene {
    fn of(blocks: &[([i32; 3], &str)]) -> Self {
        let tags = BlockTags::for_tests();
        let shape = |state: &str| {
            let boxes = cuboids(&format!("minecraft:{state}"), &tags);
            assert!(!boxes.is_empty(), "{state}");
            boxes
        };
        let is_ladder = |state: &str| state.starts_with("ladder");
        let ladders = blocks.iter().filter(|(_, state)| is_ladder(state));
        Self {
            boxes: blocks
                .iter()
                .map(|(at, state)| (*at, shape(state)))
                .collect(),
            ladders: ladders.map(|(at, _)| *at).collect(),
        }
    }
}

impl Blocks for Scene {
    fn each_box(&mut self, cell: [i32; 3], take: &mut dyn FnMut(&Cuboid)) {
        if cell[1] < 0 {
            take(&Cuboid::WHOLE);
        }
        self.boxes.get(&cell).into_iter().flatten().for_each(take);
    }

    fn is_climbed(&mut self, cell: [i32; 3]) -> bool {
        self.ladders.contains(&cell)
    }
}

fn at(position: [f64; 3]) -> Stance {
    Stance {
        position,
        velocity: [0.0; 3],
        on_ground: false,
    }
}

/// Lets a mob go along `way` for some ticks; the heights it was at.
fn walk(
    stance: &mut Stance,
    legs: Legs,
    way: [f64; 2],
    ticks: u32,
    blocks: &[([i32; 3], &str)],
) -> Vec<f64> {
    let mut scene = Scene::of(blocks);
    (0..ticks)
        .map(|_| {
            stride(stance, legs, way, false, None, &mut scene);
            stance.position[1]
        })
        .collect()
}

#[test]
fn a_wall_two_blocks_high_stops_a_mob() {
    let wall = [([2, 0, 0], "stone"), ([2, 1, 0], "stone")];
    let mut cow = at([0.5, 0.0, 0.5]);
    let heights = walk(&mut cow, COW, [0.1, 0.0], 40, &wall);
    assert!((cow.position[0] - 1.55).abs() < 1e-6, "{cow:?}");
    assert!(heights.iter().all(|height| *height == 0.0), "no jump");
    assert!(cow.on_ground);
    let mut scene = Scene::of(&wall);
    assert!(stride(&mut cow, COW, [0.1, 0.0], false, None, &mut scene));
    // Along the wall it goes on.
    assert!(!stride(&mut cow, COW, [0.0, 0.1], false, None, &mut scene));
}

#[test]
fn a_mob_takes_small_steps_but_does_not_slide_on_slowly() {
    let mut cow = at([0.5, 0.0, 0.5]);
    (cow.on_ground, cow.velocity[1]) = (true, -0.08);
    walk(&mut cow, COW, [0.002, 0.2], 30, &[]);
    // Nothing is left of the small part from tick to tick, so it gets 30 single steps.
    let single = 0.002 * GRIP;
    let went = cow.position[0] - 0.5;
    assert!((went - 30.0 * single).abs() < 1.0e-6, "{went} {single}");
    // Without a way what is left of 0.2 blocks a tick is lost at some time.
    walk(&mut cow, COW, [0.0; 2], 30, &[]);
    assert!(cow.velocity[2].abs() < f64::EPSILON, "{:?}", cow.velocity);
}

#[test]
fn a_mob_jumps_on_a_block_and_not_over_a_fence() {
    let block = [([2, 0, 0], "stone"), ([3, 0, 0], "stone")];
    let mut cow = at([0.5, 0.0, 0.5]);
    let heights = walk(&mut cow, COW, [0.1, 0.0], 30, &block);
    assert_eq!((cow.position[1], cow.on_ground), (1.0, true), "{cow:?}");
    let highest = heights.iter().copied().fold(0.0, f64::max);
    assert!(highest > 1.0 && highest < 1.26, "{highest}");

    let fence = [(
        [2, 0, 0],
        "oak_fence[east=false,north=true,south=true,west=false]",
    )];
    let mut cow = at([0.5, 0.0, 0.5]);
    let heights = walk(&mut cow, COW, [0.1, 0.0], 60, &fence);
    assert!(cow.position[0] < 2.0, "{cow:?}");
    assert!(heights.iter().all(|height| *height == 0.0), "no jump");
}

#[test]
fn low_blocks_are_stepped_on_without_a_jump() {
    for (state, top) in [
        ("oak_slab[type=bottom,waterlogged=false]", 0.5),
        (
            "campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]",
            0.4375,
        ),
    ] {
        let mut cow = at([0.5, 0.0, 0.5]);
        let low = [([2, 0, 0], state)];
        let heights = walk(&mut cow, COW, [0.1, 0.0], 15, &low);
        assert!((cow.position[1] - top).abs() < 1e-9, "{state}: {cow:?}");
        assert!(heights.iter().all(|height| *height <= top + 1e-9));
        assert!(cow.on_ground);
        // And down again on the other side.
        walk(&mut cow, COW, [0.1, 0.0], 25, &low);
        assert_eq!(cow.position[1], 0.0);
    }
}

#[test]
fn a_mob_reaches_into_the_cell_of_a_cactus() {
    let mut cow = at([0.5, 0.0, 0.5]);
    let cactus = [([2, 0, 0], "cactus[age=0]"), ([2, 1, 0], "cactus[age=0]")];
    walk(&mut cow, COW, [0.1, 0.0], 30, &cactus);
    assert!(cow.position[0] + COW.half_width > 2.05, "{cow:?}");
}

#[test]
fn a_fast_fall_ends_on_a_thin_floor() {
    let floor = [([0, 60, 0], "oak_slab[type=top,waterlogged=false]")];
    for height in 80..130 {
        let mut cow = at([0.5, f64::from(height), 0.5]);
        walk(&mut cow, COW, [0.0; 2], 100, &floor);
        assert_eq!((cow.position[1], cow.on_ground), (61.0, true), "{height}");
    }
}

#[test]
fn falls_get_faster_but_not_those_of_chickens() {
    let mut cow = at([0.5, 200.0, 0.5]);
    walk(&mut cow, COW, [0.0; 2], 40, &[]);
    assert!(cow.velocity[1] < -2.0, "{cow:?}");
    let chicken = Legs { flaps: true, ..COW };
    let mut slow = at([0.5, 200.0, 0.5]);
    walk(&mut slow, chicken, [0.0; 2], 40, &[]);
    assert!((slow.velocity[1] + 0.114).abs() < 0.001, "{slow:?}");
}

#[test]
fn spiders_go_up_a_wall() {
    let wall: Vec<_> = (0..5).map(|y| ([2, y, 0], "stone")).collect();
    let spider = Legs {
        climbs: true,
        ..COW
    };
    let mut up = at([0.5, 0.0, 0.5]);
    walk(&mut up, spider, [0.1, 0.0], 60, &wall);
    assert!(up.position[1] >= 5.0 || up.position[0] > 2.0, "{up:?}");
}

/// How high a mob comes in each tick against a wall that it climbs.
const UP: f64 = 0.1176;

#[test]
fn spiders_are_as_fast_up_a_wall_as_on_the_official_server() {
    let wall: Vec<_> = (0..9).map(|y| ([1, y, 0], "stone")).collect();
    let spider = Legs {
        climbs: true,
        ..COW
    };
    let heights = walk(&mut at([0.55, 0.0, 0.5]), spider, [0.1, 0.0], 50, &wall);
    let speeds = heights[10..].windows(2).map(|two| two[1] - two[0]);
    assert!(speeds.into_iter().all(|speed| (speed - UP).abs() < 1e-9));
}

#[test]
fn mobs_slide_down_a_ladder_and_climb_it_if_they_push_against_the_wall() {
    const SLIDE: f64 = 0.15;
    // The ladder hangs on the wall to the east.
    let wall = (0..9).map(|y| ([1, y, 0], "stone"));
    let ladder = (0..9).map(|y| ([0, y, 0], "ladder[facing=west]"));
    let shaft: Vec<_> = wall.chain(ladder).collect();
    let mut cow = at([0.3, 8.5, 0.5]);
    let down = walk(&mut cow, COW, [0.0; 2], 40, &shaft);
    let slides = down[2..].windows(2).map(|two| two[0] - two[1]);
    assert!(slides.into_iter().all(|by| (by - SLIDE).abs() < 1e-9));

    let mut cow = at([0.3, 0.0, 0.5]);
    let up = walk(&mut cow, COW, [0.1, 0.0], 60, &shaft);
    let climbs = up[10..].windows(2).map(|two| two[1] - two[0]);
    assert!(
        climbs.into_iter().all(|by| (by - UP).abs() < 1e-9),
        "{up:?}"
    );
}

/// What a body at `height` has around it in water with its surface at `top`.
fn water(height: f64, top: f64, [x, z]: [f64; 2]) -> Option<Wet> {
    (height < top).then_some(Wet {
        kind: FluidKind::Water,
        depth: top - height,
        stream: [x, 0.0, z],
        paddles: false,
    })
}

#[test]
fn a_zombie_and_a_chicken_sink_as_on_the_official_server() {
    let zombie = [
        200.422, 200.266, 200.036, 199.732, 199.355, 199.049, 198.799, 198.594, 198.424, 198.284,
        198.167, 198.068, 197.984, 197.912, 197.849, 197.794, 197.745, 197.701, 197.66, 197.623,
    ];
    let chicken = [
        200.453, 200.378, 200.287, 200.187, 200.081, 199.971, 199.86, 199.747, 199.69, 199.66,
        199.642, 199.631, 199.622, 199.615, 199.609, 199.603, 199.597, 199.591, 199.585, 199.579,
    ];
    let wings = Legs { flaps: true, ..COW };
    for (legs, heights) in [(COW, zombie), (wings, chicken)] {
        let mut mob = at([0.5, 200.5, 0.5]);
        // The first tick on the official server went by before it was looked at.
        mob.velocity[1] = -0.0784 * if legs.flaps { FLAP } else { 1.0 };
        for (tick, height) in heights.into_iter().enumerate() {
            let wet = water(mob.position[1], 199.0 + 8.0 / 9.0, [0.0; 2]);
            stride(&mut mob, legs, [0.0; 2], false, wet, &mut Scene::of(&[]));
            assert!(
                (mob.position[1] - height).abs() < 0.0015,
                "tick {tick}: {} and not {height}",
                mob.position[1]
            );
        }
    }
}

#[test]
fn a_zombie_jumps_out_of_water_one_block_deep() {
    let bank: Vec<_> = (2..9).map(|x| ([x, 0, 0], "stone")).collect();
    // Then it touches the bank and climbs out.
    let official = [0.295, 0.526];
    for hurries in [false, true] {
        let mut mob = at([1.5, 0.0, 0.5]);
        let mut heights = Vec::new();
        for _ in 0..60 {
            let wet = water(mob.position[1], 8.0 / 9.0, [0.0; 2]);
            let legs = Legs { hurries, ..COW };
            stride(
                &mut mob,
                legs,
                [0.1, 0.0],
                false,
                wet,
                &mut Scene::of(&bank),
            );
            heights.push(mob.position[1]);
        }
        if hurries {
            assert!(heights.iter().all(|height| *height == 0.0), "{heights:?}");
            continue;
        }
        let jump = heights.iter().position(|height| *height > 0.0).unwrap();
        for (height, official) in heights[jump..].iter().zip(official) {
            assert!((height - official).abs() < 0.0015, "{heights:?}");
        }
        assert_eq!((mob.position[1], mob.on_ground), (1.0, true), "{mob:?}");
    }
}

#[test]
fn a_stream_takes_a_mob_along_as_fast_as_on_the_official_server() {
    let places = [
        304.514, 304.539, 304.573, 304.615, 304.662, 304.713, 304.769, 304.827, 304.888, 304.95,
        305.014, 305.079, 305.145, 305.212, 305.28, 305.348, 305.416, 305.485, 305.554, 305.623,
    ];
    let mut mob = at([0.5, 0.0, 304.5]);
    for place in places {
        let wet = water(0.0, 0.8, [0.0, 1.0]);
        stride(&mut mob, COW, [0.0; 2], false, wet, &mut Scene::of(&[]));
        assert!((mob.position[2] - place).abs() < 0.0015, "{mob:?}, {place}");
    }
}

#[test]
fn a_swimming_mob_gets_out_over_a_low_bank_only() {
    let floor = [[2, 0, 0], [2, 1, 0], [3, 0, 0], [3, 1, 0]].map(|at| (at, "stone"));
    for (top, gets_out) in [(17.0 / 9.0, true), (8.0 / 9.0, false)] {
        let mut mob = at([0.5, 0.0, 0.5]);
        for tick in 0..200 {
            let wet = water(mob.position[1], top, [0.0; 2]).map(|wet| Wet {
                paddles: wet.is_deep() && tick % 5 > 0,
                ..wet
            });
            stride(
                &mut mob,
                COW,
                [0.1, 0.0],
                false,
                wet,
                &mut Scene::of(&floor),
            );
        }
        assert_eq!(mob.position[0] > 2.0, gets_out, "{top}: {mob:?}");
    }
}

#[test]
fn who_is_in_a_block_gets_out_of_it() {
    let sand = [([0, 0, 0], "stone"), ([0, 1, 0], "stone")];
    let mut cow = at([0.5, 0.0, 0.5]);
    walk(&mut cow, COW, [0.1, 0.0], 20, &sand);
    assert!(cow.position[0] > 2.0, "{cow:?}");
}

#[test]
fn the_ground_holds_a_mob_in_the_tick_in_which_a_blow_lifts_it() {
    let mut blocks = Scene::of(&[]);
    let mut mob = at([0.5, 0.0, 0.5]);
    mob.on_ground = true;
    mob.velocity = [0.4, 0.36, 0.0];
    let mut steps = Vec::new();
    for _ in 0..3 {
        let before = mob.position[0];
        stride(&mut mob, COW, [0.0; 2], true, None, &mut blocks);
        steps.push(mob.position[0] - before);
    }
    // The whole push, then what the ground left of it, then what the air did.
    let after = [0.4, 0.4 * (1.0 - GRIP), 0.4 * (1.0 - GRIP) * (1.0 - GLIDE)];
    let is_near = |(step, wanted): (&f64, f64)| (step - wanted).abs() < 1.0e-9;
    assert!(steps.iter().zip(after).all(is_near), "{steps:?}");
}
