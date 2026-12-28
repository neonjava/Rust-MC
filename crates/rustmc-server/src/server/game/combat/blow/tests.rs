//! Checks the blows of players against those recorded on the official server.

use std::sync::mpsc::Receiver;

use super::super::Told;
use super::*;
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::{put_varint, read_varint};
use crate::net::framing::Packet;
use crate::server::connection::Outgoing;
use crate::server::game::animals::{Animal, AnimalKind};
use crate::server::game::digging::ActiveDig;
use crate::server::game::dying::Beast;
use crate::server::game::falling::tests::{add_player, test_game};
use crate::server::game::fluids::tests::fill_floor;
use crate::server::game::mobs::Pass;
use crate::server::game::monsters::{Monster, MonsterKind};
use crate::server::items::ItemTable;
use crate::world::inventory::HEAD_SLOT;

const HAND: f64 = 4.0;
const SWORD: f64 = 1.6;
const WOODEN_AXE: f64 = 0.8;

#[test]
fn a_blow_right_after_another_is_weak() {
    let part = |ticks, speed| share(charge(ticks, speed));
    // Half a tick of 12.5 has passed.
    assert!((part(0, SWORD) - 0.2013).abs() < 1e-3);
    assert!((part(5, SWORD) - 0.3549).abs() < 1e-3);
    assert!((part(10, WOODEN_AXE) - 0.3411).abs() < 1e-3);
    assert!((part(12, SWORD) - 1.0).abs() < 1e-6);
    assert!((part(100, HAND) - 1.0).abs() < 1e-6);
}

#[test]
fn weapons_are_ready_after_their_own_time() {
    let ready = |speed| (0..60).find(|ticks| charge(*ticks, speed) > STRONG);
    assert_eq!(ready(HAND), Some(5));
    assert_eq!(ready(SWORD), Some(11));
    assert_eq!(ready(WOODEN_AXE), Some(23));
}

#[test]
fn a_look_along_z_is_yaw_zero() {
    for (yaw, way) in [(0.0, [0.0, 1.0]), (90.0, [-1.0, 0.0]), (180.0, [0.0, -1.0])] {
        let [x, z] = ahead(yaw);
        assert!(
            (x - way[0]).abs() < 1e-6 && (z - way[1]).abs() < 1e-6,
            "{yaw}"
        );
    }
}

/// What a player with `item` would do who last struck long ago.
fn ready(item: &str, change: impl Fn(&mut Player)) -> Swing {
    let (mut game, dir) = test_game(&[(0, 0)]);
    let _told = add_player(&mut game, 1, [8.5, 70.0, 8.5]);
    let player = game.players.get_mut(&1).expect("player");
    let slot = player.inventory.held_slot();
    let stack = ItemStack::try_new(item, 1, 1).expect("stack");
    player.inventory.set_slot(slot, Some(stack)).expect("slot");
    change(player);
    let swing = player.swing(100, true);
    let _ = std::fs::remove_dir_all(dir);
    swing
}

#[test]
fn a_sword_sweeps_when_nothing_else_happens() {
    let sword = "minecraft:iron_sword";
    assert!(ready(sword, |_| {}).sweeps);
    assert!(!ready("minecraft:iron_axe", |_| {}).sweeps);
    assert!(!ready(sword, |player| player.on_ground = false).sweeps);
    assert!(!ready(sword, |player| player.struck_at = 98).sweeps);
    let runs = ready(sword, |player| player.sprinting = true);
    assert!(runs.rams && !runs.sweeps && !runs.is_critical);
}

const GROUND: i32 = 69;
const FEET: f64 = GROUND as f64 + 1.0;
const STRIKER: ConnectionId = 1;
const STRUCK: ConnectionId = 2;
const BESIDE: ConnectionId = 3;

/// A flat place, a player who looks along z, one two blocks in front of them, and another
/// one beside that, with what each of them is told.
fn fight() -> (Game, std::path::PathBuf, [Receiver<Outgoing>; 3]) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, GROUND, 0..16, 0..16);
    let told = [
        (STRIKER, [8.5, FEET, 6.5]),
        (STRUCK, [8.5, FEET, 8.5]),
        (BESIDE, [9.5, FEET, 8.5]),
    ]
    .map(|(id, at)| add_player(&mut game, id, at));
    game.tick = 100;
    (game, dir, told)
}

