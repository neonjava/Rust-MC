//! Commands about players who are away, in online mode: the account is looked
//! up first, and nothing changes unless it was found.
//!
//! Why: banning or promoting the wrong account cannot be made good.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;

use super::super::animals::AnimalKind;
use super::super::appearance::PlayerEntityData;
use super::super::falling::tests::{add_player, test_game};
use super::super::{Event, Game, Sender};
use crate::java_packets::play::serverbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::net::identity::GameProfile;
use crate::net::session_server::{SessionVerifier, VerifyError};
use crate::server::config::ServerConfig;
use crate::server::profiles::Profiles;

const AWAY: [u8; 16] = [9; 16];

/// Knows one account, `Away`; asking for `Broken` fails.
struct OneAccount;

impl SessionVerifier for OneAccount {
    fn has_joined(&self, _: &str, _: &str) -> Result<Option<GameProfile>, VerifyError> {
        Ok(None)
    }

    fn account_named(&self, name: &str) -> Result<Option<GameProfile>, VerifyError> {
        if name == "Broken" {
            return Err(VerifyError::Unavailable("no route".to_owned()));
        }
        Ok(name.eq_ignore_ascii_case("away").then(|| GameProfile {
            uuid: AWAY,
            name: "Away".to_owned(),
            properties: Vec::new(),
        }))
    }
}

fn online_game() -> (Game, Receiver<Event>, std::path::PathBuf) {
    let (mut game, dir) = test_game(&[]);
    game.config = Arc::new(ServerConfig {
        online_mode: true,
        ..(*game.config).clone()
    });
    let (events, answers) = sync_channel(4);
    game.profiles = Profiles::spawn(Arc::new(OneAccount), events).expect("lookup thread");
    (game, answers, dir)
}

/// Runs a console command that has to wait for one lookup.
fn run_after_lookup(game: &mut Game, answers: &Receiver<Event>, line: &str) {
    game.run_command(Sender::Console, line);
    let answer = answers
        .recv_timeout(Duration::from_secs(10))
        .expect("the name is looked up");
    game.handle(answer);
}

