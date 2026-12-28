//! Items that slide, float, burn and merge.
//!
//! Sources: docs/provenance/items-on-the-ground.md.

use super::super::scorch::Flames;
use super::*;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::server::game::explosion::shapes::Cuboid;
use crate::server::game::falling::tests::{add_player, test_game};
use crate::server::game::fluids::tests::fill_floor;
use crate::server::items::ItemTable;
use crate::storage::entities::GroundItem;
use std::path::PathBuf;

/// Ground up to a height, and a wall.
struct Yard {
    top: f64,
    wall: i32,
}

impl Blocks for Yard {
    fn each_box(&mut self, [x, y, _]: [i32; 3], take: &mut dyn FnMut(&Cuboid)) {
        let filled = self.top - f64::from(y);
        if filled >= 1.0 || x >= self.wall {
            take(&Cuboid::WHOLE);
        } else if filled > 0.0 {
            const PARTS: f64 = 16.0;
            take(&Cuboid::new([0.0; 3], [PARTS, filled * PARTS, PARTS]));
        }
    }
}

/// A yard whose ground is of one block.
struct Paved(Yard, &'static str);

impl Blocks for Paved {
    fn each_box(&mut self, cell: [i32; 3], take: &mut dyn FnMut(&Cuboid)) {
        self.0.each_box(cell, take);
    }

    fn footing(&mut self, _cell: [i32; 3]) -> Option<Ground> {
        Some(Ground::of(self.1))
    }
}

const OPEN: Yard = Yard {
    top: 0.0,
    wall: i32::MAX,
};

fn stone(count: u16) -> ItemStack {
    ItemStack::try_new("minecraft:stone", count, 64).expect("stone")
}

fn dropped(position: [f64; 3], velocity: [f64; 3]) -> Dropped {
    Dropped {
        entity_id: 1,
        item: GroundItem::new([0; 16], stone(1), position, velocity, 0),
        resting: false,
        wet: None,
        flames: Flames::default(),
        has_crossed: false,
        known: Known::new(position, velocity, 0),
        news: Vec::new(),
        saved_in: None,
    }
}

/// Still water with its surface at that height, or a stream along z.
fn water(surface: f64, item: &Dropped, runs: f64) -> Option<Wet> {
    let depth = surface - item.item.position[1];
    (depth > 0.0).then_some(Wet {
        kind: FluidKind::Water,
        depth,
        stream: [0.0, 0.0, runs],
        paddles: false,
    })
}

fn assert_at(item: &Dropped, official: [f64; 3], what: &str) {
    for (is, should) in item.item.position.iter().zip(official) {
        assert!(
            (is - should).abs() < 1.0e-3,
            "{what}: {:?} instead of {official:?}",
            item.item.position
        );
    }
}

#[test]
fn it_slides_as_far_as_on_the_official_server() {
    // The block, its height, and how far one with 0.3 gets in 20 and 40 ticks.
    for (block, top, soon, later) in [
        ("minecraft:grass_block", 0.0, 0.7274, 0.7274),
        ("minecraft:ice", 0.0, 4.1992, 6.0708),
        ("minecraft:blue_ice", 0.0, 4.531, 6.9557),
        ("minecraft:soul_sand", -0.125, 0.4777, 0.4777),
        ("minecraft:honey_block", -0.0625, 0.4537, 0.4537),
    ] {
        let mut yard = Yard { top, ..OPEN };
        let mut item = dropped([0.0; 3], [0.0, 0.0, 0.3]);
        for far in [soon, later] {
            for _ in 0..20 {
                item.advance(Ground::of(block), &mut yard);
            }
            assert_at(&item, [0.0, top, far], block);
        }
    }
}

#[test]
fn slime_and_beds_throw_it_up_as_on_the_official_server() {
    /// How far a speed may be off, since the first speed of a dropped item is partly chance.
    const CLOSE: f64 = 0.03;
    /// The height above the block from which a player 6 or 14 blocks up drops it, and the speed
    /// that it gets from a hand that points down.
    const HAND: f64 = 1.32;
    const THROWN: [f64; 3] = [0.0, -0.2, 0.0];
    for (block, top, up, official) in [
        ("minecraft:slime_block", 1.0, 6.0, 0.565),
        ("minecraft:slime_block", 1.0, 14.0, 0.741),
        ("minecraft:white_bed[part=foot]", 0.5625, 6.0, 0.422),
        ("minecraft:white_bed[part=foot]", 0.5625, 14.0, 0.563),
        ("minecraft:stone", 1.0, 14.0, 0.0),
    ] {
        let mut item = dropped([0.5, 1.0 + up + HAND, 0.5], THROWN);
        let mut yard = Paved(Yard { top, ..OPEN }, block);
        let landed = (0..60).any(|_| {
            item.advance(Ground::PLAIN, &mut yard);
            item.item.on_ground
        });
        let speed = item.item.velocity[1];
        assert!(
            landed && (speed - official).abs() < CLOSE,
            "{block} {up}: {speed}"
        );
    }
}

#[test]
fn it_floats_up_and_sinks_as_on_the_official_server() {
    const SURFACE: f64 = -1.0 / 9.0;
    let ground = Ground::PLAIN;
    let track = |from: [f64; 3], speed: [f64; 3], wall: i32, checks: &[(u32, [f64; 3])]| {
        let mut yard = Yard { top: -3.0, wall };
        let mut item = dropped(from, speed);
        for tick in 1..=checks.last().expect("checks").0 {
            item.wet = water(SURFACE, &item, 0.0);
            item.advance(ground, &mut yard);
            if let Some((_, official)) = checks.iter().find(|check| check.0 == tick) {
                assert_at(&item, *official, &format!("tick {tick}"));
            }
        }
    };
    let deep = [(4, [0.0, -2.4951, 0.0]), (20, [0.0, -2.4072, 0.0])];
    track([0.0, -2.5, 0.0], [0.0; 3], 99, &deep);
    let falls = [(11, [0.0, -0.4717, 0.0]), (17, [0.0, -2.6909, 0.0])];
    track([0.0, 2.0, 0.0], [0.0; 3], 99, &falls);
    let thrown = [
        (6, [1.1416, -0.2417, 1.1416]),
        (21, [3.2886, -1.9539, 3.2886]),
    ];
    track([0.0; 3], [0.2, 0.1, 0.2], 99, &thrown);
    let wall = [(13, [3.3308, -1.2651, 0.0]), (14, [3.375, -1.3542, 0.0])];
    // The wall was half a block nearer there.
    let wall = wall.map(|(tick, [x, y, z])| (tick, [x + 0.5, y, z]));
    track([0.5, 0.0, 0.0], [0.3, 0.0, 0.0], 4, &wall);
}

#[test]
fn a_stream_takes_it_along() {
    const SURFACE: f64 = -1.0 / 9.0;
    let ground = Ground::PLAIN;
    let mut item = dropped([0.0, -0.2368, 0.0], [0.0, -0.1152, 0.014]);
    let official = [
        [0.0, -0.3516, 0.0278],
        [0.0, -0.4636, 0.0823],
        [0.0, -0.5728, 0.1631],
        [0.0, -0.6794, 0.269],
    ];
    for place in official {
        item.wet = water(SURFACE, &item, 1.0);
        item.advance(ground, &mut Yard { top: -1.0, ..OPEN });
        item.drift();
        assert_at(&item, place, "in the stream");
    }
}

#[test]
fn lava_takes_it_along_slowly() {
    let mut item = dropped([0.0, -0.2993, 0.0], [0.0; 3]);
    let mut speeds = Vec::new();
    for _ in 0..18 {
        item.wet = water(-1.0 / 9.0, &item, 1.0).map(|wet| Wet {
            kind: FluidKind::Lava,
            ..wet
        });
        let before = item.item.position[2];
        item.advance(Ground::PLAIN, &mut Yard { top: -1.0, ..OPEN });
        item.drift();
        speeds.push(item.item.position[2] - before);
    }
    // How far it went in each three ticks, once the lava has it.
    let ways = speeds[2..].chunks(3).map(|three| three.iter().sum::<f64>());
    let official = [0.0422, 0.0713, 0.0947, 0.1138, 0.1289];
    for (way, official) in ways.zip(official) {
        assert!((way - official).abs() < 3.0e-4, "{speeds:?}");
    }
}

fn yard() -> (Game, PathBuf) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, 63, 0..16, 0..16);
    game.items = ItemTable::from_pairs(&[("minecraft:stone", 64), ("minecraft:iron_sword", 1)]);
    let _told = add_player(&mut game, 1, [8.5, 64.0, 14.5]);
    (game, dir)
}

