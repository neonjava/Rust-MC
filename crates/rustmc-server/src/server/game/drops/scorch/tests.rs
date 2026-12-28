//! Items and orbs in fire, lava and water, tick by tick as on the official server.
//!
//! Sources: docs/provenance/items-on-the-ground.md.

use super::*;
use crate::item::ItemStack;
use crate::server::game::falling::tests::add_player;
use crate::server::game::fluids::tests::{fill_floor, make_game, set_named, tables_with};
use crate::server::items::ItemTable;
use crate::storage::entities::Placed;
use crate::storage::nbt::Tag;
use crate::storage::orbs::{SavedOrb, new_orb_tags};
use crate::vanilla::feature::BlockTags;
use std::path::PathBuf;

/// What burns or puts out, each in a block of its own on or in the ground.
const FIRE_AT: (i32, i32, i32) = (3, 64, 3);
const SOUL_FIRE_AT: (i32, i32, i32) = (7, 64, 3);
const CACTUS_AT: (i32, i32, i32) = (11, 64, 3);
const LAVA_AT: (i32, i32, i32) = (4, 63, 11);
const WATER_AT: (i32, i32, i32) = (9, 63, 11);

struct Hearth {
    game: Game,
    dir: PathBuf,
}

impl Hearth {
    fn new() -> Self {
        let names = [
            "minecraft:fire[age=0]",
            "minecraft:soul_fire",
            "minecraft:cactus[age=0]",
            "minecraft:lava[level=0]",
            "minecraft:water[level=0]",
        ];
        let tables = tables_with(names.map(str::to_owned));
        let (mut game, dir) = make_game(tables, BlockTags::for_tests(), &[(0, 0)]);
        fill_floor(&mut game, 62, 0..16, 0..16);
        fill_floor(&mut game, 63, 0..16, 0..16);
        for (at, name) in [FIRE_AT, SOUL_FIRE_AT, CACTUS_AT].into_iter().zip(names) {
            // Without the look at what it stands on.
            let state = game.source.tables.state(name).expect(name).id;
            game.store.set_block(at.0, at.1, at.2, state);
        }
        for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
            for ((x, y, z), name) in [(LAVA_AT, names[3]), (WATER_AT, names[4])] {
                set_named(&mut game, (x + dx, y, z + dz), name);
            }
        }
        game.items = ItemTable::from_pairs(&[("minecraft:stick", 64)]);
        (game.item_entity_type, game.xp_orb_entity_type) = (Some(1), Some(2));
        // Too far away for orbs to follow.
        let _told = add_player(&mut game, 1, [15.5, 90.0, 15.5]);
        Self { game, dir }
    }

    /// Lets an item or an orb that burns for `left` ticks start at `at`, and says what its
    /// health and its flames are after each tick, until it is gone.
    fn watch(
        &mut self,
        is_orb: bool,
        at: [f64; 3],
        velocity: [f64; 3],
        left: i16,
    ) -> Vec<(i16, i16)> {
        let game = &mut self.game;
        if is_orb {
            let placed = Placed {
                uuid: [9; 16],
                position: at,
                velocity,
                on_ground: false,
            };
            let orb = SavedOrb {
                placed,
                yaw: 0.0,
                value: 7,
                count: 1,
                age: 0,
                health: SavedOrb::HEALTH,
                fire: left,
                other: new_orb_tags(),
            };
            game.add_saved_orb(orb, None);
        } else {
            let stick = ItemStack::try_new("minecraft:stick", 1, 64).expect("stick");
            let id = game.add_item(stick, at, velocity, i16::MAX).expect("item");
            game.drops.get_mut(&id).expect("item").flames = Flames::saved(left);
        }
        let mut told = Vec::new();
        const MOST: usize = 200;
        while told.len() < MOST {
            game.tick_drops();
            game.tick_xp_orbs();
            game.tick += 1;
            use crate::server::game::entity_files::Kept;
            let tag = match is_orb {
                true => game.xp_orbs.values().next().and_then(Kept::tag),
                false => game.drops.values().next().and_then(Kept::tag),
            };
            let Some(tag) = tag else {
                return told;
            };
            let short = |name| match tag.get(name) {
                Some(Tag::Short(value)) => *value,
                other => panic!("{name} is {other:?}"),
            };
            told.push((short("Health"), short("Fire")));
        }
        game.drops.clear();
        game.xp_orbs.clear();
        told
    }

    /// The same for both kinds.
    fn both(&mut self, at: [f64; 3], velocity: [f64; 3], left: i16) -> [Vec<(i16, i16)>; 2] {
        [true, false].map(|is_orb| self.watch(is_orb, at, velocity, left))
    }
}

