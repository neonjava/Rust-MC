//! Which monsters appear in which biome, from the official data.
//!
//! Why: husks belong to deserts and strays to the snow. The biome files say
//! so, with a weight and the size of a group for each kind.
//!
//! Kinds that RustMC does not have keep their weight and are drawn like the
//! others, so that the rest appear as often as they should.
//!
//! Done: the category `monster` of `minecraft:gameplay/natural_mob_spawns`.
//! TODO: the other categories, and `spawn_costs`, which only biomes of the
//! Nether have.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use super::super::MonsterKind;
use crate::chunk_adapter::RegistryTables;
use crate::vanilla::random::RandomSource;

const ATTRIBUTE: &str = "minecraft:gameplay/natural_mob_spawns";

/// One line of a biome's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// Missing for a kind RustMC does not have.
    kind: Option<MonsterKind>,
    weight: u32,
    /// The least and the most of a group.
    count: (u32, u32),
}

/// The monsters of every biome, by its network id.
#[derive(Debug, Default)]
pub struct SpawnLists(HashMap<u32, Vec<Entry>>);

impl SpawnLists {
    /// Reads `<data>/minecraft/worldgen/biome/*.json` for the biomes in `tables`.
    pub fn load(data: &Path, tables: &RegistryTables) -> Result<Self, String> {
        let folder = data.join("minecraft").join("worldgen").join("biome");
        let mut lists = HashMap::new();
        for (name, id) in tables.biomes() {
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            let path = folder.join(format!("{short}.json"));
            let named = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
            let text = std::fs::read_to_string(&path).map_err(|error| named(&error))?;
            let biome = serde_json::from_str(&text).map_err(|error| named(&error))?;
            lists.insert(id, monsters_of(&biome).map_err(|error| named(&error))?);
        }
        Ok(Self(lists))
    }

    /// The same list for every biome of a test.
    #[cfg(test)]
    pub fn everywhere(biomes: std::ops::Range<u32>, biome: &Value) -> Self {
        let list = monsters_of(biome).expect("list");
        Self(biomes.map(|id| (id, list.clone())).collect())
    }

    /// Draws a kind for `biome` and the size of its group. The outer `None` means
    /// that nothing appears there, the inner one a kind RustMC does not have.
    pub(super) fn draw(
        &self,
        biome: u32,
        random: &mut RandomSource,
    ) -> Option<(Option<MonsterKind>, u32)> {
        let list = self.0.get(&biome)?;
        let total: u32 = list.iter().map(|entry| entry.weight).sum();
        if total == 0 {
            return None;
        }
        let mut left = random.next_int_bounded(total);
        let entry = list.iter().find(|entry| {
            let is_it = left < entry.weight;
            left = left.saturating_sub(entry.weight);
            is_it
        })?;
        let (least, most) = entry.count;
        Some((
            entry.kind,
            least + random.next_int_bounded(most - least + 1),
        ))
    }

    /// Whether `kind` belongs to `biome`.
    pub(super) fn has(&self, biome: u32, kind: MonsterKind) -> bool {
        self.0
            .get(&biome)
            .is_some_and(|list| list.iter().any(|entry| entry.kind == Some(kind)))
    }
}

/// The largest group and weight that are believed.
const MOST: u64 = 1_000;

fn monsters_of(biome: &Value) -> Result<Vec<Entry>, String> {
    let list = biome
        .pointer(&format!("/attributes/{}", ATTRIBUTE.replace('/', "~1")))
        .and_then(|spawns| spawns.pointer("/argument/spawns_by_category/monster"));
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    let list = list.as_array().ok_or("the monsters are not a list")?;
    list.iter().map(entry).collect()
}

fn entry(value: &Value) -> Result<Entry, String> {
    let number = |value: Option<&Value>, what: &str| {
        value
            .and_then(Value::as_u64)
            .filter(|number| *number <= MOST)
            .map(|number| number as u32)
            .ok_or_else(|| format!("a monster without a usable {what}"))
    };
    let name = value.get("type").and_then(Value::as_str);
    let name = name.ok_or("a monster without a type")?;
    let count = value.get("count");
    let count = match count.and_then(|count| count.get("min_inclusive")) {
        Some(least) => (
            number(Some(least), "count")?,
            number(count.and_then(|count| count.get("max_inclusive")), "count")?,
        ),
        None => {
            let count = number(count, "count")?;
            (count, count)
        }
    };
    if count.0 > count.1 {
        return Err(format!(
            "{name}: the smallest group is larger than the largest"
        ));
    }
    Ok(Entry {
        kind: MonsterKind::parse(name),
        weight: number(value.get("weight"), "weight")?,
        count,
    })
}
