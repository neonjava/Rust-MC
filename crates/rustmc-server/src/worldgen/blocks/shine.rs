//! How much light each block gives.
//!
//! Why: clients, plants, snow and the spawning of monsters all go by it, so a lamp that is
//! missing here leaves a room dark and full of zombies.
//! Done: every block of the game, in every state.
//! Sources: the light in a hole of stone around each of the 35,723 block states on the official
//! Java 26.3 server (docs/provenance/light.md).

/// The light of a full lamp.
const BRIGHTEST: u8 = 15;
/// Light by the charges of a respawn anchor.
const CHARGES: [u8; 5] = [0, 3, 7, 11, 15];
/// Light of each lit candle in a block, and of a sea pickle under water besides the first.
const EACH: u8 = 3;
const SIDES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// The light, 0 to 15, of the block `name` with the values that `property` gives.
pub(super) fn emitted<'a>(name: &str, property: impl Fn(&str) -> &'a str) -> u8 {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let is = |key: &str| property(key) == "true";
    let count = |key: &str| property(key).parse::<u8>().unwrap_or_default();
    match name {
        "lava"
        | "lava_cauldron"
        | "glowstone"
        | "sea_lantern"
        | "shroomlight"
        | "ochre_froglight"
        | "verdant_froglight"
        | "pearlescent_froglight"
        | "jack_o_lantern"
        | "lantern"
        | "beacon"
        | "conduit"
        | "end_portal"
        | "end_gateway"
        | "fire" => BRIGHTEST,
        _ if name.ends_with("copper_lantern") => BRIGHTEST,
        "torch" | "wall_torch" | "copper_torch" | "copper_wall_torch" | "end_rod" => 14,
        "cave_vines" | "cave_vines_plant" if is("berries") => 14,
        "nether_portal" => 11,
        "soul_torch" | "soul_wall_torch" | "soul_lantern" | "crying_obsidian" | "soul_fire" => 10,
        "glow_lichen" if SIDES.into_iter().any(is) => 7,
        "enchanting_table" | "ender_chest" => 7,
        "sculk_catalyst" => 6,
        "amethyst_cluster" => 5,
        "large_amethyst_bud" => 4,
        "magma_block" => 3,
        "medium_amethyst_bud" | "firefly_bush" => 2,
        "small_amethyst_bud"
        | "brown_mushroom"
        | "brewing_stand"
        | "sculk_sensor"
        | "calibrated_sculk_sensor"
        | "dragon_egg"
        | "end_portal_frame" => 1,
        "sea_pickle" if is("waterlogged") => EACH + EACH * count("pickles"),
        "light" => count("level"),
        "respawn_anchor" => {
            let charges = usize::from(count("charges"));
            CHARGES.get(charges).copied().unwrap_or_default()
        }
        "vault" if property("vault_state") == "inactive" => 6,
        "vault" => 12,
        "trial_spawner" => match property("trial_spawner_state") {
            "waiting_for_players" => 4,
            "active" | "waiting_for_reward_ejection" | "ejecting_reward" => 8,
            _ => 0,
        },
        _ if is("lit") => lit(name, count("candles")),
        _ => 0,
    }
}

/// The light of a block that can be lit, once it is.
fn lit(name: &str, candles: u8) -> u8 {
    let bulb = name.strip_prefix("waxed_").unwrap_or(name);
    match bulb {
        "furnace" | "blast_furnace" | "smoker" => 13,
        "campfire" | "redstone_lamp" | "copper_bulb" => BRIGHTEST,
        "exposed_copper_bulb" => 12,
        "soul_campfire" => 10,
        "redstone_ore" | "deepslate_redstone_ore" => 9,
        "weathered_copper_bulb" => 8,
        "redstone_torch" | "redstone_wall_torch" => 7,
        "oxidized_copper_bulb" => 4,
        _ if name.ends_with("candle_cake") => EACH,
        _ if name.ends_with("candle") => EACH * candles,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The light of a state such as `candle[candles=2,lit=true]`.
    fn of(key: &str) -> u8 {
        let (name, properties) = key.split_once('[').unwrap_or((key, ""));
        emitted(name, |wanted| {
            let pairs = properties.trim_end_matches(']').split(',');
            let mut pairs = pairs.filter_map(|pair| pair.split_once('='));
            pairs
                .find(|(name, _)| *name == wanted)
                .map_or("", |(_, value)| value)
        })
    }

    #[test]
    fn lamps_shine_as_measured_on_the_official_server() {
        for (key, light) in [
            ("candle[candles=1,lit=true]", 3),
            ("red_candle[candles=4,lit=true]", 12),
            ("red_candle[candles=4,lit=false]", 0),
            ("blue_candle_cake[lit=true]", 3),
            ("cake[bites=0]", 0),
            ("copper_torch", 14),
            ("waxed_oxidized_copper_lantern[hanging=true]", 15),
            ("copper_bulb[lit=true,powered=false]", 15),
            ("waxed_exposed_copper_bulb[lit=true,powered=true]", 12),
            ("weathered_copper_bulb[lit=true]", 8),
            ("oxidized_copper_bulb[lit=true]", 4),
            ("oxidized_copper_bulb[lit=false,powered=true]", 0),
            ("redstone_wall_torch[facing=north,lit=true]", 7),
            ("redstone_wall_torch[facing=north,lit=false]", 0),
            ("respawn_anchor[charges=0]", 0),
            ("respawn_anchor[charges=3]", 11),
            ("nether_portal[axis=x]", 11),
            ("vault[ominous=true,vault_state=inactive]", 6),
            ("vault[ominous=false,vault_state=ejecting]", 12),
            ("trial_spawner[trial_spawner_state=waiting_for_players]", 4),
            ("trial_spawner[trial_spawner_state=cooldown]", 0),
            ("glow_lichen[down=false,up=true]", 7),
            ("glow_lichen[down=false,up=false]", 0),
            ("sea_pickle[pickles=2,waterlogged=true]", 9),
            ("sea_pickle[pickles=2,waterlogged=false]", 0),
            ("light[level=9]", 9),
            ("stone", 0),
        ] {
            assert_eq!(of(key), light, "{key}");
        }
    }
}
