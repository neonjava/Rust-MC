//! The instrument that a note block takes from the blocks above and below it.
//!
//! Why: a note block on wood is a bass and one on sand a snare, and a head on it speaks.
//! Done: every block of 26.3.
//! Sources: `note_blocks.txt`, measured on the official Java 26.3 server
//! (docs/provenance/blocks.md).

use std::collections::HashMap;
use std::sync::OnceLock;

const INSTRUMENTS: &str = include_str!("note_blocks.txt");

/// The instrument by the block below, where it is not the harp.
fn listed() -> &'static HashMap<&'static str, &'static str> {
    static LISTED: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    LISTED.get_or_init(|| {
        let lines = INSTRUMENTS.lines().filter(|line| !line.starts_with('#'));
        let pairs = lines.filter_map(|line| line.split_once(' '));
        pairs
            .flat_map(|(instrument, names)| names.split(' ').map(move |name| (name, instrument)))
            .collect()
    })
}

/// The instrument of a note block between these two blocks, named without `minecraft:`.
pub(super) fn instrument(above: &str, below: &str) -> &'static str {
    match above {
        "creeper_head" => "creeper",
        "dragon_head" => "dragon",
        "piglin_head" => "piglin",
        "player_head" => "custom_head",
        "skeleton_skull" => "skeleton",
        "wither_skeleton_skull" => "wither_skeleton",
        "zombie_head" => "zombie",
        _ => listed().get(below).copied().unwrap_or("harp"),
    }
}

#[cfg(test)]
mod tests {
    use super::instrument;

    #[test]
    fn a_head_wins_over_the_block_below() {
        assert_eq!(instrument("air", "oak_planks"), "bass");
        assert_eq!(instrument("stone", "gold_block"), "bell");
        assert_eq!(instrument("air", "grass_block"), "harp");
        assert_eq!(instrument("dragon_head", "gold_block"), "dragon");
    }
}
