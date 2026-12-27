//! Tests of blocks put down one after the other: piles, sides, spikes, scaffolding, rails and
//! dust.
//!
//! Why: these blocks look at what is beside them and change what is there already, so a wrong
//! rule spoils what players built before.
//! Sources: every expected state was read from the official 26.3 server after the same clicks
//! (docs/provenance/blocks.md).

use std::collections::HashMap;

use super::*;
use crate::chunk_adapter::{SUPPORTED_PROTOCOL, SUPPORTED_VERSION};

const FLAGS: &[&str] = &["false", "true"];
const TIPS: &[&str] = &["tip", "tip_merge", "frustum", "middle", "base"];
const RAILS: &[&str] = &[
    "north_south",
    "east_west",
    "ascending_east",
    "ascending_west",
    "ascending_north",
    "ascending_south",
    "south_east",
    "south_west",
    "north_west",
    "north_east",
];
const DUST: &[&str] = &["none", "side", "up"];
const FAR: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7"];

/// Each block with its properties, their values, and the values it has by itself.
type Kind = (
    &'static str,
    &'static [(&'static str, &'static [&'static str], &'static str)],
);

const KINDS: &[Kind] = &[
    ("air", &[]),
    ("stone", &[]),
    ("dirt", &[]),
    ("dirt_path", &[]),
    (
        "snow",
        &[("layers", &["1", "2", "3", "4", "5", "6", "7", "8"], "1")],
    ),
    ("candle", &[("candles", &["1", "2", "3", "4"], "1")]),
    (
        "glow_lichen",
        &[
            ("down", FLAGS, "false"),
            ("east", FLAGS, "false"),
            ("north", FLAGS, "false"),
            ("south", FLAGS, "false"),
            ("up", FLAGS, "false"),
            ("waterlogged", FLAGS, "false"),
            ("west", FLAGS, "false"),
        ],
    ),
    (
        "pointed_dripstone",
        &[
            ("thickness", TIPS, "tip"),
            ("vertical_direction", &["up", "down"], "up"),
            ("waterlogged", FLAGS, "false"),
        ],
    ),
    (
        "scaffolding",
        &[
            ("bottom", FLAGS, "false"),
            ("distance", FAR, "7"),
            ("waterlogged", FLAGS, "false"),
        ],
    ),
    (
        "rail",
        &[
            ("shape", RAILS, "north_south"),
            ("waterlogged", FLAGS, "false"),
        ],
    ),
    (
        "powered_rail",
        &[
            ("powered", FLAGS, "false"),
            ("shape", RAILS, "north_south"),
            ("waterlogged", FLAGS, "false"),
        ],
    ),
    (
        "redstone_wire",
        &[
            ("east", DUST, "none"),
            ("north", DUST, "none"),
            ("power", &["0"], "0"),
            ("south", DUST, "none"),
            ("west", DUST, "none"),
        ],
    ),
];

/// Every state of the blocks above, and the plain name of each for the state it has by itself.
fn tables() -> RegistryTables {
    let mut ids = Vec::new();
    let mut next = 0;
    for (name, properties) in KINDS {
        let mut states = vec![(Vec::new(), true)];
        for (property, values, own) in *properties {
            let mut more = Vec::new();
            for (state, is_own) in &states {
                for value in *values {
                    let mut state: Vec<String> = state.clone();
                    state.push(format!("{property}={value}"));
                    more.push((state, *is_own && value == own));
                }
            }
            states = more;
        }
        for (state, is_own) in states {
            if !state.is_empty() {
                ids.push((format!("minecraft:{name}[{}]", state.join(",")), next));
            }
            if is_own {
                ids.push((format!("minecraft:{name}"), next));
            }
            next += 1;
        }
    }
    RegistryTables::new(
        SUPPORTED_VERSION,
        SUPPORTED_PROTOCOL,
        next + 1,
        1,
        ids,
        [("minecraft:plains".to_owned(), 0)],
    )
    .expect("tables")
}

struct World {
    tables: RegistryTables,
    tags: BlockTags,
    blocks: HashMap<BlockPos, u32>,
    yaw: f32,
    pitch: f32,
    sneaking: bool,
}

