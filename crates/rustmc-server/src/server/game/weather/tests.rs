//! Weather, with the numbers measured on the official Java 26.3 server.

use std::path::PathBuf;

use super::fall::filled;
use super::*;
use crate::server::game::fluids::tests::{make_game, set_named};
use crate::server::join::EVENT_RAIN_STARTS;
use crate::vanilla::feature::BlockTags;

fn random() -> RandomSource {
    RandomSource::from_world_seed(26)
}

/// The kind and value of each event of a tick.
fn events(weather: &mut Weather, random: &mut RandomSource) -> Vec<(u8, f32)> {
    weather
        .tick(true, random)
        .into_iter()
        .map(|packet| {
            let value = packet.body[1..].try_into().expect("four bytes");
            (packet.body[0], f32::from_be_bytes(value))
        })
        .collect()
}

#[test]
fn a_storm_grows_and_goes_in_a_hundred_ticks() {
    let (mut weather, mut random) = (Weather::default(), random());
    weather.set(WeatherKind::Thunder, Some(10_000), &mut random);
    let mut started = None;
    for tick in 1..=101 {
        let told = events(&mut weather, &mut random);
        if told.iter().any(|(event, _)| *event == EVENT_RAIN_STARTS) {
            started = Some(tick);
            // Both strengths, the start, and both again.
            assert_eq!(
                told.iter().map(|e| e.0).collect::<Vec<_>>(),
                [7, 8, 1, 7, 8]
            );
            assert_eq!(told[0].1.to_bits(), 0x3e4c_ccce);
        }
    }
    assert_eq!((started, weather.shown()), (Some(20), Some([1.0, 1.0])));
    assert!(weather.is_thundering() && events(&mut weather, &mut random).is_empty());
    weather.set(WeatherKind::Clear, Some(10_000), &mut random);
    let ended = (1..=101).find_map(|_| {
        let told = events(&mut weather, &mut random);
        told.contains(&(EVENT_RAIN_ENDS, 0.0))
            .then(|| told[0].1.to_bits())
    });
    assert_eq!(ended, Some(0x3e42_8f8a));
}

#[test]
fn clear_weather_holds_both_clocks_and_then_brings_a_storm() {
    let (mut weather, mut random) = (Weather::default(), random());
    weather.set(WeatherKind::Clear, Some(3), &mut random);
    for left in [2, 1, 0] {
        weather.tick(true, &mut random);
        let clocks = weather.saved();
        assert_eq!(
            (clocks.clear_time, clocks.rain_time, clocks.thunder_time),
            (left, 1, 1)
        );
    }
    weather.tick(true, &mut random);
    assert!(weather.saved().raining && weather.saved().thundering);
    weather.tick(true, &mut random);
    assert!(RAIN_TIME.contains(&weather.saved().rain_time));
    assert!(THUNDER_TIME.contains(&weather.saved().thunder_time));
}

#[test]
fn a_night_slept_through_ends_rain_only() {
    let (mut weather, mut random) = (Weather::default(), random());
    weather.set(WeatherKind::Rain, Some(2), &mut random);
    weather.wake_up();
    assert_eq!(weather.saved(), WeatherData::default());
    weather.tick(true, &mut random);
    let dry = weather.saved();
    assert!(PAUSE.contains(&dry.rain_time) && !dry.raining);
    weather.wake_up();
    assert_eq!(weather.saved(), dry);
}

#[test]
fn the_sky_is_as_light_as_the_official_one() {
    type Readings = &'static [(u64, u8)];
    let by_weather: [(f32, f32, Readings); 3] = [
        (
            0.0,
            0.0,
            &[
                (0, 15),
                (6_000, 15),
                (12_100, 14),
                (12_600, 11),
                (13_100, 8),
                (13_700, 4),
                (18_000, 4),
                (22_300, 4),
                (22_400, 5),
                (23_100, 9),
                (23_900, 14),
            ],
        ),
        (
            1.0,
            0.0,
            &[
                (0, 12),
                (6_000, 12),
                (12_200, 11),
                (13_400, 6),
                (18_000, 4),
                (23_800, 11),
            ],
        ),
        (
            1.0,
            1.0,
            &[
                (0, 9),
                (6_000, 10),
                (12_400, 8),
                (13_200, 6),
                (18_000, 4),
                (23_500, 8),
            ],
        ),
    ];
    for (rain, thunder, times) in by_weather {
        for (time, light) in times {
            assert_eq!(
                sky_light(*time, rain, thunder),
                *light,
                "{time} {rain} {thunder}"
            );
        }
    }
}