impl Drop for Hearth {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The middle of a block, `above` its bottom.
fn over((x, y, z): (i32, i32, i32), above: f64) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y) + above, f64::from(z) + 0.5]
}

const STILL: [f64; 3] = [0.0; 3];

#[test]
fn fire_and_lava_light_what_falls_into_them() {
    let mut hearth = Hearth::new();
    for told in hearth.both(over(FIRE_AT, 0.2), STILL, 0) {
        assert_eq!(told, [(4, 160), (2, 160)]);
    }
    for told in hearth.both(over(SOUL_FIRE_AT, 0.2), STILL, 0) {
        assert_eq!(told, [(3, 160)]);
    }
    for told in hearth.both(over(LAVA_AT, 0.8), STILL, 0) {
        assert_eq!(told, [(1, 300)]);
    }
    // From three blocks up it takes an orb twelve ticks, an item eleven.
    let [orb, item] = hearth.both(over(LAVA_AT, 3.0), STILL, 0);
    assert_eq!((orb.len(), orb.last()), (12, Some(&(1, 300))));
    assert_eq!((item.len(), item.last()), (11, Some(&(1, 300))));
}

#[test]
fn what_flew_through_a_fire_burns_on() {
    let mut hearth = Hearth::new();
    for told in hearth.both(over(FIRE_AT, 0.2), [0.0, 0.0, 0.5], 0) {
        assert_eq!(told[..4], [(4, 160), (2, 160), (1, 159), (1, 158)]);
        assert_eq!((told.len(), told.last()), (22, Some(&(1, 140))));
    }
    for told in hearth.both([13.5, 64.0, 13.5], STILL, 45) {
        assert_eq!((told[4], told[5]), ((5, 40), (4, 39)));
        assert_eq!((told[25], told[44]), ((3, 19), (3, 0)));
        assert_eq!(told.last(), Some(&(3, 0)));
    }
}

#[test]
fn a_cactus_pricks_and_water_puts_out() {
    let mut hearth = Hearth::new();
    let [x, y, z] = over(CACTUS_AT, 1.1);
    let [orb, item] = hearth.both([x + 0.4, y, z], STILL, 0);
    let healths = |told: Vec<(i16, i16)>| told.into_iter().map(|now| now.0).collect::<Vec<_>>();
    assert_eq!(healths(orb), [5, 5, 4, 3, 2, 1]);
    assert_eq!(healths(item), [5, 4, 3, 2, 1]);
    for told in hearth.both(over(WATER_AT, 0.2), STILL, 45) {
        assert!(told.iter().all(|now| *now == (5, 0)), "{told:?}");
    }
}

#[test]
fn viewers_see_flames_a_tick_after_the_fire() {
    let mut flames = Flames::default();
    let mut hearth = Hearth::new();
    let at = over(FIRE_AT, 0.0);
    let way = |at| Way {
        entity_id: 5,
        from: at,
        to: at,
        half_width: 0.125,
        height: 0.25,
        wet: [None; 2],
        is_fireproof: false,
    };
    assert!(hearth.game.scorch(&mut flames, &way(at)).news.is_none());
    let news = hearth.game.scorch(&mut flames, &way(at)).news;
    assert_eq!(news.expect("flames").body, [5, 0, 0, 1, 0xff]);
    // Rain puts it out without a sound, and nobody sees flames a tick later.
    hearth.game.weather.pour();
    let dry = [13.5, 64.0, 13.5];
    assert!(hearth.game.scorch(&mut flames, &way(dry)).news.is_none());
    assert_eq!(flames.left(), 0);
    let news = hearth.game.scorch(&mut flames, &way(dry)).news;
    assert_eq!(news.expect("no flames").body, [5, 0, 0, 0, 0xff]);
}
