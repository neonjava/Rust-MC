//! Unit tests for `storage::world_files`.
//!
//! Why: saving and loading must give the same world back.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::server::world::flat::{Block, Flat, tables};

struct TempWorld(PathBuf);

impl TempWorld {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "rustmc-world-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        )))
    }
}

impl Drop for TempWorld {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn columns_save_by_region_and_load_back() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    let tables = tables();
    let flat = Flat::resolve(&tables).expect("flat ground");
    let mut a = flat.column(0, 0);
    a.set(1, 80, 1, Block::Obsidian as u32);
    let b = flat.column(31, -1);
    let c = flat.column(-33, 40);
    let saved = files
        .save_columns([&a, &b, &c], &tables, 50, 7)
        .expect("save");
    assert_eq!(saved, 3);
    for column in [&a, &b, &c] {
        let loaded = files
            .load_column(column.x, column.z, &tables)
            .expect("load")
            .expect("saved");
        assert_eq!(loaded.to_adapter(), column.to_adapter());
    }
    assert!(files.load_column(5, 5, &tables).expect("load").is_none());
    assert!(
        world
            .0
            .join("dimensions/minecraft/overworld/region/r.-2.1.mca")
            .exists()
    );
}

#[test]
fn a_chunk_filed_under_another_slot_is_an_error() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    let tables = tables();
    let flat = Flat::resolve(&tables).expect("flat ground");
    // Chunk (32, 0) sits in slot (0, 0) of r.1.0; renamed to r.0.0 it claims
    // to be chunk (0, 0).
    let column = flat.column(32, 0);
    files.save_columns([&column], &tables, 0, 0).expect("save");
    let regions = world.0.join("dimensions/minecraft/overworld/region");
    std::fs::rename(regions.join("r.1.0.mca"), regions.join("r.0.0.mca")).expect("rename");
    assert!(matches!(
        files.load_column(0, 0, &tables),
        Err(StorageError::Malformed(_, "chunk coordinates"))
    ));
}

#[test]
fn rewriting_a_chunk_keeps_its_unmodelled_tags() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    let tables = tables();
    let flat = Flat::resolve(&tables).expect("flat ground");
    let mut column = flat.column(0, 0);
    files.save_columns([&column], &tables, 0, 0).expect("save");
    // Add tags a vanilla chunk carries, as if the game had written them.
    let path = files.region_path(0, 0);
    let mut tags = files.stored_chunk_tags(&path, 0, 0).expect("tags");
    tags.insert(
        "block_entities".to_owned(),
        Tag::List(vec![compound(&[(
            "id",
            Tag::String("minecraft:chest".to_owned()),
        )])]),
    );
    tags.insert("InhabitedTime".to_owned(), Tag::Long(900));
    tags.insert("Heightmaps".to_owned(), compound(&[]));
    let mut nbt = Vec::new();
    write_root(&Tag::Compound(tags), &mut nbt);
    let stored = compress(&nbt).expect("compress");
    save_chunks(&path, BTreeMap::from([((0, 0), stored)]), 0).expect("write");
    column.set(1, 80, 1, Block::Obsidian as u32);
    files.save_columns([&column], &tables, 0, 0).expect("save");
    let tags = files.stored_chunk_tags(&path, 0, 0).expect("tags");
    assert!(tags.contains_key("block_entities"), "block entities kept");
    assert_eq!(tags.get("InhabitedTime"), Some(&Tag::Long(900)));
    assert!(!tags.contains_key("Heightmaps"), "stale heightmaps dropped");
    let loaded = files
        .load_column(0, 0, &tables)
        .expect("load")
        .expect("saved");
    assert_eq!(loaded.get(1, 80, 1), Some(Block::Obsidian as u32));
}

#[test]
fn a_chunk_whose_generation_only_began_counts_as_never_saved() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    let tables = tables();
    let flat = Flat::resolve(&tables).expect("flat ground");
    let column = flat.column(0, 0);
    let path = files.region_path(0, 0);
    for (status, is_there) in [
        ("minecraft:structure_starts", false),
        ("minecraft:initialize_light", false),
        (STATUS_FULL, true),
    ] {
        files.save_columns([&column], &tables, 0, 0).expect("save");
        let mut tags = files.stored_chunk_tags(&path, 0, 0).expect("tags");
        tags.insert("Status".to_owned(), Tag::String(status.to_owned()));
        tags.insert("structures".to_owned(), compound(&[]));
        let mut nbt = Vec::new();
        write_root(&Tag::Compound(tags), &mut nbt);
        let stored = compress(&nbt).expect("compress");
        save_chunks(&path, BTreeMap::from([((0, 0), stored)]), 0).expect("write");

        let loaded = files.load_column(0, 0, &tables).expect("load");
        assert_eq!(loaded.is_some(), is_there, "{status}");
        // What was left of it does not get into the finished chunk either.
        files.save_columns([&column], &tables, 0, 0).expect("save");
        let tags = files.stored_chunk_tags(&path, 0, 0).expect("tags");
        assert_eq!(tags.contains_key("structures"), is_there, "{status}");
        assert!(files.load_column(0, 0, &tables).expect("load").is_some());
    }
}

