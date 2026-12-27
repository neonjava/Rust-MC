//! Ways among blocks, and mobs that really walk them.
//!
//! Why: a way that looks right on paper is worth nothing if the mob gets stuck
//! at its first corner.
//! Done: walls, traps, steps, drops, water, lava, magma, fences, fields, wide
//! mobs, goals nobody can reach, ways that changed, and the limit of a search.
//! Sources: the same courses on the official Java 26.3 server
//! (docs/provenance/mob-paths.md).

use std::collections::HashMap;

use super::route::{Aim, Traveller, grounded};
use super::*;
use crate::server::game::explosion::shapes::{Cuboid, cuboids};
use crate::server::game::fluids::FluidKind;
use crate::server::game::harm::EASY_DROP;
use crate::server::game::stride::{Legs, Stance, Wet, made_no_way, stride};
use crate::vanilla::feature::BlockTags;

const ZOMBIE: Walker = Walker {
    half_width: 0.3,
    height: 1.95,
    deepest: EASY_DROP,
    floats: true,
    dares: Dares {
        fire: true,
        water: false,
    },
};
const COW: Walker = Walker {
    half_width: 0.45,
    height: 1.4,
    deepest: EASY_DROP,
    floats: true,
    dares: Dares {
        fire: false,
        water: false,
    },
};
const SPIDER: Walker = Walker {
    half_width: 0.7,
    height: 0.9,
    ..ZOMBIE
};

/// A room 17 by 11 blocks with a stone floor below height 0 and walls around.
struct Course(HashMap<Cell, &'static str>, BlockTags);

impl Course {
    /// Fills boxes, given by their first and last cell.
    fn of(fills: &[(Cell, Cell, &'static str)]) -> Self {
        let mut blocks = HashMap::new();
        for (from, to, state) in fills {
            for x in from[0]..=to[0] {
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        blocks.insert([x, y, z], *state);
                    }
                }
            }
        }
        Self(blocks, BlockTags::for_tests())
    }

    fn state(&self, cell: Cell) -> &'static str {
        let [x, y, z] = cell;
        let outside = !(0..=16).contains(&x) || !(0..=10).contains(&z) || y < 0;
        self.0.get(&cell).copied().unwrap_or(if outside {
            "minecraft:stone"
        } else {
            "minecraft:air"
        })
    }
}

impl Blocks for Course {
    fn each_box(&mut self, cell: Cell, take: &mut dyn FnMut(&Cuboid)) {
        let state = self.state(cell);
        if state == "minecraft:air"
            || state.starts_with("minecraft:water")
            || state.starts_with("minecraft:lava")
        {
            return;
        }
        let boxes = cuboids(state, &self.1);
        if boxes.is_empty() {
            take(&Cuboid::WHOLE);
        }
        boxes.iter().for_each(take);
    }
}

impl Terrain for Course {
    fn ground(&mut self, cell: Cell) -> Ground {
        Ground::of(self.state(cell), &self.1)
    }
}

impl Course {
    /// What a body with its feet in this cell has around it.
    fn wet(&mut self, [x, y, z]: Cell, height: f64, floats: bool) -> Option<Wet> {
        /// The surface of water with none above.
        const SURFACE: f64 = 8.0 / 9.0;
        let deepest = (0..self.0.len() as i32)
            .take_while(|up| self.ground([x, y + up, z]) == Ground::Water)
            .last()?;
        let depth = f64::from(y + deepest) + SURFACE - height;
        (depth > 0.0).then_some(Wet {
            kind: FluidKind::Water,
            depth,
            stream: [0.0; 3],
            paddles: floats && depth > SURFACE / 2.0,
        })
    }
}

fn wall(from: [i32; 2], to: [i32; 2]) -> (Cell, Cell, &'static str) {
    ([from[0], 0, from[1]], [to[0], 4, to[1]], "minecraft:stone")
}

/// To the very goal, among at most `limit` places.
fn reach(limit: usize) -> Reach {
    Reach {
        range: 35.0,
        limit,
        stops: 0,
    }
}

