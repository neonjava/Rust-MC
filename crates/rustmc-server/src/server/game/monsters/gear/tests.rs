//! Tests of what monsters hold and wear.
//!
//! Sources: docs/provenance/monster-gear.md.

use super::super::Monster;
use super::*;
use crate::server::game::falling::tests::{add_player, test_game};
use crate::server::game::harm::{Hazard, Source, Striker};

const HELMET: &str = "minecraft:leather_helmet";
const LASTS: u32 = 55;

fn items() -> ItemTable {
    let worn = |slot: &str, amount: u32| {
        format!(
            r#"{{"components":{{"minecraft:max_stack_size":1,"minecraft:max_damage":{LASTS},
            "minecraft:equippable":{{"slot":"{slot}"}},"minecraft:attribute_modifiers":[
            {{"type":"minecraft:armor","amount":{amount},"id":"minecraft:armor.{slot}",
            "operation":"add_value","slot":"{slot}"}}]}}}}"#
        )
    };
    let sword = r#"{"components":{"minecraft:max_stack_size":1,"minecraft:max_damage":250,
        "minecraft:attribute_modifiers":[{"type":"minecraft:attack_damage","amount":5.0,
        "id":"minecraft:base_attack_damage","operation":"add_value","slot":"mainhand"}]}}"#;
    ItemTable::from_reports(&[
        ("leather_helmet", &worn("head", 1)),
        ("iron_chestplate", &worn("chest", 6)),
        ("iron_sword", sword),
    ])
}

/// A zombie in a test world that has `what` in a slot.
fn with(slot: &str, what: &str) -> (Game, std::path::PathBuf, i32) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.items = items();
    let mut zombie = Monster::new_for_test(MonsterKind::Zombie, 7, [8.5, 65.0, 8.5]);
    let held = compound(&[(slot, item_tag(what.to_owned()))]);
    zombie.other.insert(EQUIPMENT.to_owned(), held);
    zombie.gear = Gear::of(MonsterKind::Zombie, &zombie.other, &game.items);
    game.monsters.insert(7, zombie);
    (game, dir, 7)
}

fn end(game: Game, dir: std::path::PathBuf) {
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
}

/// How many of `count` new ones have something in each of `slots`.
fn new_ones(kind: MonsterKind, difficulty: Difficulty, day_time: u64, slots: &[&str]) -> Vec<f64> {
    const COUNT: usize = 40_000;
    let mut random = RandomSource::from_world_seed(11);
    let danger = danger(difficulty, day_time);
    let mut has = vec![0; slots.len()];
    for _ in 0..COUNT {
        let tags: BTreeMap<_, _> = new_gear(kind, difficulty, danger, &mut random)
            .into_iter()
            .collect();
        for (has, slot) in has.iter_mut().zip(slots) {
            *has += usize::from(
                tags.get(EQUIPMENT)
                    .is_some_and(|all| all.get(slot).is_some()),
            );
        }
    }
    has.iter().map(|has| *has as f64 / COUNT as f64).collect()
}

fn near(got: &[f64], wanted: &[f64]) {
    for (got, wanted) in got.iter().zip(wanted) {
        assert!((got - wanted).abs() < 0.004, "{got} instead of {wanted}");
    }
}

#[test]
fn new_ones_are_armed_as_often_as_on_the_official_server() {
    use Difficulty::{Easy, Hard, Normal};
    const SLOTS: [&str; 5] = ["mainhand", "head", "chest", "legs", "feet"];
    let zombies = |difficulty| new_ones(MonsterKind::Zombie, difficulty, 0, &SLOTS);
    near(&zombies(Easy), &[0.0094, 0.0, 0.0, 0.0, 0.0]);
    near(&zombies(Normal), &[0.0094, 0.0, 0.0, 0.0, 0.0]);
    near(&zombies(Hard), &[0.0492, 0.0185, 0.016, 0.0146, 0.0131]);
    let skeletons = new_ones(MonsterKind::Skeleton, Hard, 0, &SLOTS);
    near(&skeletons, &[1.0, 0.0185, 0.016, 0.0146, 0.0131]);
    let drowned = new_ones(
        MonsterKind::Drowned,
        Hard,
        0,
        &["mainhand", "offhand", "head"],
    );
    near(&drowned, &[0.038, 0.0345, 0.0]);
    let creepers = new_ones(MonsterKind::Creeper, Hard, 0, &["mainhand", "head"]);
    assert_eq!(creepers, [0.0, 0.0]);
}

