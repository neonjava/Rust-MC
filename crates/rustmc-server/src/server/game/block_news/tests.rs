//! Tests for how changed blocks are sent.
//!
//! Why: a wrong number in these packets shows players blocks where there are none.

use std::sync::mpsc::Receiver;

use super::*;
use crate::java_wire::read_varint;
use crate::server::game::falling::tests::{add_player, test_game};

const SOMEBODY: ConnectionId = 1;

/// Reads a VarLong from the start of `bytes` and returns it with the rest.
fn read_varlong(bytes: &[u8]) -> (u64, &[u8]) {
    let last = bytes.iter().position(|byte| byte & 0x80 == 0);
    let (number, rest) = bytes.split_at(last.expect("an end") + 1);
    let add = |value, byte: &u8| value << 7 | u64::from(byte & 0x7f);
    (number.iter().rev().fold(0, add), rest)
}

/// The packets about blocks that somebody got: the id and the body.
fn told(told: &Receiver<Outgoing>) -> Vec<(u32, Vec<u8>)> {
    let packets = told.try_iter().filter_map(|packet| match packet {
        Outgoing::Shared(packet) => Some((packet.id, packet.body.clone())),
        _ => None,
    });
    let of_blocks = [
        clientbound::BLOCK_UPDATE,
        clientbound::SECTION_BLOCKS_UPDATE,
    ];
    packets.filter(|(id, _)| of_blocks.contains(id)).collect()
}

#[test]
fn a_tick_of_changes_is_one_packet_for_each_section() {
    // Chunks are sent from the middle outwards, so none around the player may be missing.
    let around: Vec<_> = (-1..=1).flat_map(|x| [(x, -1), (x, 0), (x, 1)]).collect();
    let (mut game, dir) = test_game(&around);
    let news = add_player(&mut game, SOMEBODY, [2.5, 100.0, 1.5]);
    let view = &mut game.players.get_mut(&SOMEBODY).expect("somebody").view;
    while view.next_batch(&mut game.store).is_some() {
        view.batch_received(100.0);
    }
    let stone = game
        .source
        .tables
        .state("minecraft:stone")
        .expect("stone")
        .id;
    let dirt = game.source.tables.state("minecraft:dirt").expect("dirt").id;
    let air = game.source.tables.air_state();

    // Twice in a tick, alone in its section.
    game.set_block((3, 100, 5), dirt);
    game.set_block((3, 100, 5), stone);
    // Two in a section with negative coordinates.
    game.set_block((-1, -60, 15), dirt);
    game.set_block((-16, -49, 0), stone);
    assert!(
        told(&news).is_empty(),
        "nobody is told before the end of the tick"
    );
    game.tell_changed_blocks();

    let packets = told(&news);
    let [section, alone] = &packets[..] else {
        panic!("not one packet for each section: {packets:?}");
    };
    assert_eq!(section.0, clientbound::SECTION_BLOCKS_UPDATE);
    // Chunk -1, 0 and the section from -64 to -49: 22 bits, 22 bits and 20 bits.
    let place = 0x3f_ffff_u64 << 42 | 0xf_fffc;
    assert_eq!(section.1[..8], place.to_be_bytes());
    let (count, length) = read_varint(&section.1[8..]).unwrap().unwrap();
    assert_eq!(count, 2);
    let mut rest = &section.1[8 + length..];
    let mut blocks = Vec::new();
    while !rest.is_empty() {
        let (value, after) = read_varlong(rest);
        blocks.push((value & 0xfff, (value >> 12) as u32));
        rest = after;
    }
    assert_eq!(blocks, [(0x00f, stone), (0xff4, dirt)]);
    assert_eq!(alone.0, clientbound::BLOCK_UPDATE);
    assert_eq!(alone.1, block_update((3, 100, 5), stone).body);

    game.tell_changed_blocks();
    assert!(told(&news).is_empty(), "everything is told once");
    game.set_block((3, 100, 5), air);
    game.tell_changed_blocks();
    assert_eq!(told(&news).len(), 1);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
