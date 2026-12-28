//! What cows, pigs and chickens of cold and warm places look like.
//!
//! Why: a cow from the snow has a thick coat, one from the savanna long horns,
//! and people breed them for their looks. Chickens of each kind lay other eggs.
//!
//! Done: the look a new one gets from its biome, that of a young one, what
//! clients are told, what is kept in the files, and which egg a chicken lays.
//! TODO: throwing eggs, from which chickens of the same kind hatch.
//!
//! Sources: `cow_variant/*.json`, `pig_variant/*.json`, `chicken_variant/*.json`,
//! `loot_table/gameplay/chicken_lay.json` and the biome tags
//! `spawns_cold_variant_farm_animals` and `spawns_warm_variant_farm_animals` of the
//! official Java 26.3 data; entity data and births as watched on its server
//! (docs/provenance/mob-behaviour.md).

use std::collections::BTreeMap;

use super::AnimalKind;
use crate::java_wire::put_varint;
use crate::server::game::Game;
use crate::storage::nbt::Tag;

const VARIANT: &str = "variant";

/// The look, with the index and the type of each kind in the entity data.
const META_COW: (u8, u32) = (18, 0x17);
const META_PIG: (u8, u32) = (19, 0x1c);
const META_CHICKEN: (u8, u32) = (18, 0x1e);

/// Which look it has. The numbers are those of the registries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Climate {
    Cold = 0,
    #[default]
    Temperate = 1,
    Warm = 2,
}

impl Climate {
    const ALL: [Self; 3] = [Self::Cold, Self::Temperate, Self::Warm];

    fn name(self) -> &'static str {
        match self {
            Self::Cold => "minecraft:cold",
            Self::Temperate => "minecraft:temperate",
            Self::Warm => "minecraft:warm",
        }
    }

    /// That of an animal which appears in `biome`.
    fn of_biome(biome: &str) -> Self {
        match biome.strip_prefix("minecraft:").unwrap_or(biome) {
            "snowy_plains"
            | "ice_spikes"
            | "frozen_peaks"
            | "jagged_peaks"
            | "snowy_slopes"
            | "frozen_ocean"
            | "deep_frozen_ocean"
            | "grove"
            | "deep_dark"
            | "frozen_river"
            | "snowy_taiga"
            | "snowy_beach"
            | "the_end"
            | "end_highlands"
            | "end_midlands"
            | "small_end_islands"
            | "end_barrens"
            | "cold_ocean"
            | "deep_cold_ocean"
            | "old_growth_pine_taiga"
            | "old_growth_spruce_taiga"
            | "taiga"
            | "windswept_forest"
            | "windswept_gravelly_hills"
            | "windswept_hills"
            | "stony_peaks"
            | "dappled_forest" => Self::Cold,
            "desert"
            | "warm_ocean"
            | "bamboo_jungle"
            | "jungle"
            | "sparse_jungle"
            | "savanna"
            | "savanna_plateau"
            | "windswept_savanna"
            | "nether_wastes"
            | "soul_sand_valley"
            | "crimson_forest"
            | "warped_forest"
            | "basalt_deltas"
            | "badlands"
            | "eroded_badlands"
            | "wooded_badlands"
            | "mangrove_swamp"
            | "deep_lukewarm_ocean"
            | "lukewarm_ocean" => Self::Warm,
            _ => Self::Temperate,
        }
    }

    /// That of a saved animal.
    pub(super) fn read(tags: &BTreeMap<String, Tag>) -> Self {
        let name = tags.get(VARIANT).and_then(Tag::as_str);
        Self::ALL
            .into_iter()
            .find(|climate| name == Some(climate.name()))
            .unwrap_or_default()
    }

    pub(super) fn write(self, tags: &mut BTreeMap<String, Tag>) {
        tags.insert(VARIANT.to_owned(), Tag::String(self.name().to_owned()));
    }

    /// Tells what an animal of `kind` looks like, if clients would not guess it.
    pub(super) fn put_entry(self, kind: AnimalKind, body: &mut Vec<u8>) {
        if self == Self::default() {
            return;
        }
        if let Some((index, serializer)) = entry_of(kind) {
            body.push(index);
            put_varint(serializer, body);
            put_varint(self as u32, body);
        }
    }

    /// What a chicken with this look lays.
    pub(super) fn egg(self) -> &'static str {
        match self {
            Self::Cold => "minecraft:blue_egg",
            Self::Temperate => "minecraft:egg",
            Self::Warm => "minecraft:brown_egg",
        }
    }
}

/// Where the entity data of `kind` has its look; `None` if it has only one.
fn entry_of(kind: AnimalKind) -> Option<(u8, u32)> {
    match kind {
        AnimalKind::Cow => Some(META_COW),
        AnimalKind::Pig => Some(META_PIG),
        AnimalKind::Chicken => Some(META_CHICKEN),
        _ => None,
    }
}

/// Whether the look of `kind` depends on where it comes from.
pub(super) fn has_climates(kind: AnimalKind) -> bool {
    entry_of(kind).is_some()
}

impl Game {
    /// Gives a new cow, pig or chicken the look of its biome.
    pub(super) fn dress_for_climate(&mut self, id: i32) {
        let Some(animal) = self.animals.get(&id) else {
            return;
        };
        if has_climates(animal.kind) {
            let climate = Climate::of_biome(self.biome_name(animal.position));
            if let Some(animal) = self.animals.get_mut(&id) {
                animal.climate = climate;
            }
        }
    }

    /// Gives a young one the look of one of its parents.
    pub(super) fn inherit_climate(&mut self, young: i32, parents: [i32; 2]) {
        let [Some(one), Some(other)] =
            parents.map(|id| self.animals.get(&id).map(|animal| animal.climate))
        else {
            return;
        };
        let has_climates = |animal: &super::Animal| has_climates(animal.kind);
        if !self.animals.get(&young).is_some_and(has_climates) {
            return;
        }
        let climate = if self.random.next_bool() { one } else { other };
        if let Some(animal) = self.animals.get_mut(&young) {
            animal.climate = climate;
            animal.meta_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests;