#[test]
fn armor_helps_against_blows_and_not_against_falls() {
    let blow = Source::Creature(Striker::player(99, [8.5, 65.0, 6.5]));
    for (slot, item, source, left) in [
        ("chest", "minecraft:iron_chestplate", blow, 16.96),
        (
            "chest",
            "minecraft:iron_chestplate",
            Source::World(Hazard::Fall),
            16.0,
        ),
        // In the hand it protects from nothing.
        ("mainhand", "minecraft:iron_chestplate", blow, 16.064),
    ] {
        let (mut game, dir, id) = with(slot, item);
        game.hurt_monster(id, 4.0, source);
        let health = game.monsters[&id].health;
        assert!((health - left).abs() < 0.001, "{health} instead of {left}");
        end(game, dir);
    }
}

#[test]
fn a_sword_makes_blows_harder() {
    let (mut game, dir, id) = with("mainhand", "minecraft:iron_sword");
    let mob = game.monsters.get_mut(&id).expect("a zombie");
    let weapon = mob.gear.adds(Attribute::AttackDamage, &game.items);
    let prey = crate::server::game::mobs::Foe::Player(1);
    assert_eq!(mob.strikes(prey, Difficulty::Normal, weapon).4, 8.0);
    assert_eq!(mob.strikes(prey, Difficulty::Easy, weapon).4, 5.0);
    assert_eq!(mob.strikes(prey, Difficulty::Hard, weapon).4, 12.0);
    end(game, dir);
}

#[test]
fn a_helmet_wears_in_the_sun_until_it_breaks() {
    let (mut game, dir, id) = with("head", HELMET);
    let _told = add_player(&mut game, 1, [8.5, 65.0, 4.5]);
    let mut times = 0;
    while game.is_shaded_by_hat(id) {
        times += 1;
        assert!(times < 1_000, "it never breaks");
    }
    // One point in two times.
    assert!((80..150).contains(&times), "{times}");
    let mob = &game.monsters[&id];
    assert!(mob.gear.hat_changed && mob.gear.entries().is_empty());
    let left = Gear::of(MonsterKind::Zombie, &mob.other, &game.items);
    assert!(left.entries().is_empty(), "it is gone in the file as well");
    end(game, dir);
}

#[test]
fn what_does_not_wear_out_keeps_the_sun_off_for_ever() {
    let (mut game, dir, id) = with("head", HELMET);
    game.items = ItemTable::from_pairs(&[(HELMET, 1)]);
    assert!((0..1_000).all(|_| game.is_shaded_by_hat(id)));
    end(game, dir);
}

#[test]
fn a_twelfth_falls_when_a_player_kills_and_nothing_otherwise() {
    const DEATHS: usize = 4_000;
    let (mut game, dir, id) = with("head", HELMET);
    let mut gear = game.monsters[&id].gear.clone();
    let left = |game: &mut Game, gear: &Gear, by_player| -> usize {
        let all = (0..DEATHS).map(|_| game.drops_of_gear(gear, by_player).len());
        all.sum()
    };
    let some = left(&mut game, &gear, true);
    assert!((280..400).contains(&some), "{some}");
    assert_eq!(left(&mut game, &gear, false), 0);
    gear.worn[0].chance = 2.0;
    assert_eq!(left(&mut game, &gear, false), DEATHS);
    let whole = game.drops_of_gear(&gear, false);
    assert_eq!(whole[0].components().damage(), None);
    end(game, dir);
}

#[test]
fn dropped_things_are_mostly_worn_out() {
    const USES: u32 = 384;
    let mut random = RandomSource::from_world_seed(5);
    let mut left: Vec<u32> = (0..10_000).map(|_| left_of(USES, &mut random)).collect();
    left.sort_unstable();
    // Half of 200 bows of the official server had 74 uses or fewer left.
    assert!((60..85).contains(&left[5_000]), "{}", left[5_000]);
    assert!(left[9_999] < USES && left[0] == 0);
    assert_eq!(left_of(0, &mut random), 0);
}
