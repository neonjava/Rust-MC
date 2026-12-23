//! End-to-end test of beds over real loopback connections with two players: a
//! whole night, from lying down to the morning.
//!
//! Why: sleeping only works together, across entity data, blocks, messages and
//! the clock. The numbers behind it are tested in `game::sleep`.

use super::use_block::{
    decode_block_update, start_switch_server, switch_registry_table, use_block,
};
use super::*;
use crate::server::world::flat::SURFACE_Y;
use crate::storage::world_files::{LevelData, WorldFiles};

/// The start of a night.
const DUSK: u64 = 13_000;
/// `face` of a click on the top of a block.
const TOP: u32 = 1;
/// How long sleeping through a night may take on a busy machine; five seconds
/// on an idle one.
const NIGHT: Duration = Duration::from_secs(20);

/// Where the last teleport among `packets` leads.
fn teleported_to(packets: &[Packet]) -> Option<[f64; 3]> {
    let last = packets
        .iter()
        .rfind(|packet| packet.id == play::clientbound::PLAYER_POSITION)?;
    let (_, n) = read_varint(&last.body).expect("varint").expect("id");
    Some(std::array::from_fn(|axis| {
        let at = n + axis * 8;
        f64::from_be_bytes(last.body[at..at + 8].try_into().expect("coordinate"))
    }))
}

fn is_told(packets: &[Packet], key: &str) -> bool {
    packets.iter().any(|packet| {
        packet.id == play::clientbound::SYSTEM_CHAT
            && packet
                .body
                .windows(key.len())
                .any(|part| part == key.as_bytes())
    })
}

/// Everything `client` receives until `complete` says that it is enough.
fn collect_while_waiting(client: &mut Client, complete: impl Fn(&[Packet]) -> bool) -> Vec<Packet> {
    let mut packets = Vec::new();
    let limit = std::time::Instant::now() + NIGHT.mul_f64(time_scale());
    while !complete(&packets) {
        assert!(std::time::Instant::now() < limit, "nothing came in time");
        let packet = client.receive();
        answer_like_a_client(client, &packet);
        packets.push(packet);
    }
    packets
}

/// Everything `client` receives until it is told `key`.
fn until_told(client: &mut Client, key: &str) -> Vec<Packet> {
    collect_while_waiting(client, |packets| is_told(packets, key))
}

/// Whether entity data puts `entity` to sleep in the bed at `head`.
fn shows_asleep(packets: &[Packet], entity: u8, (x, y, z): (i32, i32, i32)) -> bool {
    let mut expected = vec![entity, 6, 20, 2, 14, 11, 1];
    expected.extend(crate::java_wire::pack_block_position(x, y, z).to_be_bytes());
    expected.push(0xff);
    packets
        .iter()
        .any(|p| p.id == play::clientbound::SET_ENTITY_DATA && p.body == expected)
}

#[test]
fn two_players_sleep_through_the_night() {
    let dir = TempDir(temp_dir());
    let world = dir.0.join("world");
    let night = LevelData {
        seed: 1,
        world_age: 0,
        day_time: DUSK,
        spawn: None,
    };
    WorldFiles::new(&world).save_level(&night).expect("level");
    let (_, ids) = switch_registry_table();
    let bed = |occupied: bool, part: &str| {
        ids[&format!("minecraft:red_bed[facing=north,occupied={occupied},part={part}]")]
    };
    // The players appear beside the feet of both beds.
    let heads = [(1, SURFACE_Y, 0), (-1, SURFACE_Y, 0)];
    let edits: Vec<_> = heads
        .iter()
        .flat_map(|&(x, y, z)| {
            [
                (x, y, z, bed(false, "head")),
                (x, y, z + 1, bed(false, "foot")),
            ]
        })
        .collect();
    let (server, _) = start_switch_server(&dir.0, &edits);
    let mut one = join_playing(server.address, "One");
    receive_until(&mut one, play::clientbound::CHUNK_BATCH_FINISHED);
    let mut two = join_playing(server.address, "Two");
    receive_until(&mut two, play::clientbound::CHUNK_BATCH_FINISHED);

    let feet = heads.map(|(x, y, z)| (x, y, z + 1));
    use_block(&mut one, feet[0], TOP, 1);
    let own = until_told(&mut one, "sleep.players_sleeping");
    assert!(is_told(&own, "block.minecraft.set_spawn"));
    let y = f64::from(SURFACE_Y);
    assert_eq!(teleported_to(&own), Some([1.5, y + 0.6875, 0.5]));
    let seen = collect_while_waiting(&mut two, |packets| shows_asleep(packets, 1, heads[0]));
    assert!(shows_asleep(&seen, 1, heads[0]));
    let taken = |(at, part): (_, &str)| {
        seen.iter().any(|packet| {
            packet.id == play::clientbound::BLOCK_UPDATE
                && decode_block_update(&packet.body) == (at, bed(true, part))
        })
    };
    assert!(taken((heads[0], "head")) && taken((feet[0], "foot")));

    // The bed is taken, so the other player needs their own.
    use_block(&mut two, feet[0], TOP, 1);
    until_told(&mut two, "block.minecraft.bed.occupied");
    use_block(&mut two, feet[1], TOP, 2);
    until_told(&mut two, "sleep.skipping_night");

    // Everybody wakes on their own feet, and it is day.
    for client in [&mut one, &mut two] {
        let morning = collect_while_waiting(client, |packets| {
            teleported_to(packets).is_some_and(|[_, up, _]| up == y)
        });
        assert!(morning.iter().any(|p| p.id == play::clientbound::ANIMATE));
        assert!(morning.iter().any(|p| p.id == play::clientbound::SET_TIME));
    }
    use_block(&mut one, feet[0], TOP, 3);
    let refused = until_told(&mut one, "block.minecraft.bed.no_sleep");
    assert!(
        !is_told(&refused, "block.minecraft.set_spawn"),
        "chosen before"
    );
}
