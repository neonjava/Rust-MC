//! Freezing against what was recorded on the official server.
//!
//! Why: the frost has to go the same way as the client's own, tick by tick.
//! Done: freezing, thawing, damage, warm clothes and fire.
//! Sources: docs/provenance/harmful-blocks.md.

use super::super::Harmed;
use super::*;

const IN_SNOW: Surroundings = Surroundings {
    eyes_in_water: false,
    in_water: false,
    in_rain: false,
    in_lava: false,
    fire: None,
    campfire: None,
    cactus: false,
    bush: false,
    rose: false,
    magma: false,
    in_wall: false,
    powder_snow: Some((0, 0)),
    over_block: true,
};

fn wearing(slot: u8, item: &str) -> PlayerInventory {
    let mut inventory = PlayerInventory::new();
    let stack = ItemStack::try_new(item, 1, 1).expect("item");
    inventory.set_slot(slot, Some(stack)).expect("slot");
    inventory
}

#[test]
fn frost_grows_by_one_and_thaws_by_two() {
    let bare = PlayerInventory::new();
    let mut exposure = Exposure::default();
    let mut hits = Vec::new();
    for tick in 1..=300 {
        if let Some((damage, hazard)) =
            exposure.tick_freezing(&IN_SNOW, is_dressed_warm(&bare), tick)
        {
            assert_eq!((damage, hazard), (1.0, Hazard::Freeze));
            hits.push(tick);
        }
        assert_eq!(exposure.frozen, (tick as i32).min(140));
    }
    assert_eq!(hits, [160, 200, 240, 280], "every 40 ticks once at 140");
    let away = Surroundings::default();
    assert_eq!(
        exposure.tick_freezing(&away, is_dressed_warm(&bare), 320),
        None
    );
    assert_eq!(exposure.frozen, 138);
    for tick in 321..389 {
        exposure.tick_freezing(&away, is_dressed_warm(&bare), tick);
    }
    assert_eq!(exposure.frozen, 2);
    exposure.tick_freezing(&away, is_dressed_warm(&bare), 389);
    exposure.tick_freezing(&away, is_dressed_warm(&bare), 390);
    assert_eq!(exposure.frozen, 0);
}

#[test]
fn any_leather_piece_keeps_the_cold_away() {
    for (slot, item) in [
        (HEAD_SLOT, "minecraft:leather_helmet"),
        (CHEST_SLOT, "minecraft:leather_chestplate"),
        (LEGS_SLOT, "minecraft:leather_leggings"),
        (FEET_SLOT, "minecraft:leather_boots"),
    ] {
        let mut exposure = Exposure::default();
        exposure.tick_freezing(&IN_SNOW, is_dressed_warm(&wearing(slot, item)), 1);
        assert_eq!(exposure.frozen, 0, "{item}");
        exposure.frozen = 140;
        exposure.tick_freezing(&IN_SNOW, is_dressed_warm(&wearing(slot, item)), 1);
        assert_eq!(exposure.frozen, 138, "put on while frozen: {item}");
    }
    let mut exposure = Exposure::default();
    let iron = wearing(CHEST_SLOT, "minecraft:iron_chestplate");
    exposure.tick_freezing(&IN_SNOW, is_dressed_warm(&iron), 1);
    assert_eq!(exposure.frozen, 1);
}

#[test]
fn heat_ends_the_frost_and_snow_ends_the_fire() {
    let bare = PlayerInventory::new();
    for heat in [
        Surroundings {
            in_lava: true,
            ..IN_SNOW
        },
        Surroundings {
            fire: Some(1.0),
            ..Surroundings::default()
        },
    ] {
        let mut exposure = Exposure::default();
        exposure.frozen = 140;
        assert_eq!(
            exposure.tick_freezing(&heat, is_dressed_warm(&bare), 40),
            None
        );
        assert_eq!(exposure.frozen, 0);
    }
    let mut burning = Exposure::default();
    burning.fire = 164;
    let harmed = burning.tick_harm(&IN_SNOW, 1, false);
    assert!(harmed.melted && harmed.extinguished);
    assert_eq!(burning.fire, crate::storage::players::NOT_BURNING);
    assert_eq!(burning.tick_harm(&IN_SNOW, 1, false), Harmed::default());
}