fn search(walker: Walker, start: Cell, goal: Cell, course: &mut Course) -> Found {
    let at = |[x, y, z]: Cell| [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
    find(at(start), at(goal), walker, reach(400), course)
}

/// Finds the way and walks it; the ticks it takes and all places on it.
fn walk(walker: Walker, start: Cell, goal: Cell, course: &mut Course) -> (u32, Vec<[f64; 3]>) {
    const SPEED: f64 = 0.1;
    const MOST_TICKS: u32 = 1_000;
    let found = search(walker, start, goal, course);
    assert!(found.complete, "{found:?}");
    let end = *found.places.last().expect("a way");
    let mut route = Route::of(found, end);
    let mut stance = Stance {
        position: [
            f64::from(start[0]) + 0.5,
            f64::from(start[1]),
            f64::from(start[2]) + 0.5,
        ],
        velocity: [0.0; 3],
        on_ground: true,
    };
    let legs = Legs {
        half_width: walker.half_width,
        height: walker.height,
        flaps: false,
        floats: walker.floats,
        hurries: false,
        climbs: false,
        heavier: 0.0,
    };
    let mut trace = Vec::new();
    for tick in 0..MOST_TICKS {
        let feet = stance.position.map(|place| place.floor() as i32);
        let wet = course.wet(feet, stance.position[1], walker.floats);
        let who = Traveller {
            position: stance.position,
            on_ground: stance.on_ground,
            walker,
            aim: Aim::Exactly,
            range: 35.0,
            speed: SPEED,
            climbs: false,
        };
        let Some(way) = route.step_along(&who, u64::from(tick)) else {
            return (tick, trace);
        };
        let before = stance.position;
        let blocked = stride(&mut stance, legs, way, false, wet, course);
        assert!(
            !(blocked && made_no_way(before, &stance, way)),
            "gave up at {before:?}"
        );
        trace.push(stance.position);
    }
    panic!("stuck at {:?} on the way {route:?}", stance.position);
}

/// Whether the way of a mob comes to each of `cells`.
fn passes(trace: &[[f64; 3]], cells: &[Cell]) -> bool {
    cells.iter().all(|cell| {
        trace
            .iter()
            .any(|place| place.map(|place| (place + LEVEL).floor() as i32) == *cell)
    })
}

#[test]
fn a_mob_walks_around_walls_out_of_a_trap_and_through_a_maze() {
    let gap = [wall([8, 0], [8, 8])];
    let pocket = [
        wall([9, 3], [9, 7]),
        wall([5, 3], [8, 3]),
        wall([5, 7], [8, 7]),
    ];
    let maze = [
        wall([5, 0], [5, 8]),
        wall([8, 2], [8, 10]),
        wall([11, 0], [11, 8]),
    ];
    for walker in [ZOMBIE, COW] {
        let (ticks, trace) = walk(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&gap));
        assert!(passes(&trace, &[[8, 0, 9]]) && ticks < 170, "{ticks}");
        let (ticks, _) = walk(walker, [7, 0, 5], [14, 0, 5], &mut Course::of(&pocket));
        assert!(ticks < 190, "{ticks}");
        let (ticks, _) = walk(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&maze));
        assert!(ticks < 360, "{ticks}");
    }
}

#[test]
fn a_mob_at_the_edge_of_its_block_goes_for_the_middle_first() {
    let mut course = Course::of(&[]);
    let mut first =
        |start: [f64; 3], goal: [f64; 3]| find(start, goal, COW, reach(400), &mut course).places[0];
    let goal = [8.5, 0.0, 5.5];
    assert_eq!(first([5.03, 0.0, 5.5], goal), [5.5, 0.0, 5.5]);
    // Not from near the middle.
    assert_eq!(first([5.1, 0.0, 5.5], goal), [6.5, 0.0, 5.5]);
}

#[test]
fn a_way_leads_to_the_middle_of_the_block_of_its_goal() {
    let mut course = Course::of(&[]);
    // Three blocks on and one aside, it goes straight first, wherever in the last block the
    // goal is.
    for x in [8.05, 8.5, 8.95] {
        let found = find([5.5, 0.0, 6.5], [x, 0.0, 5.5], COW, reach(400), &mut course);
        assert_eq!(found.places[0], [6.5, 0.0, 6.5], "{x}");
    }
}

#[test]
fn a_mob_climbs_steps_to_a_platform_and_jumps_down_again() {
    const STONE: &str = "minecraft:stone";
    let steps = [
        ([10, 0, 0], [16, 2, 10], STONE),
        ([7, 0, 9], [7, 0, 10], STONE),
        ([8, 0, 9], [8, 1, 10], STONE),
        ([9, 0, 9], [9, 2, 10], STONE),
    ];
    for walker in [ZOMBIE, COW] {
        let (ticks, trace) = walk(walker, [2, 0, 5], [14, 3, 5], &mut Course::of(&steps));
        assert!(
            passes(&trace, &[[7, 1, 9], [8, 2, 9]]) && ticks < 220,
            "{ticks}"
        );
        let (ticks, _) = walk(walker, [14, 3, 5], [2, 0, 5], &mut Course::of(&steps));
        assert!(ticks < 160, "{ticks}");
    }
}

