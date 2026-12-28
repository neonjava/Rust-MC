//! Tests for blocks that come down when what holds them is gone.
//!
//! Why: every change to the world goes through here, so a chain has to end
//! and nothing that still stands may be touched.

use std::sync::mpsc::Receiver;

use crate::discovery_java::actions::{PlayerAction, PlayerActionStatus};
use crate::java_packets::play::clientbound;
use crate::net::framing::Packet;
use crate::server::connection::{ConnectionId, Outgoing};
use crate::server::game::falling::tests::{add_player, test_game};
use crate::server::game::harm::EVENT_BLOCK_BREAKS;
use crate::server::join::GameMode;

#[test]
fn a_whole_chain_comes_down_and_the_rest_stays() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    let id = |game: &super::Game, key: &str| game.source.tables.state(key).expect("state").id;
    let stone = id(&game, "minecraft:stone");
    let carpet = id(&game, "minecraft:white_carpet");
    let torch = id(&game, "minecraft:torch");
    let air = game.source.tables.air_state();

    for x in [3, 5] {
        assert!(game.set_block((x, 100, 3), stone));
    }
    // Carpets lie on carpets, so the lowest one holds them all.
    for y in 101..106 {
        assert!(game.set_block((3, y, 3), carpet));
    }
    assert!(game.set_block((5, 101, 3), torch));

    assert!(game.set_block((3, 100, 3), air));
    for y in 100..106 {
        assert_eq!(game.store.block(3, y, 3), Some(air), "height {y}");
    }
    assert_eq!(game.store.block(5, 101, 3), Some(torch));

    // Another block in its place holds it just as well.
    let dirt = id(&game, "minecraft:dirt");
    assert!(game.set_block((5, 100, 3), dirt));
    assert_eq!(game.store.block(5, 101, 3), Some(torch));
    assert!(game.set_block((5, 100, 3), air));
    assert_eq!(game.store.block(5, 101, 3), Some(air));

    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Players decide how long a chain is, so its length must not use up the