#[test]
fn level_data_round_trips_and_a_missing_file_is_none() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    assert_eq!(files.load_level().expect("load"), None);
    let level = LevelData {
        seed: -42,
        world_age: 12_345,
        day_time: 6_000,
        spawn: Some([-32, 70, -80]),
    };
    files.save_level(&level).expect("save");
    assert_eq!(files.load_level().expect("load"), Some(level));
}

#[test]
fn weather_round_trips_and_odd_values_are_harmless() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    assert_eq!(files.load_weather().expect("load"), None);
    let weather = WeatherData {
        clear_time: 0,
        rain_time: 15_501,
        thunder_time: 13_802,
        raining: true,
        thundering: false,
    };
    files.save_weather(&weather).expect("save");
    assert_eq!(files.load_weather().expect("load"), Some(weather));

    let path = world.0.join("data/minecraft/weather.dat");
    let data = compound(&[("rain_time", Tag::Int(-5)), ("raining", Tag::Int(1))]);
    write_gzip_nbt(&path, &compound(&[("data", data)])).expect("write");
    let odd = files.load_weather().expect("load");
    assert_eq!(odd, Some(WeatherData::default()));
    std::fs::write(&path, b"no gzip").expect("write");
    assert!(files.load_weather().is_err());
}

#[test]
fn a_vanilla_save_supplies_its_seed_and_clocks_and_its_level_dat_is_kept() {
    let world = TempWorld::new();
    let files = WorldFiles::new(&world.0);
    let settings = compound(&[("data", compound(&[("seed", Tag::Long(2026))]))]);
    write_gzip_nbt(
        &world.0.join("data/minecraft/world_gen_settings.dat"),
        &settings,
    )
    .expect("settings");
    let spawn = compound(&[
        ("pos", Tag::IntArray(vec![96, 145, -32])),
        ("dimension", Tag::String("minecraft:overworld".to_owned())),
    ]);
    let data = compound(&[("Time", Tag::Long(777)), ("spawn", spawn)]);
    let vanilla = compound(&[("Data", data)]);
    let level_dat = world.0.join("level.dat");
    write_gzip_nbt(&level_dat, &vanilla).expect("level");
    let before = std::fs::read(&level_dat).expect("read");
    let day_time = || files.load_level().expect("load").expect("level").day_time;
    let clocks = world.0.join("data/minecraft/world_clocks.dat");
    let save_clock = |ticks| {
        let clock = compound(&[("total_ticks", ticks)]);
        let data = compound(&[("minecraft:overworld", clock)]);
        write_gzip_nbt(&clocks, &compound(&[("data", data)])).expect("clocks");
    };
    assert_eq!(day_time(), 0, "no clocks");
    save_clock(Tag::Long(-5));
    assert_eq!(day_time(), 0, "no such time");
    save_clock(Tag::Long(18_000));
    assert_eq!(
        files.load_level().expect("load"),
        Some(LevelData {
            seed: 2026,
            world_age: 777,
            day_time: 18_000,
            spawn: Some([96, 145, -32]),
        })
    );
    files
        .save_level(&LevelData {
            seed: 2026,
            world_age: 800,
            day_time: 10,
            spawn: None,
        })
        .expect("save");
    assert_eq!(
        std::fs::read(&level_dat).expect("read"),
        before,
        "vanilla level.dat untouched"
    );
    assert_eq!(
        files.load_level().expect("load").map(|l| l.world_age),
        Some(800)
    );
}

#[test]
fn a_spawn_nobody_could_stand_at_is_not_used() {
    let spawn = |pos: Vec<i32>, dimension: &str| {
        let spawn = compound(&[
            ("pos", Tag::IntArray(pos)),
            ("dimension", Tag::String(dimension.to_owned())),
        ]);
        super::read_spawn(&compound(&[("spawn", spawn)]))
    };
    assert_eq!(
        spawn(vec![1, 64, 2], "minecraft:overworld"),
        Some([1, 64, 2])
    );
    assert_eq!(spawn(vec![1, 64, 2], "minecraft:the_nether"), None);
    assert_eq!(spawn(vec![1, 64], "minecraft:overworld"), None);
    assert_eq!(spawn(vec![i32::MIN, 64, 2], "minecraft:overworld"), None);
    assert_eq!(spawn(vec![1, 4000, 2], "minecraft:overworld"), None);
}
