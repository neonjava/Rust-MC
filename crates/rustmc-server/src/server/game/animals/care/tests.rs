//! Feeding, breeding, shearing and taming.
//!
//! Sources: docs/provenance/mob-behaviour.md.

use super::*;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::server::connection::Outgoing;
use crate::server::game::animals::MATE_COMPLETE_TICKS;
use crate::server::game::animals::cats::tests::{FEET, end, person, with_one};
use crate::server::game::falling::tests::add_player;
use crate::server::items::ItemTable;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

const FARMER: ConnectionId = 1;
const WATCHER: ConnectionId = 2;
const FARM: [f64; 3] = [24.5, FEET, 24.5];

struct Farm {
    game: Game,
    dir: PathBuf,
    told: [Receiver<Outgoing>; 2],
}

impl Farm {
    /// A farmer with `item` beside `count` animals, and one who watches.
    fn new(kind: AnimalKind, count: usize, item: &str) -> (Self, Vec<i32>) {
        let (mut game, dir, animal) = with_one(kind);
        let [x, y, z] = FARM;
        const ORBS: u32 = 1_000;
        const LASTS: u32 = 238;
        game.xp_orb_entity_type = Some(ORBS);
        game.items = ItemTable::from_damage_triples(&[(SHEARS, 1, Some(LASTS))]);
        let ids = (0..count).map(|at| {
            let place = [x + at as f64, y, z + 1.5];
            game.spawn_animal(kind, place, false, Some(0)).expect("one")
        });
        let ids = ids.collect();
        drop(animal);
        let told = [(FARMER, FARM), (WATCHER, [x, y, z - 5.0])]
            .map(|(id, place)| add_player(&mut game, id, place));
        let farmer = game.players.get_mut(&FARMER).expect("the farmer");
        let slot = farmer.inventory.held_slot();
        let stack = ItemStack::try_new(item, 1, 64).expect("stack");
        farmer.inventory.set_slot(slot, Some(stack)).expect("slot");
        let farmer = farmer.entity_id;
        let watcher = game.players.get_mut(&WATCHER).expect("the watcher");
        watcher.seen.insert(farmer);
        (Self { game, dir, told }, ids)
    }

    fn click(&mut self, animal: i32) {
        let mut body = Vec::new();
        put_varint(animal as u32, &mut body);
        body.extend([0; 3]); // the main hand, at its feet, not sneaking
        self.game
            .interact_entity(FARMER, &body)
            .expect("a good packet");
    }

    /// How many packets of a kind the farmer and the watcher got.
    fn count(&self, id: u32) -> [usize; 2] {
        let got = |told: &Receiver<Outgoing>| {
            told.try_iter()
                .filter(|out| match out {
                    Outgoing::Packet(packet) => packet.id == id,
                    Outgoing::Shared(packet) => packet.id == id,
                    _ => false,
                })
                .count()
        };
        self.told.each_ref().map(got)
    }

    fn holds(&self) -> Option<&ItemStack> {
        self.game.players[&FARMER].inventory.held_item()
    }

    fn end(self) {
        end(self.game, self.dir);
    }
}

#[test]
fn a_fed_pair_has_one_young_beside_who_was_ready_first() {
    let (mut farm, ids) = Farm::new(AnimalKind::Cow, 2, "minecraft:wheat");
    for id in &ids {
        let farmer = farm.game.players.get_mut(&FARMER).expect("the farmer");
        let slot = farmer.inventory.held_slot();
        let wheat = ItemStack::try_new("minecraft:wheat", 1, 64).expect("wheat");
        farmer.inventory.set_slot(slot, Some(wheat)).expect("slot");
        farm.click(*id);
        assert_eq!(farm.holds(), None, "it ate the wheat");
    }
    assert_eq!(farm.count(clientbound::SWING_ANIMATION), [2, 2]);
    for _ in 0..=MATE_COMPLETE_TICKS {
        farm.game.tick_animals();
        farm.game.tick += 1;
    }
    let young: Vec<_> = farm
        .game
        .animals
        .values()
        .filter(|one| one.is_baby())
        .collect();
    assert_eq!(young.len(), 1);
    let away = |place: &[f64; 3]| (place[0] - young[0].position[0]).abs();
    let parents: Vec<_> = ids
        .iter()
        .map(|id| farm.game.animals[id].position)
        .collect();
    assert!(parents.iter().any(|place| away(place) < 0.1), "{parents:?}");
    let apart = (parents[0][0] - parents[1][0]).abs();
    assert!(apart < 1.0, "they come together: {parents:?}");
    let orbs: Vec<_> = farm.game.xp_orbs.values().map(|orb| orb.value).collect();
    assert!(matches!(orbs[..], [1..=7]), "{orbs:?}");
    farm.end();
}