/// stack: each banner here hangs on the one before it.
#[test]
fn a_chain_of_thousands_comes_down_without_running_out_of_stack() {
    const LENGTH: i32 = 6400;
    let chunks: Vec<_> = (0..=LENGTH / 16).map(|cx| (cx, 0)).collect();
    let (mut game, dir) = test_game(&chunks);
    let id = |game: &super::Game, key: &str| game.source.tables.state(key).expect("state").id;
    let stone = id(&game, "minecraft:stone");
    let banner = id(&game, "minecraft:white_wall_banner[facing=east]");
    let air = game.source.tables.air_state();

    assert!(game.set_block((0, 100, 3), stone));
    for x in 1..LENGTH {
        assert!(game.set_block((x, 100, 3), banner));
    }
    assert!(game.set_block((0, 100, 3), air));
    for x in 0..LENGTH {
        assert_eq!(game.store.block(x, 100, 3), Some(air), "banner {x}");
    }

    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the World Events that somebody got say of blocks that broke: height and state.
fn seen_breaking(told: &Receiver<Outgoing>) -> Vec<(i32, u32)> {
    let packets = std::iter::from_fn(|| told.try_recv().ok());
    let read = |packet: &Packet| {
        let body: &[u8; 17] = packet.body.as_slice().try_into().expect("a world event");
        let number = |from: usize| i32::from_be_bytes(body[from..from + 4].try_into().unwrap());
        // The height is in the lowest 12 bits of the place.
        (number(0) == EVENT_BLOCK_BREAKS).then(|| (number(8) & 0xfff, number(12) as u32))
    };
    let broken = packets.filter_map(|packet| match packet {
        Outgoing::Packet(packet) if packet.id == clientbound::LEVEL_EVENT => read(&packet),
        Outgoing::Shared(packet) if packet.id == clientbound::LEVEL_EVENT => read(&packet),
        _ => None,
    });
    broken.collect()
}

fn mine(game: &mut super::Game, id: ConnectionId, pos: (i32, i32, i32)) {
    let action = PlayerAction {
        status: PlayerActionStatus::StartedDigging,
        pos,
        face: 1,
        sequence: 1,
    };
    game.handle_dig_action(id, &action);
}

/// As recorded on the official server: the miner's own client shows the block they hit, all
/// see what goes with it, and nobody hears of it from 64 blocks away.
#[test]
fn others_see_blocks_break_and_all_see_what_falls_with_them() {
    let (mut game, dir) = test_game(&[(0, 0), (4, 0)]);
    let told = [[2.5, 100.0, 3.5], [6.5, 100.0, 3.5], [67.5, 100.0, 3.5]];
    let told: Vec<_> = (1..)
        .zip(told)
        .map(|(id, at)| add_player(&mut game, id, at))
        .collect();
    game.players.get_mut(&1).expect("miner").game_mode = GameMode::Creative;
    let id = |game: &super::Game, key: &str| game.source.tables.state(key).expect("state").id;
    let stone = id(&game, "minecraft:stone");
    let dirt = id(&game, "minecraft:dirt");
    let torch = id(&game, "minecraft:torch");
    let lower = id(&game, "minecraft:tall_grass[half=lower]");
    let upper = id(&game, "minecraft:tall_grass[half=upper]");
    let mut show = |blocks: &[(i32, u32)], mined: i32| {
        let blocks: Vec<_> = blocks
            .iter()
            .map(|&(y, state)| {
                let name = game.source.tables.state_name(state).expect("name");
                ((3, y, 3), name.to_owned())
            })
            .collect();
        game.put_together(&blocks);
        mine(&mut game, 1, (3, mined, 3));
        [0, 1, 2].map(|who: usize| seen_breaking(&told[who]))
    };

    let [miner, other, far] = show(&[(100, stone), (101, torch)], 100);
    assert_eq!(miner, [(101, torch)]);
    assert_eq!(other, [(100, stone), (101, torch)]);
    assert!(far.is_empty());

    let plant = [(99, dirt), (100, lower), (101, upper)];
    let [miner, other, _] = show(&plant, 100);
    assert_eq!(miner, [(101, upper)]);
    assert_eq!(other, [(100, lower), (101, upper)]);

    // In Creative the lower half goes first, for it would drop the plant.
    let [miner, other, _] = show(&plant, 101);
    assert_eq!(miner, [(101, upper)]);
    assert_eq!(other, [(101, upper), (100, lower), (101, upper)]);

    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_vine_loses_only_the_side_without_a_wall() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    let id = |game: &super::Game, key: &str| game.source.tables.state(key).expect("state").id;
    let vine = |sides: &str| format!("minecraft:vine[east=false,{sides},up=false,west=false]");
    let both = vine("north=true,south=true");
    let stone = "minecraft:stone".to_owned();
    game.put_together(&[
        ((3, 100, 2), stone.clone()),
        ((3, 100, 4), stone),
        ((3, 100, 3), both),
    ]);
    let air = game.source.tables.air_state();
    assert!(game.set_block((3, 100, 2), air));
    let left = id(&game, &vine("north=false,south=true"));
    assert_eq!(game.store.block(3, 100, 3), Some(left));
    assert!(game.set_block((3, 100, 4), air));
    assert_eq!(game.store.block(3, 100, 3), Some(air));

    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Recorded on the official server for a column of four on sand.
#[test]
fn a_column_breaks_one_block_after_the_other() {
    let (mut game, dir) = test_game(&[(0, 0)]);
    let column = [100, 101, 102, 103];
    let sand = ((3, 99, 3), "minecraft:sand".to_owned());
    let cactus = column.map(|y| ((3, y, 3), "minecraft:cactus[age=0]".to_owned()));
    game.put_together(&[vec![sand], cactus.to_vec()].concat());
    let air = game.source.tables.air_state();
    let left = |game: &super::Game| {
        let stands = |y: &i32| game.store.block(3, *y, 3) != Some(air);
        column.into_iter().filter(stands).collect::<Vec<_>>()
    };

    assert!(game.set_block((3, 99, 3), air));
    assert_eq!(left(&game), column);
    for gone in 1..=column.len() {
        game.tick += 1;
        game.tick_scheduled();
        assert_eq!(left(&game), column[gone..], "tick {gone}");
    }

    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