#[test]
fn a_mob_goes_around_ditches_lava_and_magma_if_there_is_a_bridge() {
    let strip = |bottom, state| [([7, bottom, 0], [9, -1, 9], state)];
    for strip in [
        strip(-6, "minecraft:air"),
        strip(-1, "minecraft:lava[level=0]"),
        strip(-1, "minecraft:magma_block"),
    ] {
        for walker in [ZOMBIE, COW] {
            let (_, trace) = walk(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&strip));
            assert!(passes(&trace, &[[7, 0, 10], [9, 0, 10]]), "{strip:?}");
        }
    }
}

#[test]
fn only_those_who_dare_go_over_magma_without_a_bridge() {
    let magma = [([7, -1, 0], [9, -1, 10], "minecraft:magma_block")];
    let found = |walker| search(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&magma));
    assert!(found(ZOMBIE).complete);
    let cow = found(COW);
    assert!(!cow.complete);
    // It goes as near as it can.
    assert_eq!(cow.places.last(), Some(&[6.5, 0.0, 5.5]));
}

#[test]
fn a_search_that_is_cut_short_does_not_end_on_magma() {
    let mut course = Course::of(&[([7, -1, 0], [9, -1, 9], "minecraft:magma_block")]);
    for limit in (1..150).step_by(12) {
        let start = [2.5, 0.0, 5.5];
        let found = find(start, [14.5, 0.0, 5.5], ZOMBIE, reach(limit), &mut course);
        if let Some([x, _, z]) = found.places.last() {
            assert!(!(7.0..10.0).contains(x) || *z > 10.0, "{limit}: {found:?}");
        }
    }
}

/// One that sinks.
const SINKER: Walker = Walker {
    floats: false,
    ..ZOMBIE
};

#[test]
fn a_mob_that_sinks_walks_on_the_ground_of_the_water() {
    // Six deep, with steps on the far side.
    let mut lake = Course::of(&[
        ([5, -6, 0], [12, -1, 10], "minecraft:water[level=0]"),
        ([8, -6, 0], [8, -6, 10], "minecraft:stone"),
        ([9, -6, 0], [9, -5, 10], "minecraft:stone"),
        ([10, -6, 0], [10, -4, 10], "minecraft:stone"),
        ([11, -6, 0], [11, -3, 10], "minecraft:stone"),
        ([12, -6, 0], [12, -2, 10], "minecraft:stone"),
    ]);
    let way = search(SINKER, [2, 0, 5], [14, 0, 5], &mut lake);
    assert!(
        way.complete && way.places.iter().any(|place| place[1] == -6.0),
        "{way:?}"
    );
    let (_, trace) = walk(SINKER, [6, -6, 5], [14, 0, 5], &mut lake);
    assert!(
        [[7, -6], [9, -4], [13, 0]].iter().all(|at| {
            let mut cells = trace
                .iter()
                .map(|place| place.map(|part| part.floor() as i32));
            cells.any(|[x, y, _]| [x, y] == *at)
        }),
        "{trace:?}"
    );
    // It does not get up a steep bank, where others swim.
    let mut pool = Course::of(&[([7, -2, 0], [9, -1, 10], "minecraft:water[level=0]")]);
    assert!(!search(SINKER, [2, 0, 5], [14, 0, 5], &mut pool).complete);
    assert!(search(ZOMBIE, [2, 0, 5], [14, 0, 5], &mut pool).complete);
}

#[test]
fn deep_water_counts_for_the_limit_of_a_search() {
    let mut sea = Course::of(&[([5, -60, 0], [16, -1, 10], "minecraft:water[level=0]")]);
    let look = |limit, sea: &mut Course| {
        let start = [2.5, 0.0, 5.5];
        let reach = Reach {
            range: 100.0,
            ..reach(limit)
        };
        find(start, [14.5, 0.0, 5.5], SINKER, reach, sea).looked_at
    };
    // All at once more than the limit is only what one place adds.
    let most_at_once = 3 * 60 / SUNK_PER_PLACE;
    for limit in [40, 100] {
        let looked_at = look(limit, &mut sea);
        assert!(looked_at <= limit + most_at_once, "{looked_at} of {limit}");
    }
}

#[test]
fn a_mob_swims_where_there_is_no_bridge_near() {
    let water = [([7, -2, 0], [9, -1, 10], "minecraft:water[level=0]")];
    for walker in [ZOMBIE, COW] {
        walk(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&water));
    }
}

