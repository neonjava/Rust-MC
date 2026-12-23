//! Which blocks burn, and which ones lava lights.
//!
//! Why: a fire looks at some two hundred blocks in each turn, and a burning
//! wood has thousands of fires. So the names and tags are read once at the
//! start, into a table with one entry for each block state.
//!
//! Sources: minecraft.wiki `Fire`, revision 3936972, for the numbers; which
//! blocks hold fire and which ones lava lights was measured for every block
//! on the official Java 26.3 server (docs/provenance/fire.md).

use crate::chunk_adapter::RegistryTables;
use crate::server::game::falling::split_state;
use crate::vanilla::feature::BlockTags;

/// How one block state burns.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Burning {
    /// How easily it catches fire; 0 for what does not.
    pub ease: u8,
    /// How fast it burns away.
    pub speed: u8,
    pub is_lit_by_lava: bool,
}

/// How each block state burns, by its id.
#[derive(Debug)]
pub(in crate::server::game) struct BurningTable(Vec<Burning>);

impl BurningTable {
    pub(in crate::server::game) fn new(tables: &RegistryTables, tags: &BlockTags) -> Self {
        let burning = |key: &str| {
            let (ease, speed) = odds(key, tags);
            Burning {
                ease,
                speed,
                is_lit_by_lava: catches_from_lava(key, tags),
            }
        };
        Self(
            (0..tables.state_count())
                .map(|id| tables.state_name(id).map(burning).unwrap_or_default())
                .collect(),
        )
    }

    pub(super) fn of(&self, state: u32) -> Burning {
        self.0.get(state as usize).copied().unwrap_or_default()
    }
}

/// How easily a block catches fire, and how fast it burns away.
pub(super) fn odds(key: &str, tags: &BlockTags) -> (u8, u8) {
    let (block, props) = split_state(key);
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    if props.contains("waterlogged=true")
        || name.starts_with("crimson_")
        || name.starts_with("warped_")
    {
        return (0, 0);
    }
    let is = |tag: &str| tags.contains(tag, block);
    match name {
        "coal_block" => (5, 5),
        "composter"
        | "beehive"
        | "mangrove_roots"
        | "bamboo_mosaic"
        | "bamboo_mosaic_slab"
        | "bamboo_mosaic_stairs" => (5, 20),
        "pale_moss_block" | "pale_moss_carpet" | "pale_hanging_moss" => (5, 100),
        "target" => (15, 20),
        "cave_vines" | "cave_vines_plant" => (15, 60),
        "tnt" | "vine" | "glow_lichen" => (15, 100),
        "bookshelf" | "lectern" | "bee_nest" => (30, 20),
        "hanging_roots" | "straw_bed" | "azalea" | "flowering_azalea" | "dried_kelp_block" => {
            (30, 60)
        }
        "hay_block" => (60, 20),
        "bamboo" | "scaffolding" => (60, 60),
        "short_grass" | "tall_grass" | "fern" | "large_fern" | "short_dry_grass"
        | "tall_dry_grass" | "dead_bush" | "firefly_bush" | "bush" | "sweet_berry_bush"
        | "big_dripleaf" | "big_dripleaf_stem" | "small_dripleaf" | "leaf_litter" | "red_shrub"
        | "sunflower" | "lilac" | "peony" | "rose_bush" | "pitcher_plant" | "pink_petals"
        | "wildflowers" | "spore_blossom" | "cactus_flower" => (60, 100),
        _ if is("minecraft:small_flowers") => (60, 100),
        _ if is("minecraft:wool_carpets") => (60, 20),
        _ if is("minecraft:leaves") => (30, 60),
        _ if name.contains("_wool") => (30, 60),
        _ if is("minecraft:wooden_shelves") => (30, 20),
        _ if is("minecraft:logs_that_burn") || is("minecraft:bamboo_blocks") => (5, 5),
        _ if is("minecraft:planks")
            || is("minecraft:wooden_slabs")
            || is("minecraft:wooden_stairs")
            || is("minecraft:wooden_fences")
            || is("minecraft:fence_gates") =>
        {
            (5, 20)
        }
        _ => (0, 0),
    }
}

/// Whether lava can light the block `key`. These are more than the blocks that
/// burn away: a door catches fire too, but fire does not eat it.
pub(super) fn catches_from_lava(key: &str, tags: &BlockTags) -> bool {
    let block = split_state(key).0;
    let name = block.strip_prefix("minecraft:").unwrap_or(block);
    let is = |tag: &str| tags.contains(tag, block);
    match name {
        "azalea" | "flowering_azalea" | "leaf_litter" | "pink_petals" | "wildflowers"
        | "sweet_berry_bush" | "small_dripleaf" | "dark_oak_sapling" | "pale_oak_sapling"
        | "hay_block" | "coal_block" | "target" | "dried_kelp_block" | "scaffolding"
        | "big_dripleaf" | "big_dripleaf_stem" | "spore_blossom" | "cave_vines"
        | "cave_vines_plant" | "pale_hanging_moss" => return false,
        "barrel"
        | "cartography_table"
        | "chest"
        | "chiseled_bookshelf"
        | "crafting_table"
        | "daylight_detector"
        | "fletching_table"
        | "jukebox"
        | "loom"
        | "note_block"
        | "smithing_table"
        | "trapped_chest"
        | "bamboo_sapling"
        | "brown_mushroom_block"
        | "red_mushroom_block"
        | "mushroom_stem" => return true,
        _ if is("minecraft:wooden_shelves") => return true,
        _ if is("minecraft:small_flowers") => return false,
        _ if name.starts_with("crimson_") || name.starts_with("warped_") => return false,
        _ => {}
    }
    const WOODEN: [&str; 7] = [
        "minecraft:all_signs",
        "minecraft:banners",
        "minecraft:beds",
        "minecraft:campfires",
        "minecraft:saplings",
        "minecraft:wooden_doors",
        "minecraft:wooden_trapdoors",
    ];
    WOODEN.into_iter().any(is) || is("minecraft:wooden_pressure_plates") || odds(key, tags).0 > 0
}