/// How many are in each stack that is left after some time.
fn left(items: &[(f64, ItemStack)], ticks: u32) -> Vec<u16> {
    let (mut game, dir) = yard();
    for (x, stack) in items {
        game.add_item(stack.clone(), [2.0 + x, 64.0, 2.0], [0.0; 3], 10);
    }
    for _ in 0..ticks {
        game.tick_drops();
        game.tick += 1;
    }
    let mut counts: Vec<_> = game
        .drops
        .values()
        .map(|item| (item.entity_id, item.item.stack.count()))
        .collect();
    counts.sort_unstable();
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
    counts.into_iter().map(|(_, count)| count).collect()
}

#[test]
fn items_of_one_kind_that_lie_near_merge_after_two_seconds() {
    let one = |x| (x, stone(1));
    assert_eq!(left(&[one(0.0), one(0.0)], 39), [1, 1]);
    assert_eq!(left(&[one(0.0), one(0.0)], 40), [2]);
    assert_eq!(left(&[(0.0, stone(3)), (0.7, stone(2))], 40), [5]);
    assert_eq!(left(&[(0.0, stone(2)), (0.8, stone(2))], 90), [2, 2]);
    assert_eq!(left(&[(0.0, stone(40)), (0.0, stone(40))], 90), [40, 40]);
    let five = [0.0, 0.3, 1.2, 1.9, 3.0].map(one);
    assert_eq!(left(&five, 40), [2, 2, 1]);
    let sword = ItemStack::try_new("minecraft:iron_sword", 1, 1).expect("sword");
    assert_eq!(left(&[(0.0, sword.clone()), (0.0, sword)], 90), [1, 1]);
}