#[test]
fn nobody_walks_over_a_fence_or_through_a_gap_that_is_too_small() {
    let fence = [(
        [8, 0, 0],
        [8, 0, 10],
        "minecraft:oak_fence[east=false,north=true,south=true,waterlogged=false,west=false]",
    )];
    assert!(!search(ZOMBIE, [2, 0, 5], [14, 0, 5], &mut Course::of(&fence)).complete);
    let gap = [wall([8, 0], [8, 4]), wall([8, 6], [8, 10])];
    let through = |walker| search(walker, [2, 0, 2], [14, 0, 2], &mut Course::of(&gap)).complete;
    assert!(through(ZOMBIE) && through(COW) && !through(SPIDER));
    let gap = [wall([8, 0], [8, 4]), wall([8, 7], [8, 10])];
    walk(SPIDER, [2, 0, 2], [14, 0, 2], &mut Course::of(&gap));
}

#[test]
fn a_mob_walks_over_blocks_a_little_lower_than_a_whole_one() {
    for state in [
        "minecraft:farmland[moisture=0]",
        "minecraft:dirt_path",
        "minecraft:soul_sand",
        "minecraft:stone_slab[type=bottom,waterlogged=false]",
    ] {
        for walker in [ZOMBIE, COW, SPIDER] {
            // Onto it from the grass, along it, and from it to the grass.
            let field = [([5, -1, 0], [11, -1, 10], state)];
            walk(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&field));
            let step = [([5, 0, 0], [11, 0, 10], state)];
            walk(walker, [2, 0, 5], [14, 0, 5], &mut Course::of(&step));
        }
    }
}

#[test]
fn a_mob_drops_only_as_deep_as_it_dares() {
    let platform = |top| [([0, 0, 0], [6, top, 10], "minecraft:stone")];
    let down = |top| {
        search(
            ZOMBIE,
            [2, top + 1, 5],
            [14, 0, 5],
            &mut Course::of(&platform(top)),
        )
    };
    assert!(down(2).complete);
    assert!(!down(3).complete);
}

#[test]
fn a_search_ends_at_its_limit_with_the_nearest_place() {
    let mut course = Course::of(&[
        wall([11, 2], [16, 2]),
        wall([11, 8], [16, 8]),
        wall([11, 2], [11, 8]),
    ]);
    let found = search(ZOMBIE, [2, 0, 5], [14, 0, 5], &mut course);
    assert!(!found.complete);
    assert_eq!(found.places.last(), Some(&[10.5, 0.0, 5.5]));
    let start = [2.5, 0.0, 5.5];
    let short = find(start, [14.5, 0.0, 5.5], ZOMBIE, reach(5), &mut course);
    assert_eq!(short.looked_at, 5);
    // A goal at the place itself needs no way.
    let here = find(start, start, ZOMBIE, reach(400), &mut course);
    assert!(here.complete && here.places.is_empty());
}

#[test]
fn a_place_that_was_dug_away_or_flooded_is_noticed() {
    let place = [8.5, 0.0, 5.5];
    let cell = [8, -1, 5];
    let still = |walker, from: Cell, to: Cell, state| {
        still_stands(place, walker, &mut Course::of(&[(from, to, state)]))
    };
    assert!(still(ZOMBIE, cell, cell, "minecraft:stone"));
    assert!(still(ZOMBIE, cell, cell, "minecraft:magma_block"));
    assert!(!still(COW, cell, cell, "minecraft:magma_block"));
    assert!(!still(ZOMBIE, [8, -9, 5], cell, "minecraft:air"));
    let feet = [8, 0, 5];
    assert!(!still(ZOMBIE, feet, feet, "minecraft:lava[level=0]"));
    assert!(!still(ZOMBIE, feet, feet, "minecraft:stone"));
}

#[test]
fn somebody_in_the_air_is_looked_for_on_the_ground() {
    let slab = "minecraft:stone_slab[type=bottom,waterlogged=false]";
    let mut course = Course::of(&[([3, 0, 3], [3, 0, 3], slab)]);
    // On the ground, just below the next block, in it, and much higher.
    for up in [0.0, 0.4, 0.997, 1.25, 3.0] {
        assert_eq!(grounded([1.5, up, 1.5], &mut course), [1.5, 0.0, 1.5]);
    }
    assert_eq!(grounded([3.5, 0.5, 3.5], &mut course), [3.5, 0.5, 3.5]);
    assert_eq!(grounded([1.5, 9.0, 1.5], &mut course), [1.5, 9.0, 1.5]);
}
