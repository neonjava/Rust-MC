//! End-to-end loopback tests for bows, arrows and shields.
//!
//! Why: a shot needs the whole way from the button to what others see, and an
//! arrow in the ground has to outlive a restart.

use super::monsters::{ARROW_TYPE, PLAYER_TYPE, send_attack, send_command, start_monster_server};
use super::*;

/// `Player Action` when the use button is let go.
const RELEASE_USE: u8 = 6;
/// Longer than any draw that the test needs; other machines are slower.
const DRAW: Duration = Duration::from_millis(600);

fn press_use(client: &mut Client, sequence: u32, pitch: f32) {
    let mut body = vec![0];
    put_varint(sequence, &mut body);
    body.extend(0.0_f32.to_be_bytes());
    body.extend(pitch.to_be_bytes());
    client.send(play::serverbound::USE_ITEM, &body);
}

fn release_use(client: &mut Client) {
    let mut body = vec![RELEASE_USE];
    body.extend([0; 10]);
    client.send(play::serverbound::PLAYER_ACTION, &body);
}

fn has(packets: &[Packet], id: u32) -> bool {
    packets.iter().any(|packet| packet.id == id)
}

/// Whether `packets` say that `arrow` is stuck.
fn is_stuck(packets: &[Packet], arrow: i32) -> bool {
    let mut stuck = Vec::new();
    put_varint(arrow as u32, &mut stuck);
    stuck.extend([8, 0, 0, 10, 8, 1, 0xff]);
    packets
        .iter()
        .any(|p| p.id == play::clientbound::SET_ENTITY_DATA && p.body == stuck)
}

#[test]
fn an_arrow_sticks_outlives_a_restart_and_is_picked_up() {
    let dir = temp_dir();
    std::fs::create_dir_all(&dir).expect("dir");
    let base_y = crate::server::world::flat::SURFACE_Y;
    let server = start_monster_server(&dir, base_y);
    let mut hunter = join_playing(server.address, "Hunter");
    receive_until(&mut hunter, play::clientbound::CHUNK_BATCH_FINISHED);
    send_command(&mut hunter, "difficulty peaceful");
    send_command(&mut hunter, "give @s bow 1");
    collect_until(&mut hunter, Duration::from_millis(150), |seen| {
        has(seen, play::clientbound::CONTAINER_SET_SLOT)
    });

    // Without an arrow nothing happens, however long the button is held.
    press_use(&mut hunter, 1, 30.0);
    let pkts = collect_for(&mut hunter, DRAW);
    assert!(!has(&pkts, play::clientbound::SET_ENTITY_DATA));
    release_use(&mut hunter);
    send_command(&mut hunter, "give @s arrow 2");
    let pkts = collect_until(&mut hunter, Duration::from_millis(150), |seen| {
        has(seen, play::clientbound::CONTAINER_SET_SLOT)
    });
    assert!(added_entities(&pkts, ARROW_TYPE).is_empty());

    press_use(&mut hunter, 2, 30.0);
    collect_for(&mut hunter, DRAW);
    release_use(&mut hunter);
    let pkts = collect_until(&mut hunter, Duration::from_millis(100), |seen| {
        let arrows = added_entities(seen, ARROW_TYPE);
        arrows.iter().any(|arrow| is_stuck(seen, *arrow))
    });
    assert_eq!(added_entities(&pkts, ARROW_TYPE).len(), 1);
    assert!(has(&pkts, play::clientbound::CONTAINER_SET_SLOT));

    drop(hunter);
    drop(server);
    let server = start_monster_server(&dir, base_y);
    let mut hunter = join_playing(server.address, "Hunter");
    let pkts = collect_until(&mut hunter, Duration::from_millis(100), |seen| {
        !added_entities(seen, ARROW_TYPE).is_empty()
    });
    let arrow = added_entities(&pkts, ARROW_TYPE)[0];
    assert!(is_stuck(&pkts, arrow), "it comes back as it was");

    let from = [0.5, f64::from(base_y), 0.5];
    walk_to(&mut hunter, from, [0.5, from[1], 3.0]);
    let pkts = collect_until(&mut hunter, Duration::from_millis(100), |seen| {
        has(seen, play::clientbound::TAKE_ITEM_ENTITY)
    });
    assert!(has(&pkts, play::clientbound::TAKE_ITEM_ENTITY));

    drop(hunter);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_raised_shield_stops_a_sword() {
    let dir = temp_dir();
    std::fs::create_dir_all(&dir).expect("dir");
    let server = start_monster_server(&dir, crate::server::world::flat::SURFACE_Y);
    let mut hunter = join_playing(server.address, "Hunter");
    receive_until(&mut hunter, play::clientbound::CHUNK_BATCH_FINISHED);
    let mut rival = join_playing(server.address, "Rival");
    receive_until(&mut rival, play::clientbound::CHUNK_BATCH_FINISHED);
    let pkts = collect_until(&mut hunter, Duration::from_millis(100), |seen| {
        !added_entities(seen, PLAYER_TYPE).is_empty()
    });
    let target = added_entities(&pkts, PLAYER_TYPE)[0];
    send_command(&mut hunter, "difficulty peaceful");
    send_command(&mut hunter, "give @s diamond_sword 1");
    send_command(&mut hunter, "give Rival shield 1");
    collect_until(&mut rival, Duration::from_millis(150), |seen| {
        has(seen, play::clientbound::CONTAINER_SET_SLOT)
    });

    press_use(&mut rival, 1, 0.0);
    collect_for(&mut rival, DRAW);
    send_attack(&mut hunter, target);
    // The shield wears, and the rival is not hurt.
    let pkts = collect_until(&mut rival, Duration::from_millis(200), |seen| {
        has(seen, play::clientbound::CONTAINER_SET_SLOT)
    });
    assert!(has(&pkts, play::clientbound::CONTAINER_SET_SLOT));
    assert!(!has(&pkts, play::clientbound::DAMAGE_EVENT));

    release_use(&mut rival);
    collect_for(&mut rival, Duration::from_millis(150));
    send_attack(&mut hunter, target);
    let pkts = collect_until(&mut rival, Duration::from_millis(100), |seen| {
        has(seen, play::clientbound::DAMAGE_EVENT)
    });
    assert!(has(&pkts, play::clientbound::DAMAGE_EVENT));

    drop(rival);
    drop(hunter);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