const CHUNKS: [(i32, i32); 1] = [(0, 0)];
/// A height at which it is warm in the tests, and one at which it is cold.
const LOW: i32 = 100;
const HIGH: i32 = 210;

struct Yard {
    game: Game,
    dir: PathBuf,
}

impl Drop for Yard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Yard {
    fn in_rain() -> Self {
        let mut names = crate::server::world::flat::state_ids();
        for name in [
            "minecraft:water[level=0]",
            "minecraft:ice",
            "minecraft:snow[layers=1]",
            "minecraft:snow[layers=2]",
            "minecraft:snow[layers=3]",
            "minecraft:cauldron",
            "minecraft:water_cauldron[level=1]",
            "minecraft:water_cauldron[level=2]",
            "minecraft:water_cauldron[level=3]",
            "minecraft:powder_snow_cauldron[level=1]",
            "minecraft:grass_block[snowy=true]",
        ] {
            names.insert(name.to_owned(), names.len().into());
        }
        let biomes = crate::server::world::flat::biome_ids();
        let json = serde_json::json!({
            "version": crate::chunk_adapter::SUPPORTED_VERSION,
            "protocol": crate::chunk_adapter::SUPPORTED_PROTOCOL,
            "block_state_count": names.len(),
            "block_states": names,
            "biome_count": biomes.len(),
            "biomes": biomes,
        });
        let tables = crate::chunk_adapter::RegistryTables::from_provisioned(&json.to_string());
        let ground: &[&str] = &["minecraft:grass_block", "minecraft:stone"];
        let tags = BlockTags::from_pairs(&[
            ("minecraft:cannot_support_snow_layer", &["minecraft:ice"]),
            ("minecraft:support_override_snow_layer", ground),
        ]);
        let (mut game, dir) = make_game(Arc::new(tables.expect("tables")), tags, &CHUNKS);
        game.weather.rain = 1.0;
        Self { game, dir }
    }

    fn put(&mut self, pos: Pos, key: &str) {
        set_named(&mut self.game, pos, key);
    }

    fn at(&self, pos: Pos) -> &str {
        self.game.key_at(pos).expect("a loaded block")
    }

    fn turns(&mut self, pos: Pos, times: usize) {
        for _ in 0..times {
            self.game.fall_on(pos);
        }
    }
}

#[test]
fn rain_falls_on_open_ground_and_on_heads_above_a_low_block() {
    let mut yard = Yard::in_rain();
    let feet = [8.5, f64::from(LOW) + 0.5, 8.5];
    assert!(yard.game.rains_on(feet, 1.8));
    // A block at the feet, as a slab is, leaves the head in the rain.
    yard.put((8, LOW, 8), "minecraft:stone");
    assert!(!yard.game.rains_at((8, LOW, 8)) && yard.game.rains_on(feet, 1.8));
    yard.put((8, LOW + 3, 8), "minecraft:stone");
    assert!(!yard.game.rains_on(feet, 1.8));
    // Snow is not rain, and there is none without either.
    assert!(!yard.game.rains_at((4, HIGH, 4)));
    yard.game.weather.rain = 0.2;
    assert!(!yard.game.rains_at((4, LOW, 4)));
}

#[test]
fn the_game_rule_says_how_high_snow_gets() {
    let above = (8, HIGH + 1, 8);
    for (most, key) in [
        (0, "minecraft:air"),
        (1, "minecraft:snow[layers=1]"),
        (3, "minecraft:snow[layers=3]"),
    ] {
        let mut yard = Yard::in_rain();
        yard.game
            .game_rules
            .set(GameRule::MaxSnowAccumulationHeight, most);
        yard.put((8, HIGH, 8), "minecraft:stone");
        yard.turns((8, HIGH, 8), 5);
        assert_eq!(yard.at(above), key);
    }
}

