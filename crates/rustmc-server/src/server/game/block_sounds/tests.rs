//! Checks what blocks sound like against the recordings.

use super::*;

/// What others heard when a block was placed on the official server.
#[test]
fn placed_blocks_sound_as_recorded() {
    let placed = |name: &str| BlockSound::of(name).map(BlockSound::placed);
    for (block, sound, volume, pitch) in [
        ("minecraft:stone", "minecraft:block.stone.place", 1.0, 0.8),
        (
            "minecraft:anvil[facing=east]",
            "minecraft:block.anvil.place",
            0.65,
            0.8,
        ),
        (
            "minecraft:iron_block",
            "minecraft:block.iron.place",
            1.0,
            0.8,
        ),
        (
            "minecraft:gold_block",
            "minecraft:block.metal.place",
            1.0,
            1.2,
        ),
        (
            "minecraft:wheat[age=0]",
            "minecraft:item.crop.plant",
            1.0,
            0.8,
        ),
    ] {
        assert_eq!(
            placed(block),
            Some((sound.to_owned(), [volume, pitch])),
            "{block}"
        );
    }
    assert_eq!(placed("minecraft:water[level=0]"), None);
}

#[test]
fn what_is_only_planted_has_no_steps() {
    let wheat = BlockSound::of("minecraft:wheat[age=7]").expect("wheat sounds");
    assert_eq!(wheat.called("step"), None);
}

/// 30 particles, and 10 for each block that is not safe.
#[test]
fn deep_falls_raise_more_dust() {
    for (fallen, count) in [
        (2.9, None),
        (3.0, None),
        (3.4, Some(40)),
        (8.6, Some(90)),
        (400.0, Some(375)),
    ] {
        assert_eq!(dust(fallen, 3.0), count, "{fallen}");
    }
}

#[test]
fn every_line_of_the_table_can_be_read() {
    let lines = TABLE.lines().filter(|line| !line.starts_with('#'));
    for line in lines {
        let blocks = BlockSound::read(line).map(Iterator::count);
        assert!(blocks.is_some_and(|count| count > 0), "{line}");
    }
}