#[test]
fn players_who_are_away_get_their_real_account() {
    let (mut game, answers, dir) = online_game();
    run_after_lookup(&mut game, &answers, "ban aWAY spam");
    // The answer is remembered: these need no second lookup.
    game.run_command(Sender::Console, "whitelist add away");
    game.run_command(Sender::Console, "op away");
    assert!(answers.try_recv().is_err());
    game.access.read(|access| {
        assert_eq!(access.banned_uuid("Away"), Some(AWAY));
        assert_eq!(access.whitelisted_uuid("Away"), Some(AWAY));
    });
    assert_eq!(game.ops.uuid_of("Away"), Some(AWAY));

    // What is on a list is found there, without a lookup.
    game.profiles = Profiles::unanswered();
    game.run_command(Sender::Console, "pardon away");
    game.run_command(Sender::Console, "whitelist remove away");
    game.run_command(Sender::Console, "deop away");
    game.access.read(|access| {
        assert_eq!(access.banned_uuid("Away"), None);
        assert_eq!(access.whitelisted_uuid("Away"), None);
    });
    assert_eq!(game.ops.uuid_of("Away"), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unknown_players_and_failed_lookups_change_nothing() {
    let (mut game, answers, dir) = online_game();
    for name in ["Nobody", "Broken"] {
        for command in ["ban", "whitelist add", "op"] {
            run_after_lookup(&mut game, &answers, &format!("{command} {name}"));
        }
        game.access.read(|access| {
            assert_eq!(access.banned_uuid(name), None);
            assert_eq!(access.whitelisted_uuid(name), None);
        });
        assert_eq!(game.ops.uuid_of(name), None);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The sender can lose permission, or leave, while Mojang is asked.
#[test]
fn permission_is_checked_again_when_the_answer_arrives() {
    let (mut game, answers, dir) = online_game();
    game.run_command(Sender::Console, "ban Away");
    let Ok(Event::ProfileLookedUp(mut answer)) = answers.recv_timeout(Duration::from_secs(10))
    else {
        panic!("the name is looked up");
    };
    answer.request.sender = Sender::Player(77);
    game.handle(Event::ProfileLookedUp(answer));
    assert_eq!(game.access.read(|access| access.banned_uuid("Away")), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn summoned_mobs_look_south_with_their_heads_too() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    game.animal_types.set(AnimalKind::Fox, 1);
    for _ in 0..8 {
        game.run_command(Sender::Console, "summon fox 8 100 8");
    }
    assert_eq!(game.animals.len(), 8);
    for fox in game.animals.values() {
        assert_eq!((fox.yaw, fox.mind.look.head), (0.0, 0.0));
    }
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
}

/// As on the official server: it pops up for one tick, and nobody can take it.
#[test]
fn given_items_are_shown_for_a_tick() {
    let (mut game, dir) = test_game(&[]);
    let (id, at) = (1, [0.5, 64.0, 0.5]);
    let _told = add_player(&mut game, id, at);
    // The test has no list of items to look them up in.
    game.give_to(id, "minecraft:stone", 65, 64);
    let [x, y, z] = at;
    let shown: Vec<_> = game.drops.values().map(|drop| &drop.item).collect();
    assert_eq!(shown.len(), 2, "one for each stack");
    for item in shown {
        assert_eq!(
            (item.stack.item(), item.stack.count()),
            ("minecraft:stone", 1)
        );
        assert!((item.position[1] - y - 1.32).abs() < 1e-6);
        assert_eq!([item.position[0], item.position[2]], [x, z]);
    }
    let held = |game: &Game| {
        let slots = game.players[&id].slots();
        slots
            .iter()
            .flatten()
            .map(|stack| u32::from(stack.count()))
            .sum::<u32>()
    };
    assert_eq!(held(&game), 65);
    game.tick_drops();
    assert!(game.drops.is_empty());
    assert_eq!(held(&game), 65);
    std::fs::remove_dir_all(dir).expect("clean up");
}

#[test]
fn others_do_not_see_spectators() {
    let (mut game, dir) = test_game(&[]);
    let (id, at) = (1, [0.5, 64.0, 0.5]);
    let _told = add_player(&mut game, id, at);
    let looks = |game: &Game| PlayerEntityData::of(&game.players[&id]);
    let before = looks(&game);
    game.run_command(Sender::Console, "gamemode spectator @a");
    let hidden = looks(&game)
        .changes_from(&before, 1, |_| None)
        .expect("a change");
    assert_eq!(hidden.body, [1, 0, 0, 0x20, 0xff]);
    game.run_command(Sender::Console, "gamemode survival @a");
    assert!(looks(&game).changes_from(&before, 1, |_| None).is_none());
    std::fs::remove_dir_all(dir).expect("clean up");
}

#[test]
fn what_does_not_fit_is_dropped_except_in_creative() {
    let (mut game, dir) = test_game(&[]);
    let _told = add_player(&mut game, 1, [0.5, 64.0, 0.5]);
    // 36 stacks fit.
    game.give_to(1, "minecraft:stone", 2_368, 64);
    game.tick_drops();
    let lying = |game: &Game| -> Vec<u16> {
        game.drops
            .values()
            .map(|drop| drop.item.stack.count())
            .collect()
    };
    assert_eq!(lying(&game), [64]);
    game.drops.clear();
    game.run_command(Sender::Console, "gamemode creative @a");
    game.give_to(1, "minecraft:stone", 64, 64);
    assert_eq!(lying(&game), [1], "only the one that is shown");
    game.tick_drops();
    assert!(game.drops.is_empty());
    std::fs::remove_dir_all(dir).expect("clean up");
}

#[test]
fn a_confirmed_teleport_tells_where_they_look() {
    let (mut game, dir) = test_game(&[]);
    let _told = add_player(&mut game, 1, [0.5, 64.0, 0.5]);
    game.run_command(Sender::Console, "tp Player1 3 64 3");
    let expected = game.players[&1].awaiting_teleport.expect("a teleport");
    let confirm = |teleport: u32, yaw: f32| {
        let mut body = Vec::new();
        put_varint(teleport, &mut body);
        body.extend(
            [3.5f64, 64.0, 3.5]
                .iter()
                .flat_map(|part| part.to_be_bytes()),
        );
        body.extend([yaw, 10.0].iter().flat_map(|part| part.to_be_bytes()));
        let packet = Packet {
            id: serverbound::ACCEPT_TELEPORTATION,
            body,
        };
        Event::Packet { id: 1, packet }
    };
    game.handle(confirm(expected + 1, 20.0));
    assert_eq!(game.players[&1].yaw, 0.0, "another teleport");
    game.handle(confirm(expected, 90.0));
    let player = &game.players[&1];
    assert_eq!((player.yaw, player.pitch), (90.0, 10.0));
    std::fs::remove_dir_all(dir).expect("clean up");
}
