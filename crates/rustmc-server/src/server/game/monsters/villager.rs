//! What is left of the villager in a zombie villager: its clothes and trade.
//!
//! Why: players tell by them which villager they would get back.
//! Done: clothes by the biome it appears in, a random trade, how they are
//! shown and saved.
//! TODO: curing, and villagers that zombies turn; there are no villagers yet.
//!
//! Sources: `/data get entity` and `Set Entity Data` of zombie villagers in all 67
//! biomes on the official Java 26.3 server
//! (docs/provenance/animals-and-monsters.md); `minecraft:villager_type` and
//! `minecraft:villager_profession` in `reports/registries.json`.

use std::collections::BTreeMap;

use crate::java_wire::put_varint;
use crate::server::game::Game;
use crate::storage::nbt::Tag;
use crate::vanilla::random::RandomSource;

/// In the order of the registries.
const CLOTHES: [&str; 7] = [
    "desert", "jungle", "plains", "savanna", "snow", "swamp", "taiga",
];
const TRADES: [&str; 15] = [
    "none",
    "armorer",
    "butcher",
    "cartographer",
    "cleric",
    "farmer",
    "fisherman",
    "fletcher",
    "leatherworker",
    "librarian",
    "mason",
    "nitwit",
    "shepherd",
    "toolsmith",
    "weaponsmith",
];
const PLAINS: u32 = 2;
/// The best a villager gets at its trade.
const BEST: i32 = 5;

/// The registry of biomes.
const BIOMES: &str = "minecraft:worldgen/biome";

const DATA: &str = "VillagerData";
const FINAL: &str = "VillagerDataFinalized";

const META_DATA: u8 = 20;
const META_FINAL: u8 = 21;
const META_TYPE_BOOLEAN: u32 = 8;
const META_TYPE_VILLAGER: u32 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::server::game) struct Villager {
    clothes: u32,
    trade: u32,
    level: u32,
}

impl Villager {
    /// One that appears in `biome`.
    pub fn of_biome(biome: &str, random: &mut RandomSource) -> Self {
        Self {
            clothes: clothes_in(biome),
            trade: random.next_int_bounded(TRADES.len() as u32),
            level: 1,
        }
    }

    pub fn read(tags: &BTreeMap<String, Tag>) -> Self {
        let data = tags.get(DATA);
        let of = |field: &str, names: &[&str]| {
            let id = match data?.get(field)? {
                Tag::String(id) => id.strip_prefix("minecraft:").unwrap_or(id),
                _ => return None,
            };
            let place = names.iter().position(|name| *name == id)?;
            u32::try_from(place).ok()
        };
        let level = data
            .and_then(|data| data.get("level"))
            .and_then(Tag::as_i32);
        Self {
            clothes: of("type", &CLOTHES).unwrap_or(PLAINS),
            trade: of("profession", &TRADES).unwrap_or(0),
            level: level.unwrap_or(1).clamp(1, BEST) as u32,
        }
    }

    pub fn write(&self, tags: &mut BTreeMap<String, Tag>) {
        let name = |names: &[&str], id: u32| {
            let name = names.get(id as usize).copied().unwrap_or_default();
            Tag::String(format!("minecraft:{name}"))
        };
        let data = [
            ("type", name(&CLOTHES, self.clothes)),
            ("profession", name(&TRADES, self.trade)),
            ("level", Tag::Int(self.level as i32)),
        ];
        let data = data.map(|(name, tag)| (name.to_owned(), tag));
        tags.insert(DATA.to_owned(), Tag::Compound(data.into()));
        tags.insert(FINAL.to_owned(), Tag::Byte(1));
    }

    /// Its entries of `Set Entity Data`.
    pub fn put_entries(&self, body: &mut Vec<u8>) {
        body.push(META_DATA);
        for part in [META_TYPE_VILLAGER, self.clothes, self.trade, self.level] {
            put_varint(part, body);
        }
        body.push(META_FINAL);
        put_varint(META_TYPE_BOOLEAN, body);
        body.push(1);
    }
}

/// What villagers wear in `biome`; in all others it is as in the plains.
fn clothes_in(biome: &str) -> u32 {
    match biome.strip_prefix("minecraft:").unwrap_or(biome) {
        "badlands" | "desert" | "eroded_badlands" | "wooded_badlands" => 0,
        "bamboo_jungle" | "jungle" | "sparse_jungle" => 1,
        "savanna" | "savanna_plateau" | "windswept_savanna" => 3,
        "deep_frozen_ocean" | "frozen_ocean" | "frozen_peaks" | "frozen_river" | "grove"
        | "ice_spikes" | "jagged_peaks" | "snowy_beach" | "snowy_plains" | "snowy_slopes"
        | "snowy_taiga" => 4,
        "mangrove_swamp" | "swamp" => 5,
        "old_growth_pine_taiga"
        | "old_growth_spruce_taiga"
        | "taiga"
        | "windswept_forest"
        | "windswept_gravelly_hills"
        | "windswept_hills" => 6,
        _ => PLAINS,
    }
}

impl Game {
    /// The villager that a new zombie villager at `position` was.
    pub(super) fn new_villager(&mut self, position: [f64; 3]) -> Villager {
        let biome = self.biome_name(position).to_owned();
        Villager::of_biome(&biome, &mut self.random)
    }

    /// The biome at `position`, or nothing if it is not loaded.
    pub(in crate::server::game) fn biome_name(&self, position: [f64; 3]) -> &str {
        let [x, y, z] = position.map(|part| part.floor() as i32);
        let biomes = &self.manifest.registries;
        let biome = self.store.biome((x, y, z)).and_then(|id| {
            let (_, names) = biomes.iter().find(|(name, _)| name == BIOMES)?;
            names.get(id as usize)
        });
        biome.map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cleric_from_the_snow_looks_as_on_the_official_server() {
        let mut random = RandomSource::from_world_seed(1);
        let mut villager = Villager::of_biome("minecraft:grove", &mut random);
        (villager.trade, villager.level) = (4, 2);
        let mut body = Vec::new();
        villager.put_entries(&mut body);
        assert_eq!(body, [0x14, 0x12, 4, 4, 2, 0x15, 0x08, 1]);
        let mut tags = BTreeMap::new();
        villager.write(&mut tags);
        assert_eq!(Villager::read(&tags), villager);
    }

    #[test]
    fn unknown_data_becomes_a_villager_without_a_trade() {
        let plain = Villager {
            clothes: PLAINS,
            trade: 0,
            level: 1,
        };
        assert_eq!(Villager::read(&BTreeMap::new()), plain);
        let odd = [
            ("type", Tag::String("mod:moon".to_owned())),
            ("profession", Tag::Int(3)),
            ("level", Tag::Int(-7)),
        ];
        let odd = odd.map(|(name, tag)| (name.to_owned(), tag));
        let tags = BTreeMap::from([(DATA.to_owned(), Tag::Compound(odd.into()))]);
        assert_eq!(Villager::read(&tags), plain);
        assert_eq!(clothes_in("mod:moon"), PLAINS);
    }
}
