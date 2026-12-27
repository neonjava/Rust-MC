//! Tests of growth in a small world, without the official data.
//!
//! Why: growth is made of chances. These tests roll them often enough to see
//! the rates that were measured on the official server, and check what must
//! never happen, such as grass that grows into a wall.

use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::chunk_adapter::RegistryTables;
use crate::server::game::fluids::tests::{make_game, set_named, tables_with};
use crate::vanilla::feature::BlockTags;

/// The height that the plants of these tests stand on.
const GROUND: i32 = 63;
const CHUNKS: [(i32, i32); 9] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (0, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

fn tables() -> Arc<RegistryTables> {
    let mut names: Vec<String> = [
        "minecraft:farmland[moisture=0]",
        "minecraft:farmland[moisture=1]",
        "minecraft:farmland[moisture=6]",
        "minecraft:farmland[moisture=7]",
        "minecraft:water[level=0]",
        "minecraft:short_grass",
        "minecraft:tall_grass[half=lower]",
        "minecraft:tall_grass[half=upper]",
        "minecraft:cactus_flower",
        "minecraft:kelp_plant",
        "minecraft:melon",
        "minecraft:bush",
        "minecraft:oak_log",
        "minecraft:coarse_dirt",
        "minecraft:dirt_path",
        "minecraft:oak_fence_gate[in_wall=false]",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut ages = |name: &str, count: u32| {
        names.extend((0..count).map(|age| format!("minecraft:{name}[age={age}]")));
    };
    ages("wheat", 8);
    ages("beetroots", 4);
    ages("melon_stem", 8);
    ages("sugar_cane", 16);
    ages("cactus", 16);
    ages("kelp", 26);
    for facing in ["north", "south", "west", "east"] {
        names.push(format!("minecraft:attached_melon_stem[facing={facing}]"));
    }
    for age in 0..2 {
        for leaves in ["none", "small", "large"] {
            for stage in 0..2 {
                names.push(format!(
                    "minecraft:bamboo[age={age},leaves={leaves},stage={stage}]"
                ));
            }
        }
    }
    for distance in 1..=7 {
        for persistent in [false, true] {
            names.push(format!(
                "minecraft:oak_leaves[distance={distance},persistent={persistent}]"
            ));
        }
    }
    tables_with(names)
}

fn tags() -> BlockTags {
    let farmland: &[&str] = &["minecraft:farmland"];
    let earth: &[&str] = &["minecraft:grass_block", "minecraft:dirt"];
    let tilled: &[&str] = &[
        "minecraft:grass_block",
        "minecraft:dirt",
        "minecraft:dirt_path",
    ];
    BlockTags::from_pairs(&[
        ("minecraft:grows_crops", farmland),
        ("minecraft:supports_crops", farmland),
        ("minecraft:supports_melon_stem", farmland),
        ("minecraft:supports_melon_stem_fruit", earth),
        ("minecraft:supports_vegetation", earth),
        ("minecraft:maintains_farmland", &["minecraft:wheat"]),
        ("minecraft:turns_into_farmland", tilled),
        ("minecraft:supports_sugar_cane", earth),
        ("minecraft:supports_cactus", &["minecraft:sand"]),
        ("minecraft:supports_bamboo", earth),
        ("minecraft:leaves", &["minecraft:oak_leaves"]),
        ("minecraft:logs", &["minecraft:oak_log"]),
        (
            "minecraft:prevents_nearby_leaf_decay",
            &["minecraft:oak_log"],
        ),
    ])
}

/// A small world that is gone when the test is over.
struct Garden {
    game: Game,
    dir: PathBuf,
}

impl Drop for Garden {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Garden {
    fn new() -> Self {
        Self::with(tags())
    }

    fn with(tags: BlockTags) -> Self {
        let (game, dir) = make_game(tables(), tags, &CHUNKS);
        Self { game, dir }
    }

    /// One where only what presses the ground is known.
    fn pressed() -> Self {
        Self::with(BlockTags::from_pairs(&[
            ("minecraft:replaceable", &["minecraft:short_grass"]),
            ("minecraft:fence_gates", &["minecraft:oak_fence_gate"]),
        ]))
    }

    /// Makes the square of ground from `-side` to `side` of `block`.
    fn lay(&mut self, side: i32, block: &str) {
        for x in -side..=side {
            for z in -side..=side {
                set_named(&mut self.game, (x, GROUND, z), block);
            }
        }
    }

    /// `key` on the ground at `(x, z)`, without a look at what holds it.
    fn plant(&mut self, (x, z): (i32, i32), key: &str) {
        let state = self.game.source.tables.state(key).expect(key).id;
        self.game.store.set_block(x, GROUND + 1, z, state);
    }

    fn at(&self, pos: Pos) -> String {
        self.game.key_at(pos).expect("a loaded block").to_owned()
    }

    fn tick(&mut self, pos: Pos) {
        let state = self.game.store.block(pos.0, pos.1, pos.2).expect("loaded");
        self.game.grow(pos, state);
    }

    /// How often the plant `key` in the middle changes in `times` ticks.
    fn grown(&mut self, key: &str, times: u32) -> u32 {
        let mut grown = 0;
        for _ in 0..times {
            self.plant((0, 0), key);
            self.tick(MIDDLE);
            grown += u32::from(self.at(MIDDLE) != key);
        }
        grown
    }
}

const MIDDLE: Pos = (0, GROUND + 1, 0);
const ROLLS: u32 = 6_000;

/// Whether `count` of the rolls is one in `times`, give or take a sixth.
fn is_one_in(count: u32, times: f64) -> bool {
    let expected = f64::from(ROLLS) / times;
    (f64::from(count) - expected).abs() < expected / 6.0
}

#[test]
fn views_that_overlap_tick_each_chunk_once() {
    let spans = covered([((0, 0), 2), ((3, 1), 2), ((20, 0), 0)].into_iter());
    let mut chunks: Vec<(i32, i32)> = spans
        .iter()
        .flat_map(|span| (span.from..=span.to).map(|x| (x, span.z)))
        .collect();
    let all = chunks.len();
    chunks.sort_unstable();
    chunks.dedup();
    assert_eq!(chunks.len(), all, "no chunk twice");
    // Two squares of 25 chunks share two columns of four rows.
    assert_eq!(all, 25 + 25 - 8 + 1);
    assert!(covered(std::iter::empty()).is_empty());
}

#[test]
fn a_chunk_at_the_edge_of_the_loaded_ones_waits() {
    let mut garden = Garden::new();
    // As far as the chunk to the east, and no block outside the loaded ones.
    garden.lay(16, "minecraft:farmland[moisture=0]");
    let mut picked_in = |chunk| {
        let mut picked = Vec::new();
        let game = &mut garden.game;
        let picks = 1_000;
        game.store
            .pick_growing(chunk, &game.growers, picks, &mut game.random, &mut picked);
        picked.len()
    };
    assert!(picked_in((0, 0)) > 0);
    assert_eq!(picked_in((1, 0)), 0, "a chunk beside it is missing");
    assert_eq!(picked_in((2, 0)), 0, "not loaded");
}

#[test]
fn wheat_grows_at_the_measured_rates() {
    let mut garden = Garden::new();
    let wheat = "minecraft:wheat[age=0]";
    // All dry: soil 4 - 1 + ... = 1 + 1 + 8 / 4 = 4, one in seven.
    garden.lay(1, "minecraft:farmland[moisture=0]");
    let dry = garden.grown(wheat, ROLLS);
    assert!(is_one_in(dry, 7.0), "dry: {dry}");
    // All wet: 1 + 3 + 6 = 10, one in three.
    garden.lay(1, "minecraft:farmland[moisture=7]");
    let wet = garden.grown(wheat, ROLLS);
    assert!(is_one_in(wet, 3.0), "wet: {wet}");
    // A row keeps the rate, wheat at a corner halves the soil: one in six.
    garden.plant((1, 0), wheat);
    garden.plant((-1, 0), wheat);
    let row = garden.grown(wheat, ROLLS);
    assert!(is_one_in(row, 3.0), "in a row: {row}");
    garden.plant((1, 1), wheat);
    let crowded = garden.grown(wheat, ROLLS);
    assert!(is_one_in(crowded, 6.0), "crowded: {crowded}");
    // Fully grown.
    assert_eq!(garden.grown("minecraft:wheat[age=7]", 100), 0);
}

#[test]
fn a_ripe_stem_bears_one_fruit_and_goes_back_when_it_is_gone() {
    let mut garden = Garden::new();
    garden.lay(2, "minecraft:dirt");
    set_named(
        &mut garden.game,
        (0, GROUND, 0),
        "minecraft:farmland[moisture=7]",
    );
    garden.plant((0, 0), "minecraft:melon_stem[age=7]");
    for _ in 0..200 {
        garden.tick(MIDDLE);
    }
    let fruit: Vec<Pos> = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .map(|(x, z)| (*x, GROUND + 1, *z))
        .filter(|at| garden.at(*at) == "minecraft:melon")
        .collect();
    assert_eq!(fruit.len(), 1);
    assert!(
        garden
            .at(MIDDLE)
            .starts_with("minecraft:attached_melon_stem")
    );

    set_named(&mut garden.game, fruit[0], "minecraft:air");
    assert_eq!(garden.at(MIDDLE), "minecraft:melon_stem[age=7]");
}

#[test]
fn farmland_dries_without_water_and_turns_to_dirt_without_a_crop() {
    let mut garden = Garden::new();
    let soil = (0, GROUND, 0);
    set_named(&mut garden.game, soil, "minecraft:farmland[moisture=1]");
    garden.plant((0, 0), "minecraft:wheat[age=0]");
    garden.tick(soil);
    garden.tick(soil);
    assert_eq!(garden.at(soil), "minecraft:farmland[moisture=0]");
    // Four blocks away and one block up is near enough, five is not.
    set_named(
        &mut garden.game,
        (4, GROUND + 1, 4),
        "minecraft:water[level=0]",
    );
    garden.tick(soil);
    assert_eq!(garden.at(soil), "minecraft:farmland[moisture=7]");
    set_named(&mut garden.game, (4, GROUND + 1, 4), "minecraft:air");
    set_named(&mut garden.game, (5, GROUND, 0), "minecraft:water[level=0]");
    garden.tick(soil);
    assert_eq!(garden.at(soil), "minecraft:farmland[moisture=6]");

    set_named(&mut garden.game, soil, "minecraft:farmland[moisture=0]");
    garden.plant((0, 0), "minecraft:air");
    garden.tick(soil);
    assert_eq!(garden.at(soil), "minecraft:dirt");
}

#[test]
fn a_path_turns_to_dirt_a_tick_after_a_solid_block_stands_on_it() {
    for (above, stays) in [
        ("minecraft:stone", false),
        ("minecraft:short_grass", true),
        // Feet have room below a gate.
        ("minecraft:oak_fence_gate[in_wall=false]", true),
    ] {
        for ground in ["minecraft:dirt_path", "minecraft:farmland[moisture=0]"] {
            let mut garden = Garden::pressed();
            let soil = (0, GROUND, 0);
            set_named(&mut garden.game, soil, ground);
            set_named(&mut garden.game, MIDDLE, above);
            assert_eq!(garden.at(soil), ground, "{above} was only just put there");
            garden.game.tick();
            garden.game.tick();
            let expected = if stays { ground } else { "minecraft:dirt" };
            assert_eq!(garden.at(soil), expected, "under {above}");
        }
    }
}

#[test]
fn a_path_stays_when_the_block_on_it_is_gone_in_time() {
    let mut garden = Garden::pressed();
    let soil = (0, GROUND, 0);
    set_named(&mut garden.game, soil, "minecraft:dirt_path");
    set_named(&mut garden.game, MIDDLE, "minecraft:stone");
    set_named(&mut garden.game, MIDDLE, "minecraft:air");
    garden.game.tick();
    garden.game.tick();
    assert_eq!(garden.at(soil), "minecraft:dirt_path");
}

#[test]
fn cane_and_cactus_stop_at_three_blocks() {
    let mut garden = Garden::new();
    for (ground, name) in [
        ("minecraft:grass_block[snowy=false]", "minecraft:sugar_cane"),
        ("minecraft:sand", "minecraft:cactus"),
    ] {
        garden.lay(1, ground);
        for y in 1..6 {
            set_named(&mut garden.game, (0, GROUND + y, 0), "minecraft:air");
        }
        garden.plant((0, 0), &format!("{name}[age=0]"));
        for _ in 0..16 {
            garden.tick(MIDDLE);
        }
        // Sixteen ticks: fifteen to the full age, one to rise.
        let second = garden.at(up(MIDDLE));
        assert!(
            second == format!("{name}[age=0]") || second == "minecraft:cactus_flower",
            "{second}"
        );
        for _ in 0..100 {
            for y in 1..5 {
                garden.tick((0, GROUND + y, 0));
            }
        }
        // Not the flower on top of a cactus.
        let block = format!("{name}[");
        let height = (1..6)
            .take_while(|y| garden.at((0, GROUND + y, 0)).starts_with(&block))
            .count();
        assert!(height <= 3, "{name} is {height} high");
    }
}

#[test]
fn bamboo_shows_the_leaves_of_its_height_and_ends() {
    let mut garden = Garden::new();
    garden.lay(1, "minecraft:dirt");
    garden.plant((0, 0), "minecraft:bamboo[age=0,leaves=none,stage=0]");
    let mut top = MIDDLE;
    for _ in 0..1_000 {
        garden.tick(top);
        while garden.at(up(top)).starts_with("minecraft:bamboo") {
            top = up(top);
        }
    }
    let height = top.1 - GROUND;
    assert!((12..=16).contains(&height), "{height} blocks");
    let leaves: Vec<String> = (0..4)
        .map(|n| garden.at((0, top.1 - n, 0)))
        .map(|key| value(&key, "leaves").unwrap_or("").to_owned())
        .collect();
    assert_eq!(leaves, ["large", "large", "small", "none"]);
    assert_eq!(number(&garden.at(top), "stage"), Some(1));
}

#[test]
fn grass_spreads_to_dirt_but_not_under_a_block() {
    let mut garden = Garden::new();
    garden.lay(1, "minecraft:dirt");
    let grass = "minecraft:grass_block[snowy=false]";
    set_named(&mut garden.game, (0, GROUND, 0), grass);
    set_named(&mut garden.game, (1, GROUND + 1, 1), "minecraft:stone");
    for _ in 0..500 {
        garden.tick((0, GROUND, 0));
    }
    assert_eq!(garden.at((1, GROUND, 0)), grass);
    assert_eq!(garden.at((1, GROUND, 1)), "minecraft:dirt");
}

#[test]
fn leaves_rot_once_their_trunk_is_gone() {
    let mut garden = Garden::new();
    let log = (0, GROUND + 1, 0);
    set_named(&mut garden.game, log, "minecraft:oak_log");
    for x in 1..=3 {
        garden.plant(
            (x, 0),
            &format!("minecraft:oak_leaves[distance={x},persistent=false]"),
        );
    }
    garden.plant((-1, 0), "minecraft:oak_leaves[distance=1,persistent=true]");
    let near = (1, GROUND + 1, 0);
    garden.tick(near);
    assert!(garden.at(near).starts_with("minecraft:oak_leaves"));

    set_named(&mut garden.game, log, "minecraft:air");
    for _ in 0..40 {
        garden.game.tick();
    }
    for x in 1..=3 {
        let at = (x, GROUND + 1, 0);
        assert_eq!(number(&garden.at(at), "distance"), Some(7), "leaf {x}");
        garden.tick(at);
        assert_eq!(garden.at(at), "minecraft:air");
    }
    // What a player placed stays.
    let placed = (-1, GROUND + 1, 0);
    garden.tick(placed);
    assert!(garden.at(placed).starts_with("minecraft:oak_leaves"));
}

#[test]
fn a_cut_plant_gets_a_new_tip() {
    let mut garden = Garden::new();
    set_named(&mut garden.game, (0, GROUND, 0), "minecraft:sand");
    garden.plant((0, 0), "minecraft:kelp_plant");
    garden.game.put(up(MIDDLE), "minecraft:kelp[age=25]");
    assert_eq!(garden.at(MIDDLE), "minecraft:kelp_plant");
    garden.game.put(up(MIDDLE), "minecraft:water[level=0]");
    assert!(garden.at(MIDDLE).starts_with("minecraft:kelp["));
}

#[test]
fn only_a_fall_tramples_farmland() {
    let mut garden = Garden::new();
    let feet = [0.5, f64::from(GROUND) + 0.9375, 0.5];
    let soil = (0, GROUND, 0);
    let mut trampled = |height: f64, room: Option<f64>| {
        (0..200)
            .filter(|_| {
                set_named(&mut garden.game, soil, "minecraft:farmland[moisture=0]");
                garden.game.trample(feet, height, room);
                garden.at(soil) == "minecraft:dirt"
            })
            .count()
    };
    assert_eq!(trampled(0.5, None), 0, "a step down");
    let jump = trampled(1.0, None);
    assert!((60..140).contains(&jump), "half of {jump}");
    assert_eq!(trampled(1.5, None), 200);
    assert_eq!(trampled(5.0, Some(0.2)), 0, "a chicken");
    assert_eq!(trampled(5.0, Some(0.9)), 200, "a cow");
}

#[test]
fn bone_meal_helps_what_grows_and_nothing_else() {
    let mut garden = Garden::new();
    garden.lay(1, "minecraft:dirt");
    let mut fed = |key: &str| {
        garden.plant((0, 0), key);
        let used = garden.game.feed_plant(MIDDLE, key);
        (used, garden.at(MIDDLE))
    };
    for _ in 0..50 {
        let (used, wheat) = fed("minecraft:wheat[age=0]");
        assert!(used && (2..=5).contains(&number(&wheat, "age").expect("age")));
        assert_eq!(fed("minecraft:wheat[age=6]").1, "minecraft:wheat[age=7]");
    }
    assert!(!fed("minecraft:wheat[age=7]").0, "ripe");
    assert!(!fed("minecraft:sugar_cane[age=0]").0);
    assert!(!fed("minecraft:oak_log").0);
    let (used, grass) = fed("minecraft:short_grass");
    assert!(used);
    assert_eq!(grass, "minecraft:tall_grass[half=lower]");
    // No room above.
    garden.game.put(up(MIDDLE), "minecraft:stone");
    garden.plant((0, 0), "minecraft:short_grass");
    assert!(!garden.game.feed_plant(MIDDLE, "minecraft:short_grass"));
}

#[test]
fn bone_meal_on_grass_stays_on_grass() {
    let mut garden = Garden::new();
    garden.lay(8, "minecraft:stone");
    garden.lay(3, "minecraft:grass_block[snowy=false]");
    set_named(&mut garden.game, (2, GROUND + 1, 0), "minecraft:stone");
    let key = garden.at((0, GROUND, 0));
    assert!(garden.game.feed_plant((0, GROUND, 0), &key));
    assert_ne!(garden.at(MIDDLE), "minecraft:air");
    assert_eq!(garden.at((2, GROUND + 1, 0)), "minecraft:stone");
    for x in -8..=8 {
        for z in -8..=8 {
            let covered = garden.at((x, GROUND + 1, z));
            let on_grass = x.abs() <= 3 && z.abs() <= 3;
            assert!(
                on_grass || covered == "minecraft:air",
                "{covered} at {x} {z}"
            );
        }
    }
}

#[test]
fn the_highest_random_tick_speed_is_cut_and_the_usual_one_is_not() {
    let turns = TURNS as usize;
    // Many players far apart.
    assert_eq!(picks(3, 100_000), 3 * turns);
    assert_eq!(picks(0, 100), 0);
    assert_eq!(picks(100, 110), 100 * turns);
    let chunks = 110;
    let most = picks(i32::MAX as u32, chunks);
    assert!(most as u32 * chunks * SECTIONS <= MOST_PICKS && most > 300 * turns);
}
