//! Trees and patches that grow in a world that players already build in.
//!
//! Why: a sapling grows into one of the trees of the official data, the same
//! that forests are made of, so the generator draws both.
//! Done: single features by name, drawn on a copy of the blocks around, so
//! that a tree without room leaves nothing behind; the flowers that bone meal
//! brings out in each biome.
//! TODO: bees in the nests of trees grown beside flowers.
//!
//! Sources: the official 26.3 `worldgen/feature` files; docs/provenance/growing.md
//! for which sapling grows into which of them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use super::feature::{Feature, Placer, Pos};
use super::ore;
use super::provider::{Loader, need};
use crate::vanilla::random::DecorationRandom;
use crate::vanilla::worldgen::read_json;
use crate::worldgen::biomes::Blur;
use crate::worldgen::region::Decoration;
use crate::worldgen::{BlockTable, Region};

/// Features that are placed by name after the world was made.
#[derive(Debug)]
pub struct Planted {
    features: BTreeMap<String, Arc<Feature>>,
    /// The flowers of each biome, by the number the client knows it by.
    flowers: BTreeMap<u32, Vec<String>>,
}

/// The tag with the features that bone meal may place on grass.
const BONE_MEAL_TAG: &str = "data/minecraft/tags/worldgen/feature/can_spawn_from_bone_meal.json";

impl Planted {
    /// Reads the features called `names` and the flowers of the `biomes`. One
    /// that cannot be read is an error: its sapling would never grow.
    pub fn load<'a>(
        data_dir: &Path,
        blocks: &Arc<BlockTable>,
        names: &[&'static str],
        biomes: impl Iterator<Item = (&'a String, &'a u16)>,
    ) -> Result<Self, String> {
        let loader = Loader::new(blocks, data_dir);
        let mut flowers = BTreeMap::new();
        if !names.is_empty() {
            let tag = read_json(&data_dir.join(BONE_MEAL_TAG)).map_err(|e| e.to_string())?;
            for (biome, id) in biomes {
                flowers.insert(u32::from(*id), flowers_of(&loader, biome, &tag)?);
            }
        }
        let wanted: BTreeSet<&str> = names
            .iter()
            .copied()
            .chain(flowers.values().flatten().map(String::as_str))
            .collect();
        let mut features = BTreeMap::new();
        for name in wanted {
            let feature = Feature::load(&Value::from(format!("minecraft:{name}")), &loader);
            if let Feature::Unsupported(reason) = &*feature {
                return Err(format!("{name}: {reason}"));
            }
            features.insert(name.to_owned(), feature);
        }
        Ok(Self { features, flowers })
    }

    /// The features that bone meal picks its flowers from in the biome that the
    /// client knows as `biome`.
    pub fn flowers(&self, biome: u32) -> &[String] {
        self.flowers.get(&biome).map_or(&[], Vec::as_slice)
    }

    /// Draws the feature called `name` at `at`; `None` when it has no room.
    pub fn place(
        &self,
        name: &str,
        mut region: Region<'_>,
        (x, y, z): Pos,
        seed: i64,
    ) -> Option<Decoration> {
        let feature = self.features.get(name)?;
        let mut placer = Placer {
            ground: region.ground_range(),
            region: &mut region,
            random: &mut DecorationRandom::new(seed),
            biomes: &[],
            climates: &[],
            seed,
            blur: Blur::new(seed),
            scratch: &mut ore::Scratch::default(),
            bubbles: &mut Vec::new(),
        };
        feature.place(&mut placer, x, y, z).then(|| region.finish())
    }
}

/// The features in `tag` that the biome called `biome` places.
fn flowers_of(loader: &Loader<'_>, biome: &str, tag: &Value) -> Result<Vec<String>, String> {
    let allowed = need(tag, "values")?.as_array().ok_or("a tag is a list")?;
    let biome = loader.document("biome", biome)?;
    let placed = need(&biome, "features")?
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str);
    let mut flowers = Vec::new();
    for id in placed {
        let document = loader.document("placed_feature", id)?;
        if let Some(feature) = document.get("feature")
            && allowed.contains(feature)
            && let Some(name) = feature.as_str()
        {
            flowers.push(name.trim_start_matches("minecraft:").to_owned());
        }
    }
    Ok(flowers)
}