#[test]
fn viewers_can_follow_it_from_where_it_appeared() {
    let mut item = dropped([0.0, 1.32, 0.0], [0.0, -0.05, 0.26]);
    let mut seen = item.known.position();
    for tick in 1..=40_i16 {
        let before = item.item.velocity;
        item.item.age = tick;
        item.advance(Ground::PLAIN, &mut Yard { ..OPEN });
        for packet in item.news(before) {
            let mut body = packet.body.as_slice();
            match packet.id {
                clientbound::MOVE_ENTITY_POS => {
                    // The entity, how many steps, and how long they take: a byte each.
                    body = &body[3..];
                    for (axis, part) in seen.iter_mut().zip(body.as_chunks::<2>().0) {
                        *axis += f64::from(i16::from_be_bytes(*part)) / UNITS;
                    }
                }
                clientbound::ENTITY_POSITION_SYNC => {
                    body = &body[2..];
                    for (axis, part) in seen.iter_mut().zip(body.as_chunks::<8>().0) {
                        *axis = f64::from_be_bytes(*part);
                    }
                }
                _ => {}
            }
        }
        if tick % UPDATE_TICKS == 0 {
            for (seen, is) in seen.iter().zip(item.item.position) {
                assert!((seen - is).abs() < 1.0e-3, "tick {tick}: {seen} is {is}");
            }
        }
    }
    assert!(seen[2] > 1.0, "{seen:?}");
}

#[test]
fn a_heap_of_a_thousand_becomes_full_stacks() {
    let heap: Vec<_> = (0..1_000).map(|_| (0.0, stone(1))).collect();
    let counts = left(&heap, 200);
    assert!(counts.len() < 40, "{counts:?}");
    assert_eq!(
        counts.iter().map(|count| u32::from(*count)).sum::<u32>(),
        1_000
    );
}

#[test]
fn netherite_does_not_burn() {
    let (mut game, dir) = yard();
    let ingot = ItemStack::try_new("minecraft:netherite_ingot", 1, 64).expect("ingot");
    let lava = Some(Wet {
        kind: FluidKind::Lava,
        depth: 0.5,
        stream: [0.0; 3],
        paddles: false,
    });
    for (stack, burns) in [(stone(1), true), (ingot, false)] {
        let mut item = dropped([2.5, 70.0, 2.5], [0.0; 3]);
        item.item.stack = stack;
        item.wet = lava;
        let gone = (0..9).any(|_| game.harms_item(&mut item, [2.5, 70.0, 2.5], lava));
        assert_eq!(gone, burns);
    }
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
}
