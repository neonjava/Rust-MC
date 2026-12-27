//! Jumps, splashes and slides as others are told of them.
//!
//! Sources: docs/provenance/movement-checks.md.

use super::*;
use crate::java_packets::play::clientbound;
use crate::server::connection::Outgoing;
use crate::server::game::falling::tests::{add_player, test_game};
use crate::server::game::fluids::tests::fill_floor;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

const JUMPER: ConnectionId = 1;
const WATCHER: ConnectionId = 2;
const START: [f64; 3] = [4.5, 64.0, 4.5];

fn meadow() -> (Game, PathBuf, [Receiver<Outgoing>; 2]) {
    let (mut game, dir) = test_game(&[(0, 0)]);
    fill_floor(&mut game, 63, 0..16, 0..16);
    let told = [(JUMPER, START), (WATCHER, [4.5, 64.0, 9.5])]
        .map(|(id, at)| add_player(&mut game, id, at));
    let jumper = game.players[&JUMPER].entity_id;
    let watcher = game.players.get_mut(&WATCHER).expect("watcher");
    watcher.seen.insert(jumper);
    (game, dir, told)
}

fn count(told: &Receiver<Outgoing>, id: u32) -> usize {
    let is = |out: &Outgoing| match out {
        Outgoing::Packet(packet) => packet.id == id,
        Outgoing::Shared(packet) => packet.id == id,
        _ => false,
    };
    told.try_iter().filter(is).count()
}

/// Moves the jumper to a height as their client would.
fn goes(game: &mut Game, y: f64, on_ground: bool) {
    let jumper = game.players.get_mut(&JUMPER).expect("jumper");
    let (from, stood) = (jumper.position, jumper.on_ground);
    (jumper.position[1], jumper.on_ground) = (y, on_ground);
    game.sway_of_player(JUMPER, from, stood);
}

#[test]
fn others_are_told_of_a_jump_and_not_of_a_fall() {
    let (mut game, dir, told) = meadow();
    goes(&mut game, 64.42, false);
    let speed = game.players[&JUMPER].sway.velocity;
    assert_eq!(speed, [0.0, 0.42, 0.0]);
    let motion = clientbound::SET_ENTITY_MOTION;
    assert_eq!(told.each_ref().map(|told| count(told, motion)), [0, 1]);
    // On in the air, down, and over an edge.
    for (y, on_ground) in [(64.75, false), (64.0, true), (63.9, false)] {
        goes(&mut game, y, on_ground);
    }
    assert_eq!(count(&told[1], motion), 0);

    let jumper = game.players.get_mut(&JUMPER).expect("jumper");
    (jumper.sprinting, jumper.on_ground, jumper.yaw) = (true, true, 0.0);
    jumper.sway = Sway::default();
    goes(&mut game, 65.0, false);
    assert_eq!(game.players[&JUMPER].sway.velocity, [0.0, 0.42, LEAP]);
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
}

#[test]
fn the_server_counts_how_fast_somebody_falls_into_water() {
    // How far they fell, for how many ticks, and how loud their splash is.
    for (ticks, loud) in [(5, 0.0753), (13, 0.1811), (14, 0.1931), (25, 0.3109)] {
        let (mut game, dir, _told) = meadow();
        for tick in 0..ticks {
            let jumper = game.players.get_mut(&JUMPER).expect("jumper");
            // Slower than they should, which does not matter.
            jumper.position[1] = 90.0 - 0.05 * f64::from(tick);
            jumper.on_ground = false;
            game.tick_sways();
        }
        let speed = game.players[&JUMPER].sway.velocity;
        let volume = strength(speed) * SPLASH;
        assert!((volume - loud).abs() < 1.0e-4, "{volume} after {ticks}");
        drop(game);
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}

#[test]
fn standing_players_have_the_speed_of_one_tick_of_falling() {
    let (mut game, dir, _told) = meadow();
    for _ in 0..3 {
        game.tick_sways();
    }
    let speed = game.players[&JUMPER].sway.velocity[1];
    assert!((speed + 0.0784).abs() < 1.0e-6, "{speed}");
    drop(game);
    std::fs::remove_dir_all(dir).expect("clean up");
}