/// The packets with `id` that somebody got.
fn bodies(told: &Receiver<Outgoing>, id: u32) -> Vec<Vec<u8>> {
    let packets = std::iter::from_fn(|| told.try_recv().ok());
    let of = |packet: &Packet| (packet.id == id).then(|| packet.body.clone());
    let bodies = packets.filter_map(|packet| match packet {
        Outgoing::Packet(packet) => of(&packet),
        Outgoing::Shared(packet) => of(&packet),
        _ => None,
    });
    bodies.collect()
}

fn hold(game: &mut Game, id: ConnectionId, item: &str) {
    let player = game.players.get_mut(&id).expect("player");
    let slot = player.inventory.held_slot();
    let stack = ItemStack::try_new(item, 1, 1).expect("stack");
    player.inventory.set_slot(slot, Some(stack)).expect("slot");
}

fn strike(game: &mut Game, id: ConnectionId, target: ConnectionId) {
    let mut body = Vec::new();
    put_varint(game.players[&target].entity_id as u32, &mut body);
    game.attack_entity(id, &body).expect("a blow");
}

fn health(game: &Game, id: ConnectionId) -> f32 {
    game.players[&id].health.health
}

#[test]
fn a_sword_hurts_and_pushes_who_stands_beside() {
    let (mut game, dir, _told) = fight();
    hold(&mut game, STRIKER, "minecraft:iron_sword");
    strike(&mut game, STRIKER, STRUCK);
    assert_eq!(health(&game, BESIDE), 20.0 - SWEEP_DAMAGE);
    assert!(health(&game, STRUCK) < 20.0);
    assert_eq!(health(&game, STRIKER), 20.0);
    // The next blow comes too early to sweep.
    game.players.get_mut(&BESIDE).expect("player").hurt_ticks = 0;
    game.tick += 1;
    strike(&mut game, STRIKER, STRUCK);
    assert_eq!(health(&game, BESIDE), 20.0 - SWEEP_DAMAGE);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_player_who_is_struck_flies_at_once_and_one_a_mob_struck_a_tick_later() {
    let (mut game, dir, told) = fight();
    let is_told = |game: &Game| {
        let id = game.players[&STRUCK].entity_id;
        let motions = bodies(&told[1], clientbound::SET_ENTITY_MOTION);
        let who = |body: &Vec<u8>| read_varint(body).ok().flatten().map(|(who, _)| who);
        motions.iter().any(|body| who(body) == Some(id as u32))
    };
    strike(&mut game, STRIKER, STRUCK);
    assert!(is_told(&game));
    game.players.get_mut(&STRUCK).expect("player").hurt_ticks = 0;
    game.tell_pushes(Told::Next);
    let _ = is_told(&game);
    let mob = Striker::mob(77, [8.5, FEET, 7.5]);
    let who = Beast {
        kind: "minecraft:zombie",
        uuid: [0; 16],
    };
    let cause = Cause::By(How::Blow, Who::Mob(who));
    assert!(game.damage_player_from_entity(STRUCK, 1.0, mob, Push::ByMob, cause));
    assert!(!is_told(&game));
    game.tell_pushes(Told::Next);
    assert!(is_told(&game));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_blow_reaches_nobody_far_away_or_dead() {
    let (mut game, dir, _told) = fight();
    game.players.get_mut(&STRUCK).expect("player").position[2] = 13.0;
    strike(&mut game, STRIKER, STRUCK);
    assert_eq!(health(&game, STRUCK), 20.0);
    game.players.get_mut(&STRIKER).expect("player").health.dead = true;
    strike(&mut game, STRIKER, BESIDE);
    assert_eq!(health(&game, BESIDE), 20.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dead_player_lies_there_for_a_second() {
    let (mut game, dir, told) = fight();
    let id = game.players[&STRUCK].entity_id;
    game.players
        .get_mut(&STRIKER)
        .expect("player")
        .seen
        .insert(id);
    game.players.get_mut(&STRUCK).expect("player").health.health = 0.5;
    strike(&mut game, STRIKER, STRUCK);
    assert!(game.players[&STRUCK].health.dead);
    let events = |told| bodies(told, clientbound::ENTITY_EVENT);
    let last = |events: Vec<Vec<u8>>| events.last().and_then(|body| body.last().copied());
    assert_eq!(last(events(&told[0])), Some(3));
    game.tick += 19;
    game.bury_players();
    assert!(events(&told[0]).is_empty() && game.players[&STRIKER].seen.contains(&id));
    game.tick += 1;
    game.bury_players();
    assert_eq!(last(events(&told[0])), Some(60));
    assert!(!game.players[&STRIKER].seen.contains(&id));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn armour_wears_by_a_quarter_of_the_blow() {
    let (mut game, dir, _told) = fight();
    game.items = ItemTable::from_reports(&[(
        "iron_helmet",
        r#"{"components":{"minecraft:max_stack_size":1,"minecraft:max_damage":165,
            "minecraft:equippable":{"slot":"head"}}}"#,
    )]);
    let mut wears = |damage: f32| {
        let player = game.players.get_mut(&STRUCK).expect("player");
        let helmet = ItemStack::try_new("minecraft:iron_helmet", 1, 1).expect("stack");
        let slots = &mut player.inventory;
        slots.set_slot(HEAD_SLOT, Some(helmet)).expect("slot");
        game.wear_armor(STRUCK, damage, None);
        let worn = game.players[&STRUCK].inventory.get_slot(HEAD_SLOT);
        worn.expect("a helmet").components().damage().unwrap_or(0)
    };
    assert_eq!([1.0, 7.9, 8.0, 20.0].map(&mut wears), [1, 1, 2, 5]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_fourth_blow_at_a_block_is_heard() {
    let (mut game, dir, told) = fight();
    let player = game.players.get_mut(&BESIDE).expect("player");
    player.position[0] += 100.0;
    let dig = ActiveDig {
        pos: (8, GROUND, 7),
        face: 1,
        start_tick: game.tick,
        last_stage: None,
        is_on: true,
    };
    for _ in 0..8 {
        game.tick += 1;
        game.show_hit(&dig);
    }
    let events = |told| bodies(told, clientbound::LEVEL_EVENT);
    let heard: Vec<_> = events(&told[1])
        .iter()
        .map(|body| i32::from_be_bytes([body[0], body[1], body[2], body[3]]))
        .collect();
    assert_eq!(heard, [2019, 2019, 2019, 2020, 2019, 2019, 2019, 2020]);
    assert!(events(&told[2]).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nobody_strikes_more_often_than_hands_can() {
    let (mut game, dir, told) = fight();
    let striker = game.players[&STRIKER].entity_id;
    let beside = game.players.get_mut(&BESIDE).expect("player");
    beside.seen.insert(striker);
    for _ in 0..2 {
        for _ in 0..1_000 {
            strike(&mut game, STRIKER, STRUCK);
            game.punch(STRIKER, &[]).expect("a swing");
        }
        // Every other one of those that count is a swing.
        let swings = bodies(&told[2], clientbound::SWING_ANIMATION).len();
        assert_eq!(swings, usize::from(MOST_BLOWS / 2));
        game.tick += 1;
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_flood_in_one_tick_counts_only_up_to_its_limit() {
    let mut counted = (0, 0);
    let count = |counted: &mut (u64, u8), now| {
        (0..1_000)
            .filter(|_| one_more(counted, now, MOST_TOUCHES))
            .count()
    };
    assert_eq!(count(&mut counted, 7), usize::from(MOST_TOUCHES));
    assert!(
        !one_more(&mut counted, 7, MOST_TOUCHES),
        "full in this tick"
    );
    assert_eq!(count(&mut counted, 8), usize::from(MOST_TOUCHES));
}

#[test]
fn a_struck_cow_is_told_as_on_the_official_server() {
    let (mut game, dir, [told, ..]) = fight();
    let cow = 900;
    let at = [8.5, FEET, 7.9];
    game.animal_types.set(AnimalKind::Cow, 1);
    let animal = Animal::new_for_test(AnimalKind::Cow, cow, at, 0, 0, false);
    game.animals.insert(cow, animal);
    let striker = game.players.get_mut(&STRIKER).expect("player");
    striker.view.batch_received(64.0);
    let _ = striker.view.next_batch(&mut game.store);
    game.track_animals(Pass::AfterSteps);
    // It went on by less than a step, which nobody was told of yet.
    let animal = game.animals.get_mut(&cow).expect("a cow");
    animal.position[2] += 0.05;
    while told.try_recv().is_ok() {}

    game.tick += 1;
    let mut body = Vec::new();
    put_varint(cow as u32, &mut body);
    game.attack_entity(STRIKER, &body).expect("a blow");
    game.track_animals(Pass::BeforeSteps);
    game.tell_struck_mobs();
    let packets: Vec<Packet> = std::iter::from_fn(|| told.try_recv().ok())
        .filter_map(|told| match told {
            Outgoing::Packet(packet) => Some(packet),
            Outgoing::Shared(packet) => Some((*packet).clone()),
            _ => None,
        })
        .filter(|packet| {
            read_varint(&packet.body)
                .ok()
                .flatten()
                .is_some_and(|id| id.0 == cow as u32)
        })
        .collect();
    let ids: Vec<u32> = packets.iter().map(|packet| packet.id).collect();
    let motion = clientbound::SET_ENTITY_MOTION;
    let step = clientbound::MOVE_ENTITY_POS;
    let data = clientbound::SET_ENTITY_DATA;
    let after_harm = ids.iter().position(|id| *id == motion).expect("its speed");
    assert_eq!(ids[after_harm..], [motion, step, data, motion]);
    // The step is the one before the blow, a 20th of a block.
    let move_z = &packets[after_harm + 1].body;
    let z = i16::from_be_bytes([move_z[move_z.len() - 2], move_z[move_z.len() - 1]]);
    assert_eq!(z, 205);
    // Nothing is left to tell until its next turn.
    game.track_animals(Pass::BeforeSteps);
    assert!(told.try_recv().is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_blow_that_absorption_takes_begins_no_fight() {
    let (mut game, dir, told) = fight();
    let player = game.players.get_mut(&STRUCK).expect("player");
    let _ = player.health.sync_packet();
    player.health.absorption = 4.0;
    strike(&mut game, STRIKER, STRUCK);
    let ids: Vec<u32> = std::iter::from_fn(|| told[1].try_recv().ok())
        .filter_map(|told| match told {
            Outgoing::Packet(packet) => Some(packet.id),
            Outgoing::Shared(packet) => Some(packet.id),
            _ => None,
        })
        .collect();
    assert!(ids.contains(&clientbound::DAMAGE_EVENT));
    assert!(!ids.contains(&clientbound::PLAYER_COMBAT_ENTER));
    assert!(!ids.contains(&clientbound::SET_HEALTH));
    assert_eq!(game.players[&STRUCK].health.absorption, 3.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_reaches_as_far_as_a_blow() {
    let (mut game, dir, _told) = fight();
    let player = game.players.get_mut(&STRIKER).expect("player");
    let slot = player.inventory.held_slot();
    let lighter = ItemStack::try_new("minecraft:flint_and_steel", 1, 1).expect("stack");
    let placed = player.inventory.set_slot(slot, Some(lighter));
    placed.expect("slot");
    let eye = player.eyes();
    for (away, lights) in [(6.1, false), (5.9, true)] {
        let mut creeper = Monster::new_for_test(MonsterKind::Creeper, 77, [0.0; 3]);
        let half_width = creeper.bounds().0;
        creeper.position = [eye[0], eye[1] - 1.0, eye[2] + away + half_width];
        game.monsters.insert(77, creeper);
        game.use_on_monster(STRIKER, slot, 77);
        let is_lit = game.monsters[&77].is_about_to_explode();
        assert_eq!(is_lit, lights, "{away} blocks away");
    }
    let _ = std::fs::remove_dir_all(dir);
}