impl World {
    /// A floor of stone below 0, and a player who looks south and down.
    fn new() -> Self {
        let tables = tables();
        let stone = tables.state("minecraft:stone").expect("stone").id;
        let floor = (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, -1, z)));
        Self {
            blocks: floor.map(|pos| (pos, stone)).collect(),
            tables,
            tags: BlockTags::from_pairs(&[
                (
                    "minecraft:causes_suffocation",
                    &["minecraft:stone", "minecraft:dirt"],
                ),
                ("minecraft:replaceable", &["minecraft:air"]),
                ("minecraft:candles", &["minecraft:candle"]),
                (
                    "minecraft:rails",
                    &["minecraft:rail", "minecraft:powered_rail"],
                ),
            ]),
            yaw: 0.0,
            pitch: 40.0,
            sneaking: false,
        }
    }

    /// Clicks the `face` of the block at `pos` with `item`. Returns whether that changed much.
    fn click(&mut self, item: &str, pos: BlockPos, face: Face) -> bool {
        let air = self.tables.air_state();
        let item = format!("minecraft:{item}");
        let request = PlacementRequest {
            item: &item,
            clicked_pos: pos,
            face,
            cursor: [0.5; 3],
            yaw: self.yaw,
            pitch: self.pitch,
            sneaking: self.sneaking,
        };
        let edits = plan(&request, &self.tables, &self.tags, |at| {
            Some(self.blocks.get(&at).copied().unwrap_or(air))
        });
        let edits = edits.unwrap_or_default();
        let changed: Vec<BlockPos> = edits.iter().map(|(at, _)| *at).collect();
        self.blocks.extend(edits);
        let updates = neighbour_updates(&changed, &self.tables, &self.tags, |at| {
            Some(self.blocks.get(&at).copied().unwrap_or(air))
        });
        self.blocks.extend(updates);
        !changed.is_empty()
    }

    /// Puts `item` on the floor, or on what stands there at the height below `pos`.
    fn put(&mut self, item: &str, pos: BlockPos) -> bool {
        self.click(item, Face::Down.step(pos), Face::Up)
    }

    /// The value of a property of the block at `pos`; its name for `block`.
    fn read(&self, pos: BlockPos, property: &str) -> &str {
        let state = self.blocks.get(&pos).copied();
        let state = state.unwrap_or_else(|| self.tables.air_state());
        let (name, props) = parse_state_key(self.tables.state_name(state).expect("known"));
        if property == "block" {
            return name;
        }
        props.get(property).copied().unwrap_or("missing")
    }

    /// The sides of the dust at `pos`: east, north, south and west.
    fn dust(&self, pos: BlockPos) -> [&str; 4] {
        ["east", "north", "south", "west"].map(|side| self.read(pos, side))
    }
}

const HERE: BlockPos = (0, 0, 0);

#[test]
fn piles_grow_to_their_limit_and_not_for_who_sneaks() {
    let mut world = World::new();
    for candles in ["1", "2", "3", "4"] {
        assert!(world.click(
            "candle",
            if candles == "1" { (0, -1, 0) } else { HERE },
            Face::Up
        ));
        assert_eq!(world.read(HERE, "candles"), candles);
    }
    assert!(!world.click("candle", HERE, Face::Up), "a fifth candle");
    assert_eq!(world.read(HERE, "candles"), "4");

    // A side of the block beside it leads into the cell as well.
    let snow = (3, 0, 0);
    world.put("stone", (4, 0, 0));
    world.put("snow", snow);
    world.click("snow", (4, 0, 0), Face::West);
    assert_eq!(world.read(snow, "layers"), "2");

    let other = (0, 0, 4);
    world.put("candle", other);
    world.sneaking = true;
    world.click("candle", other, Face::Up);
    assert_eq!(world.read(other, "candles"), "1");
}

#[test]
fn lichen_covers_the_clicked_side_and_then_where_the_player_looks() {
    let mut world = World::new();
    world.put("stone", (0, 0, -1));
    world.put("stone", (-1, 0, 0));
    (world.yaw, world.pitch) = (180.0, 15.0);
    let sides = |world: &World| {
        ["down", "north", "south", "up", "west"].map(|side| world.read(HERE, side) == "true")
    };
    assert!(world.click("glow_lichen", (0, 0, -1), Face::South));
    assert_eq!(sides(&world), [false, true, false, false, false]);
    assert!(world.click("glow_lichen", HERE, Face::South));
    assert_eq!(sides(&world), [true, true, false, false, false]);
    assert!(world.click("glow_lichen", HERE, Face::South));
    assert_eq!(sides(&world), [true, true, false, false, true]);
    // The south and the top have nothing to hold it.
    assert!(!world.click("glow_lichen", HERE, Face::South));
}

#[test]
fn a_level_look_along_an_axis_takes_the_floor_before_the_other_wall() {
    let mut world = World::new();
    world.put("stone", (-1, 0, 0));
    world.put("stone", (0, 0, -1));
    (world.yaw, world.pitch) = (90.0, 0.0);
    world.click("glow_lichen", (-1, 0, 0), Face::East);
    world.click("glow_lichen", HERE, Face::East);
    assert_eq!(world.read(HERE, "down"), "true");
    assert_eq!(world.read(HERE, "north"), "false");
}

#[test]
fn spikes_are_thick_behind_and_merge_where_tips_meet() {
    let mut world = World::new();
    for height in 0..4 {
        world.put("pointed_dripstone", (0, height, 0));
    }
    let spike = [0, 1, 2, 3].map(|height| world.read((0, height, 0), "thickness").to_owned());
    assert_eq!(spike, ["base", "middle", "frustum", "tip"]);

    // One hangs over another. Who sneaks leaves both tips as they are.
    for (x, sneaking, tip) in [(4, false, "tip_merge"), (6, true, "tip")] {
        let stone = world.blocks[&(0, -1, 0)];
        world.blocks.insert((x, 2, 0), stone);
        world.sneaking = false;
        world.click("pointed_dripstone", (x, 2, 0), Face::Down);
        assert_eq!(world.read((x, 1, 0), "vertical_direction"), "down");
        world.sneaking = sneaking;
        world.put("pointed_dripstone", (x, 0, 0));
        assert_eq!(world.read((x, 0, 0), "vertical_direction"), "up");
        assert_eq!(world.read((x, 0, 0), "thickness"), tip);
        assert_eq!(world.read((x, 1, 0), "thickness"), tip);
    }
}

