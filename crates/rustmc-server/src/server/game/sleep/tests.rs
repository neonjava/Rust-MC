//! Rules of beds, with the numbers measured on the official 26.3 server.

use super::*;

const BED: BlockPos = (300, -60, 299);

#[test]
fn players_sleep_from_dusk_to_dawn_on_every_day() {
    for (rain, first, last) in [(false, 12_523, 23_477), (true, 12_002, 23_998)] {
        for (time, dark) in [
            (first - 1, false),
            (first, true),
            (last, true),
            (last + 1, false),
        ] {
            assert_eq!(is_dark(time, rain), dark, "{time}");
            assert_eq!(is_dark(time + 7 * TICKS_PER_DAY, rain), dark, "{time}");
        }
    }
}

#[test]
fn everybody_has_to_sleep_and_nobody_is_not_enough() {
    assert_eq!([0, 1, 2, 5].map(|all| needed(all, 100)), [1, 1, 2, 5]);
    assert_eq!([0, 50, 51, 200].map(|share| needed(2, share)), [1, 1, 2, 4]);
}

#[test]
fn beds_are_used_from_three_blocks_away() {
    let near = |x: f64, y: f64, z: f64| is_near([300.5 + x, -60.0 + y, 299.5 + z], BED);
    assert!(near(2.9, 0.0, 0.0) && near(0.0, 1.9, -2.9));
    assert!(!near(3.1, 0.0, 0.0) && !near(0.0, 2.1, 0.0) && !near(0.0, 0.0, 3.1));
}

#[test]
fn monsters_keep_players_awake_from_eight_blocks_away() {
    let bed = Bed {
        head: BED,
        foot: (300, -60, 300),
        towards: (0, -1),
        is_straw: false,
    };
    let zombie =
        |x: f64, y: f64, z: f64| threatens([300.5 + x, -60.0 + y, 299.5 + z], (0.3, 1.95), &bed);
    assert!(zombie(8.29, 0.0, 0.0) && zombie(0.0, 0.0, -8.29) && zombie(0.0, 4.99, 0.0));
    assert!(!zombie(8.31, 0.0, 0.0) && !zombie(0.0, 0.0, 8.31) && !zombie(0.0, 5.0, 0.0));
    assert!(zombie(0.0, -6.94, 0.0) && !zombie(0.0, -6.96, 0.0));
}

#[test]
fn the_chunks_around_a_bed_are_those_of_its_places() {
    let around = |x, z| chunks_around((x, 0, z)).collect::<Vec<_>>();
    assert_eq!(around(8, 8), [(0, 0)]);
    assert_eq!(around(15, 8), [(0, 0), (1, 0)]);
    assert_eq!(around(-1, 1), [(-1, -1), (-1, 0), (0, -1), (0, 0)]);
}

#[test]
fn messages_are_encoded_like_the_official_ones() {
    let hex = |packet: Packet| -> String {
        packet
            .body
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    let told = message("sleep.players_sleeping", &[1, 2], true).expect("message");
    assert_eq!(
        hex(told),
        "0a09000477697468030000000200000001000000020800097472616e736c6174650016736c6565702e706c\
         61796572735f736c656570696e670001"
    );
    let told = message("block.minecraft.set_spawn", &[], false).expect("message");
    assert_eq!(
        hex(told),
        "0a0800097472616e736c6174650019626c6f636b2e6d696e6563726166742e7365745f737061776e0000"
    );
}

#[test]
fn only_a_bed_beside_the_player_is_restored_from_a_file() {
    let tags = |tag| BTreeMap::from([(SLEEPING_TAG.to_owned(), tag)]);
    let lying = [300.5, -59.3125, 299.5];
    let restored = Asleep::restored(&tags(block_pos_tag(BED)), lying).expect("asleep");
    assert_eq!((restored.bed, restored.gets_up), (BED, true));
    assert_eq!(Asleep::restored(&tags(block_pos_tag(BED)), [0.0; 3]), None);
    assert_eq!(Asleep::restored(&tags(Tag::IntArray(vec![1])), lying), None);
    assert_eq!(Asleep::restored(&tags(Tag::Int(1)), lying), None);
    assert_eq!(Asleep::restored(&BTreeMap::new(), lying), None);
    // Nor one outside the world, whatever somebody wrote into the file.
    for at in [(i32::MIN, 0, 0), (0, i32::MAX, 0), (0, 0, 40_000_000)] {
        assert_eq!(block_pos(&block_pos_tag(at)), None, "{at:?}");
    }
}
