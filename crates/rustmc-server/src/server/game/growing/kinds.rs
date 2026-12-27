//! Which block states grow, and how.
//!
//! Why: three blocks per section and tick are looked at for every player, so
//! telling a plant from stone must be one look into a table.
//! Done: the table, built once from the registry; states that are fully grown
//! are left out.
//! Sources: the states of the official 26.3 block report.

use super::{number, value};
use crate::chunk_adapter::RegistryTables;

/// Ways to grow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Grower {
    /// Wheat, carrots, potatoes.
    Crop,
    /// Beetroot and torchflowers, which skip every third chance.
    SlowCrop,
    Pitcher,
    Stem,
    Wart,
    Cocoa,
    Berries,
    Farmland,
    Cane,
    Cactus,
    BambooShoot,
    Bamboo,
    Kelp,
    CaveVines,
    WeepingVines,
    TwistingVines,
    Sapling,
    /// A mangrove propagule on its tree.
    Hanging,
    /// Grass blocks and mycelium.
    Turf,
    Mushroom,
    /// Leaves too far from a trunk.
    Leaves,
    /// Layers of snow, which melt.
    Snow,
    Ice,
    /// Lava, which lights what is near it.
    Lava,
    /// Redstone ore that was touched and goes out again.
    LitOre,
}

/// Distance at which leaves have no trunk any more.
pub(super) const LOST_LEAVES: u8 = 7;

impl Grower {
    fn of(key: &str) -> Option<Self> {
        let name = key.split('[').next()?.strip_prefix("minecraft:")?;
        let younger = |than: u8| number(key, "age").is_some_and(|age| age < than);
        Some(match name {
            "wheat" | "carrots" | "potatoes" if younger(7) => Self::Crop,
            "beetroots" if younger(3) => Self::SlowCrop,
            "torchflower_crop" => Self::SlowCrop,
            "pitcher_crop" if younger(4) && value(key, "half") == Some("lower") => Self::Pitcher,
            "melon_stem" | "pumpkin_stem" => Self::Stem,
            "nether_wart" if younger(3) => Self::Wart,
            "cocoa" if younger(2) => Self::Cocoa,
            "sweet_berry_bush" if younger(3) => Self::Berries,
            "farmland" => Self::Farmland,
            "snow" => Self::Snow,
            "ice" => Self::Ice,
            "lava" => Self::Lava,
            "redstone_ore" | "deepslate_redstone_ore" if value(key, "lit") == Some("true") => {
                Self::LitOre
            }
            "sugar_cane" => Self::Cane,
            "cactus" => Self::Cactus,
            "bamboo_sapling" => Self::BambooShoot,
            "bamboo" if value(key, "stage") == Some("0") => Self::Bamboo,
            "kelp" if younger(25) => Self::Kelp,
            "cave_vines" if younger(25) => Self::CaveVines,
            "weeping_vines" if younger(25) => Self::WeepingVines,
            "twisting_vines" if younger(25) => Self::TwistingVines,
            "mangrove_propagule" if value(key, "hanging") == Some("false") => Self::Sapling,
            "mangrove_propagule" if younger(4) => Self::Hanging,
            _ if name.ends_with("_sapling") => Self::Sapling,
            "grass_block" | "mycelium" => Self::Turf,
            "brown_mushroom" | "red_mushroom" => Self::Mushroom,
            _ if number(key, "distance") == Some(LOST_LEAVES)
                && value(key, "persistent") == Some("false") =>
            {
                Self::Leaves
            }
            _ => return None,
        })
    }
}

/// How each block state grows, by its id.
#[derive(Debug)]
pub(in crate::server) struct Growers(Vec<Option<Grower>>);

impl Growers {
    pub(in crate::server::game) fn new(tables: &RegistryTables) -> Self {
        Self(
            (0..tables.state_count())
                .map(|id| tables.state_name(id).and_then(Grower::of))
                .collect(),
        )
    }

    pub(in crate::server::game) fn of(&self, state: u32) -> Option<Grower> {
        self.0.get(state as usize).copied().flatten()
    }

    /// Whether the block state does anything as time passes.
    pub(in crate::server) fn grows(&self, state: u32) -> bool {
        self.of(state).is_some()
    }
}