#[test]
fn snow_settles_once_and_whitens_the_grass_below() {
    let mut yard = Yard::in_rain();
    let grass = (8, HIGH, 8);
    yard.put(grass, "minecraft:grass_block[snowy=false]");
    yard.turns(grass, 3);
    assert_eq!(yard.at((8, HIGH + 1, 8)), "minecraft:snow[layers=1]");
    assert_eq!(yard.at(grass), "minecraft:grass_block[snowy=true]");
    assert_eq!(yard.at((8, HIGH + 2, 8)), "minecraft:air");
    yard.put((8, HIGH + 1, 8), "minecraft:air");
    assert_eq!(yard.at(grass), "minecraft:grass_block[snowy=false]");
    // None where it is warm, on ice, or without snowfall.
    yard.put((4, LOW, 4), "minecraft:stone");
    yard.put((4, HIGH, 8), "minecraft:ice");
    yard.turns((4, LOW, 4), 3);
    yard.turns((4, HIGH, 8), 3);
    yard.game.weather.rain = 0.0;
    yard.turns(grass, 3);
    for bare in [(4, LOW + 1, 4), (4, HIGH + 1, 8), (8, HIGH + 1, 8)] {
        assert_eq!(yard.at(bare), "minecraft:air", "{bare:?}");
    }
}

#[test]
fn water_freezes_from_the_edge_in_any_weather() {
    let mut yard = Yard::in_rain();
    yard.game.weather.rain = 0.0;
    let around = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
    for (dx, dz) in around {
        let water = yard.game.source.tables.state("minecraft:water[level=0]");
        let water = water.expect("water").id;
        yard.game.store.set_block(8 + dx, HIGH, 8 + dz, water);
    }
    yard.turns((8, HIGH, 8), 3);
    assert_eq!(yard.at((8, HIGH, 8)), "minecraft:water[level=0]");
    yard.turns((9, HIGH, 8), 1);
    assert_eq!(yard.at((9, HIGH, 8)), "minecraft:ice");
    yard.turns((8, HIGH, 8), 1);
    assert_eq!(yard.at((8, HIGH, 8)), "minecraft:ice");
}

#[test]
fn cauldrons_fill_with_what_falls() {
    let mut yard = Yard::in_rain();
    let fills = |yard: &mut Yard, pos| {
        let mut filled = 0;
        for _ in 0..4_000 {
            yard.put(pos, "minecraft:cauldron");
            yard.turns(pos, 1);
            filled += u32::from(yard.at(pos) != "minecraft:cauldron");
        }
        filled
    };
    let rain = fills(&mut yard, (8, LOW, 8));
    let snow = fills(&mut yard, (4, HIGH, 4));
    assert!((140..=260).contains(&rain), "{rain} of 4000, expected 200");
    assert!((320..=480).contains(&snow), "{snow} of 4000, expected 400");
    assert_eq!(
        filled("minecraft:water_cauldron[level=2]", false).as_deref(),
        Some("minecraft:water_cauldron[level=3]")
    );
    // A full one, and one that holds something else, stay as they are.
    for (key, by_snow) in [
        ("minecraft:water_cauldron[level=3]", false),
        ("minecraft:water_cauldron[level=1]", true),
        ("minecraft:lava_cauldron", false),
    ] {
        assert_eq!(filled(key, by_snow), None, "{key}");
    }
}

#[test]
fn weather_that_does_not_advance_only_changes_its_strength() {
    let (mut weather, mut random) = (Weather::default(), random());
    weather.set(WeatherKind::Rain, Some(10), &mut random);
    let before = weather.saved();
    for _ in 0..200 {
        weather.tick(false, &mut random);
    }
    assert_eq!(
        (weather.saved(), weather.shown()),
        (before, Some([1.0, 0.0]))
    );
}
