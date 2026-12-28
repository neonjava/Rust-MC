//! Which monsters and animals appear in which biome, from the official data.
//!
//! Why: husks and rabbits belong to deserts, strays and foxes to the snow. The
//! biome files say so, with a weight and the size of a group for each kind.
//!
//! Kinds that RustMC does not have keep their weight and are drawn like the
//! others, so that the rest appear as often as they should.
//!
//! Done: the categories `monster` and `creature` of
//! `minecraft:gameplay/natural_mob_spawns`, and how likely new land has a herd.
//! TODO: the other categories; ocelots, which are among the monsters of a jungle;
//! `spawn_costs`, which only biomes of the Nether have.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use super::super::MonsterKind;
use crate::chunk_adapter::RegistryTables;
use crate::server::game::animals::AnimalKind;
use crate::vanilla::random::RandomSource;

const ATTRIBUTE: &str = "minecraft:gameplay/natural_mob_spawns";
const HERD_CHANCE: &str = "minecraft:gameplay/creature_world_gen_spawn_probability";
/// How likely new land has a herd where the biome does not say
/// (docs/provenance/natural-spawning.md).
const USUAL_HERD_CHANCE: f64 = 0.1;

/// Mobs that appear by the same rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Category {
    Monsters,
    Animals,
}

impl Category {
    fn name(self) -> &'static str {
        match self {
            Self::Monsters => "monster",
            Self::Animals => "creature",
        }
    }

    fn parse(self, kind: &str) -> Option<Newcomer> {
        match self {
            Self::Monsters => MonsterKind::parse(kind).map(Newcomer::Monster),
            Self::Animals => AnimalKind::parse(kind).map(Newcomer::Animal),
        }
    }
}

/// What appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) enum Newcomer {
    Monster(MonsterKind),
    Animal(AnimalKind),
}

/// One line of a biome's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// Missing for a kind RustMC does not have.
    kind: Option<Newcomer>,
    weight: u32,
    /// The least and the most of a group.
    count: (u32, u32),
}

/// What a biome has.
#[derive(Debug, Clone)]
struct Inhabitants {
    monsters: Vec<Entry>,
    animals: Vec<Entry>,
    herd_chance: f64,
}

impl Inhabitants {
    fn read(biome: &Value) -> Result<Self, String> {
        let herd_chance = match biome.pointer(&attribute(HERD_CHANCE)) {
            None => USUAL_HERD_CHANCE,
            // A chance of 1 would never end.
            Some(chance) => chance
                .as_f64()
                .filter(|chance| (0.0..1.0).contains(chance))
                .ok_or("no usable chance of a herd")?,
        };
        Ok(Self {
            monsters: entries_of(biome, Category::Monsters)?,
            animals: entries_of(biome, Category::Animals)?,
            herd_chance,
        })
    }

    fn of(&self, category: Category) -> &[Entry] {
        match category {
            Category::Monsters => &self.monsters,
            Category::Animals => &self.animals,
        }
    }
}

/// The monsters and animals of every biome, by its network id.
#[derive(Debug, Default)]
pub struct SpawnLists(HashMap<u32, Inhabitants>);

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
            lists.insert(
                id,
                Inhabitants::read(&biome).map_err(|error| named(&error))?,
            );
        }
        Ok(Self(lists))
    }

    /// The same list for every biome of a test.
    #[cfg(test)]
    pub fn everywhere(biomes: std::ops::Range<u32>, biome: &Value) -> Self {
        let lists = Inhabitants::read(biome).expect("lists");
        Self(biomes.map(|id| (id, lists.clone())).collect())
    }

    /// Draws a kind for `biome` and the size of its group. The outer `None` means
    /// that nothing appears there, the inner one a kind RustMC does not have.
    pub(in crate::server::game) fn draw(
        &self,
        category: Category,
        biome: u32,
        random: &mut RandomSource,
    ) -> Option<(Option<Newcomer>, u32)> {
        let list = self.0.get(&biome)?.of(category);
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
    pub(super) fn has(&self, biome: u32, kind: Newcomer) -> bool {
        self.0.get(&biome).is_some_and(|lists| {
            let list = match kind {
                Newcomer::Monster(_) => &lists.monsters,
                Newcomer::Animal(_) => &lists.animals,
            };
            list.iter().any(|entry| entry.kind == Some(kind))
        })
    }

    /// How likely new land of `biome` has a herd, and after it another one.
    pub(in crate::server::game) fn herd_chance(&self, biome: u32) -> f64 {
        self.0.get(&biome).map_or(0.0, |lists| lists.herd_chance)
    }
}

/// The largest group and weight that are believed.
const MOST: u64 = 1_000;

/// Where a biome file has the attribute `name`.
fn attribute(name: &str) -> String {
    format!("/attributes/{}", name.replace('/', "~1"))
}

fn entries_of(biome: &Value, category: Category) -> Result<Vec<Entry>, String> {
    let name = category.name();
    let list = biome
        .pointer(&attribute(ATTRIBUTE))
        .and_then(|spawns| spawns.pointer(&format!("/argument/spawns_by_category/{name}")));
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .ok_or_else(|| format!("the category {name} is not a list"))?;
    list.iter().map(|value| entry(value, category)).collect()
}

fn entry(value: &Value, category: Category) -> Result<Entry, String> {
    let number = |value: Option<&Value>, what: &str| {
        value
            .and_then(Value::as_u64)
            .filter(|number| *number <= MOST)
            .map(|number| number as u32)
            .ok_or_else(|| format!("a mob without a usable {what}"))
    };
    let name = value.get("type").and_then(Value::as_str);
    let name = name.ok_or("a mob without a type")?;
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
        kind: category.parse(name),
        weight: number(value.get("weight"), "weight")?,
        count,
    })
}