#[test]
fn scaffolding_is_carried_up_or_ahead_and_reaches_six_blocks() {
    let mut world = World::new();
    world.put("stone", HERE);
    let foot = (0, 1, 0);
    world.put("scaffolding", foot);
    assert_eq!(world.read(foot, "distance"), "0");
    assert_eq!(world.read(foot, "bottom"), "false");
    // A click on a side builds up.
    world.click("scaffolding", foot, Face::East);
    assert_eq!(world.read((0, 2, 0), "distance"), "0");
    // A click on the top builds ahead, here to the east.
    world.yaw = -90.0;
    for far in 1..=6 {
        assert!(world.click("scaffolding", foot, Face::Up));
        assert_eq!(world.read((far, 1, 0), "distance"), far.to_string());
        assert_eq!(world.read((far, 1, 0), "bottom"), "true");
    }
    world.click("scaffolding", foot, Face::Up);
    assert_eq!(world.read((7, 1, 0), "block"), "minecraft:air");
}

#[test]
fn rails_bend_climb_and_turn_those_beside_them() {
    let mut world = World::new();
    for pos in [HERE, (0, 0, 1), (1, 0, 1)] {
        world.put("rail", pos);
    }
    assert_eq!(world.read(HERE, "shape"), "north_south");
    assert_eq!(world.read((0, 0, 1), "shape"), "north_east");
    assert_eq!(world.read((1, 0, 1), "shape"), "east_west");

    // Powered rails make no curves; the old one gives way.
    let mut world = World::new();
    for pos in [HERE, (0, 0, 1), (1, 0, 1)] {
        world.put("powered_rail", pos);
    }
    assert_eq!(world.read((0, 0, 1), "shape"), "east_west");

    // The south and the east win where more meet.
    let mut world = World::new();
    for (pos, yaw) in [
        ((0, 0, 1), 0.0),
        ((0, 0, -1), 0.0),
        ((1, 0, 0), 90.0),
        ((-1, 0, 0), 90.0),
        (HERE, 0.0),
    ] {
        world.yaw = yaw;
        world.put("rail", pos);
    }
    assert_eq!(world.read(HERE, "shape"), "south_east");

    let mut world = World::new();
    world.put("stone", HERE);
    world.put("rail", (0, 1, 0));
    world.put("rail", (1, 0, 0));
    assert_eq!(world.read((0, 1, 0), "shape"), "east_west");
    assert_eq!(world.read((1, 0, 0), "shape"), "ascending_west");
}

#[test]
fn a_new_rail_does_not_climb_to_one_that_has_both_ends_taken() {
    let mut world = World::new();
    for x in 0..=1 {
        for z in -1..=1 {
            world.put("stone", (x, 0, z));
        }
    }
    for z in -1..=1 {
        world.put("rail", (0, 1, z));
    }
    world.yaw = 90.0;
    world.put("rail", (-1, 0, 0));
    assert_eq!(world.read((0, 1, 0), "shape"), "north_south");
    assert_eq!(world.read((-1, 0, 0), "shape"), "east_west");
}

#[test]
fn dust_is_a_cross_alone_and_runs_to_what_is_beside_it() {
    let mut world = World::new();
    world.put("redstone", HERE);
    assert_eq!(world.dust(HERE), ["side"; 4]);
    world.put("redstone", (1, 0, 0));
    assert_eq!(world.dust(HERE), ["side", "none", "none", "side"]);
    world.put("redstone", (1, 0, 1));
    assert_eq!(world.dust((1, 0, 0)), ["none", "none", "side", "side"]);
    assert_eq!(world.dust((1, 0, 1)), ["none", "side", "side", "none"]);

    // Up a block with dust on it.
    let mut world = World::new();
    world.put("stone", HERE);
    world.put("redstone", (0, 1, 0));
    world.put("redstone", (1, 0, 0));
    assert_eq!(world.dust((1, 0, 0)), ["side", "none", "none", "up"]);
    assert_eq!(world.dust((0, 1, 0)), ["side", "none", "none", "side"]);
}

#[test]
fn a_path_put_under_a_solid_block_is_dirt() {
    let mut world = World::new();
    world.put("dirt_path", HERE);
    assert_eq!(world.read(HERE, "block"), "minecraft:dirt_path");
    let stone = world.blocks[&(0, -1, 0)];
    world.blocks.insert((3, 1, 0), stone);
    world.put("dirt_path", (3, 0, 0));
    assert_eq!(world.read((3, 0, 0), "block"), "minecraft:dirt");
}