#[test]
fn a_fed_calf_grows_by_whole_seconds_and_sparks() {
    for (before, after) in [
        (-23_988, -21_608),
        (-1_978, -1_798),
        (-378, -358),
        (-88, -88),
    ] {
        let (mut farm, ids) = Farm::new(AnimalKind::Cow, 1, "minecraft:wheat");
        farm.game.animals.get_mut(&ids[0]).expect("calf").age = before;
        farm.click(ids[0]);
        assert_eq!(farm.game.animals[&ids[0]].age, after, "from {before}");
        assert_eq!(farm.count(clientbound::SWING_ANIMATION), [0, 1]);
        for _ in 0..GLAD_TICKS + GLAD_SPARK_TICKS {
            farm.game.tick_animals();
            farm.game.tick += 1;
        }
        let glad = farm.game.animals[&ids[0]].glad_ticks;
        assert_eq!(glad, 0);
        farm.end();
    }
}

#[test]
fn shears_give_single_wool_once_and_wear() {
    let (mut farm, ids) = Farm::new(AnimalKind::Sheep, 1, SHEARS);
    farm.click(ids[0]);
    farm.click(ids[0]);
    assert_eq!(farm.count(clientbound::SWING_ANIMATION), [1, 1]);
    let wool: Vec<_> = farm.game.drops.values().map(|drop| &drop.item).collect();
    assert!((1..=MOST_WOOL as usize).contains(&wool.len()));
    for one in &wool {
        assert_eq!(
            (one.stack.item(), one.stack.count()),
            ("minecraft:white_wool", 1)
        );
        assert_eq!(one.position[1], FEET + WOOL_FROM);
    }
    let shears = farm.holds().expect("shears");
    assert_eq!(shears.components().damage(), Some(1));
    farm.end();
}

#[test]
fn wild_wolves_like_meat_but_have_no_young() {
    let (mut farm, ids) = Farm::new(AnimalKind::Wolf, 1, "minecraft:beef");
    farm.click(ids[0]);
    assert_eq!(farm.holds(), None);
    let wolf = farm.game.animals.get_mut(&ids[0]).expect("wolf");
    assert!(wolf.in_love_ticks > 0 && !wolf.seeks_mate());
    wolf.wolf.as_mut().expect("wolf").pet.owner = Some([1; 16]);
    assert!(wolf.seeks_mate());
    farm.end();
}

#[test]
fn a_new_cat_waits_for_the_fish_of_who_is_near_and_still() {
    let (mut game, dir, mut cat) = with_one(AnimalKind::Cat);
    let near = [person(26.5, true)];
    for _ in 0..5 {
        game.cat_errand(&mut cat, &near);
        assert!(cat.cat.as_ref().expect("cat").creeps);
    }
    let mut moved = [person(27.5, true)];
    moved[0].feet[2] += 1.0;
    game.cat_errand(&mut cat, &moved);
    assert!(
        !cat.cat.as_ref().expect("cat").creeps,
        "who moves scares it"
    );
    end(game, dir);
}

#[test]
fn a_collar_of_the_same_colour_makes_a_cat_sit() {
    let (mut farm, ids) = Farm::new(AnimalKind::Cat, 1, "minecraft:red_dye");
    let id = ids[0];
    let owner = farm.game.players[&FARMER].profile.uuid;
    let cat = |farm: &mut Farm| farm.game.animals[&id].cat.clone().expect("cat").pet;
    let animal = farm.game.animals.get_mut(&id).expect("cat");
    animal.cat.as_mut().expect("cat").pet.owner = Some(owner);
    let was = cat(&mut farm);
    farm.click(id);
    let is = cat(&mut farm);
    assert!(
        is.sits != was.sits && is.collar == was.collar,
        "red is the first colour"
    );
    assert!(farm.holds().is_some(), "it keeps the dye");
    farm.end();
}

#[test]
fn who_dies_from_a_blow_is_heard_as_it_comes_down() {
    let (mut farm, ids) = Farm::new(AnimalKind::Pig, 1, SHEARS);
    let ids_of_sounds = std::sync::Arc::get_mut(&mut farm.game.ids).expect("only this game");
    ids_of_sounds.know_sound("minecraft:entity.pig.step");
    let animal = farm.game.animals.get_mut(&ids[0]).expect("the pig");
    animal.position = FARM;
    (animal.on_ground, animal.velocity) = (false, [0.0, 0.36, 0.4]);
    let mut dead = farm.game.animals.remove(&ids[0]).expect("the pig");
    farm.count(clientbound::SOUND);
    let heard: Vec<_> = (1..20)
        .filter(|_| {
            farm.game.throw_dead_animal(&mut dead);
            farm.count(clientbound::SOUND)[0] > 0
        })
        .collect();
    // 9 to 13 ticks after the blow on the official server.
    assert!(matches!(heard[..], [9..=13]), "{heard:?}");
    farm.end();
}
