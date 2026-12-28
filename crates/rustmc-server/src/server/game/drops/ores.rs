//! The experience that mined blocks give.
//!
//! Why: ores are where most players get their first levels from.
//! Done: how many points each block gives to who mines it with the right tool and without
//! Silk Touch.
//! TODO: ores that an explosion breaks, which give none yet.
//!
//! Sources: each block mined on the official Java 26.3 server
//! (docs/provenance/hunger-and-experience.md).

use crate::vanilla::random::RandomSource;

/// The points that a block gives: at least `least`, and by each of `more` up to one less than
/// that on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Points {
    least: u32,
    more: &'static [u32],
}

fn points(block: &str) -> Option<Points> {
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    let (least, more): (_, &[u32]) = match name.strip_prefix("deepslate_").unwrap_or(name) {
        "coal_ore" => (0, &[3]),
        "nether_gold_ore" => (0, &[2]),
        "redstone_ore" => (1, &[5]),
        "lapis_ore" | "nether_quartz_ore" => (2, &[4]),
        "diamond_ore" | "emerald_ore" => (3, &[5]),
        "sculk" => (1, &[]),
        "sculk_sensor" | "calibrated_sculk_sensor" | "sculk_shrieker" | "sculk_catalyst" => {
            (5, &[])
        }
        "spawner" => (15, &[15, 15]),
        _ => return None,
    };
    Some(Points { least, more })
}

/// The experience of one `block` that somebody mined.
pub(super) fn experience_of(block: &str, random: &mut RandomSource) -> u32 {
    points(block).map_or(0, |points| {
        let more = points
            .more
            .iter()
            .map(|bound| random.next_int_bounded(*bound));
        points.least + more.sum::<u32>()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range_of(block: &str) -> (u32, u32) {
        let mut random = RandomSource::from_world_seed(7);
        let all: Vec<u32> = (0..2_000)
            .map(|_| experience_of(block, &mut random))
            .collect();
        (
            all.iter().copied().min().unwrap_or(0),
            all.iter().copied().max().unwrap_or(0),
        )
    }

    #[test]
    fn blocks_give_what_they_give_on_the_official_server() {
        for (block, range) in [
            ("minecraft:coal_ore", (0, 2)),
            ("minecraft:deepslate_redstone_ore", (1, 5)),
            ("minecraft:lapis_ore", (2, 5)),
            ("minecraft:deepslate_diamond_ore", (3, 7)),
            ("minecraft:emerald_ore", (3, 7)),
            ("minecraft:nether_gold_ore", (0, 1)),
            ("minecraft:spawner", (15, 43)),
            ("minecraft:sculk", (1, 1)),
            ("minecraft:sculk_sensor", (5, 5)),
            ("minecraft:iron_ore", (0, 0)),
            ("minecraft:deepslate", (0, 0)),
            ("minecraft:stone", (0, 0)),
        ] {
            assert_eq!(range_of(block), range, "{block}");
        }
    }
}
