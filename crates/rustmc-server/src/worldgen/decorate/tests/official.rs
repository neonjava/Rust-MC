//! Tests over the operator's official data, skipped without it.

use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::worldgen::decorate::Decorator;

fn root() -> PathBuf {
    std::env::var("RUSTMC_VANILLA_DATA")
        .expect("RUSTMC_VANILLA_DATA")
        .into()
}

pub fn official_table() -> Arc<BlockTable> {
    let root = root();
    let tags = BlockTags::load(&root).expect("tags");
    Arc::new(BlockTable::load(&root.join("reports/blocks.json"), tags).expect("blocks"))
}

#[test]
#[ignore = "requires operator-provisioned local data"]
fn every_overworld_biome_loads() {
    let mut names: Vec<String> = std::fs::read_dir(root().join("data/minecraft/worldgen/biome"))
        .expect("biomes")
        .filter_map(|entry| Some(entry.ok()?.path().file_stem()?.to_str()?.to_owned()))
        .filter(|name| {
            !name.contains("end")
                && !name.starts_with("the_")
                && !matches!(
                    name.as_str(),
                    "nether_wastes"
                        | "crimson_forest"
                        | "warped_forest"
                        | "soul_sand_valley"
                        | "basalt_deltas"
                )
        })
        .map(|name| format!("minecraft:{name}"))
        .collect();
    names.sort_unstable();
    let decorator = Decorator::load(&root(), &official_table(), &names).expect("decorator");
    println!("{} placed features", decorator.len());
    for (name, reason) in decorator.unsupported() {
        println!("unsupported {name}: {reason}");
        assert!(
            reason.contains("template") || reason.contains("fossil"),
            "{name}: {reason}"
        );
    }
}
