//! Unit tests for `server::world::view`.
//!
//! Why: a client that gets chunks in the wrong order or too fast sees holes.

use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use super::*;
use crate::server::connection::Event;
use crate::server::world::flat::Flat;
use crate::server::world::workers::{ChunkWorkers, ColumnSource};
use crate::storage::world_files::WorldFiles;

fn ids(out: &[Outgoing]) -> Vec<u32> {
    out.iter()
        .map(|o| match o {
            Outgoing::Packet(p) => p.id,
            Outgoing::Reused(p) => p.packet().id,
            other => panic!("unexpected {other:?}"),
        })
        .collect()
}

#[test]
fn recentering_moves_the_cache_centre_and_forgets_far_chunks() {
    let mut view = View::new((0, 0), 2);
    assert!(view.contains((3, -3)));
    assert!(!view.contains((4, 0)));
    assert!(view.touches((4, 4)) && !view.touches((5, 0)));
    view.sent.insert((-3, 0));
    view.sent.insert((2, 0));
    assert!(view.recenter((0, 0)).is_empty());
    let out = view.recenter((1, 0));
    assert_eq!(
        ids(&out),
        [
            clientbound::SET_CHUNK_CACHE_CENTER,
            clientbound::FORGET_LEVEL_CHUNK
        ]
    );
    let Outgoing::Packet(forget) = &out[1] else {
        panic!("forget expected");
    };
    let mut expected = 0i32.to_be_bytes().to_vec();
    expected.extend((-3i32).to_be_bytes());
    assert_eq!(forget.body, expected, "chunk Z then chunk X");
    assert!(view.has_sent((2, 0)));
}

#[test]
fn the_client_rate_sizes_later_batches_within_bounds() {
    let mut view = View::new((0, 0), 2);
    view.batch_received(4.2);
    assert_eq!(view.batch_size, 5);
    view.batch_received(1e9);
    assert_eq!(view.batch_size, MAX_BATCH);
    view.batch_received(f32::NAN);
    assert_eq!(view.batch_size, MAX_BATCH, "invalid rates are ignored");
}

#[test]
fn batches_send_generated_chunks_nearest_first_one_batch_at_a_time() {
    let tables = Arc::new(crate::server::world::flat::tables());
    let flat = Flat::resolve(&tables).expect("flat ground");
    let world = std::env::temp_dir().join(format!("rustmc-view-test-{}", std::process::id()));
    let source = Arc::new(ColumnSource {
        files: WorldFiles::new(&world),
        flat,
        tables: Arc::clone(&tables),
    });
    let (results, inbox) = sync_channel(64);
    let workers = ChunkWorkers::spawn(2, source, results).expect("workers");
    let mut store = ChunkStore::new(workers, tables);
    let mut view = View::new((0, 0), 1);
    assert!(
        view.next_batch(&mut store).is_none(),
        "nothing generated yet"
    );
    let whole = view.order.len();
    for _ in 0..whole {
        match inbox.recv_timeout(Duration::from_secs(30)).expect("chunk") {
            Event::ChunkReady(ready) => store.insert(*ready),
            other => panic!("unexpected {other:?}"),
        }
    }
    let batch = view.next_batch(&mut store).expect("batch");
    let ids = ids(&batch);
    assert_eq!(ids.first(), Some(&clientbound::CHUNK_BATCH_START));
    assert_eq!(ids.last(), Some(&clientbound::CHUNK_BATCH_FINISHED));
    assert_eq!(ids.len(), 2 + INITIAL_BATCH);
    assert!(view.has_sent((0, 0)), "the centre goes first");
    assert!(view.next_batch(&mut store).is_none(), "one batch in flight");
    view.batch_received(MAX_BATCH as f32);
    let rest = view.next_batch(&mut store).expect("rest");
    assert_eq!(rest.len(), 2 + whole - INITIAL_BATCH);
    view.batch_received(1.0);
    assert!(
        view.next_batch(&mut store).is_none(),
        "every chunk already sent"
    );
}

#[test]
fn a_view_larger_than_one_look_is_sent_whole_also_after_a_move() {
    const RADIUS: u8 = 6;
    let tables = Arc::new(crate::server::world::flat::tables());
    let flat = Flat::resolve(&tables).expect("flat ground");
    let world = std::env::temp_dir().join(format!("rustmc-view-whole-{}", std::process::id()));
    let source = Arc::new(ColumnSource {
        files: WorldFiles::new(&world),
        flat,
        tables: Arc::clone(&tables),
    });
    let (results, inbox) = sync_channel(512);
    let workers = ChunkWorkers::spawn(2, source, results).expect("workers");
    let mut store = ChunkStore::new(workers, tables);
    let mut view = View::new((0, 0), RADIUS);
    let whole = view.order.len();
    // As many rows as the view is high end one chunk further to the side.
    let row = 2 * usize::from(RADIUS) + 3;
    assert!(whole > 2 * LOOK_AHEAD);
    let mut fill = |view: &mut View| {
        let mut chunks = 0;
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            while let Ok(Event::ChunkReady(ready)) = inbox.recv_timeout(Duration::from_millis(1)) {
                store.insert(*ready);
            }
            if let Some(batch) = view.next_batch(&mut store) {
                chunks += batch.len() - 2;
                view.batch_received(20.0);
            }
            if view.sent.len() == whole {
                break;
            }
        }
        chunks
    };
    assert_eq!(fill(&mut view), whole);
    // One step aside and back: only the row that went out of view comes again.
    view.recenter((1, 0));
    assert_eq!(fill(&mut view), row);
    view.recenter((0, 0));
    assert_eq!(fill(&mut view), row);
}

#[test]
fn the_view_is_rounded_as_on_the_official_server() {
    for (radius, chunks) in [(2, 49), (3, 81), (5, 157), (8, 329)] {
        let view = ordered_view((40, -7), radius, (0, 0));
        assert_eq!(view.len(), chunks, "view distance {radius}");
    }
    let view = View::new((0, 0), 8);
    let reach = |z| (0..20).filter(|x| view.contains((*x, z))).count() - 1;
    assert_eq!([0, 5, 6, 7, 8, 9].map(reach), [9, 9, 8, 8, 7, 5]);
    assert!(!view.contains((10, 0)) && !view.contains((i32::MIN / 2, i32::MAX / 2)));
}

#[test]
fn another_view_distance_forgets_what_is_too_far_and_sends_what_is_missing() {
    let mut view = View::new((0, 0), 4);
    view.sent.extend(ordered_view((0, 0), 4, (0, 0)));
    let all = view.sent.len();
    assert!(view.resize().is_empty());
    view.want_distance(6);
    assert!(view.resize().is_empty());
    assert_eq!((view.distance(), view.sent.len()), (6, all));
    assert!(view.order.len() > all);
    view.want_distance(3);
    let forgets = ids(&view.resize());
    assert_eq!(forgets, vec![clientbound::FORGET_LEVEL_CHUNK; all - 81]);
    assert_eq!(view.sent.len(), view.order.len());
}

#[test]
fn moving_view_keeps_square_shells_and_prefers_travel_direction() {
    let east = ordered_view((0, 0), 3, (1, 0));
    let west = ordered_view((0, 0), 3, (-1, 0));
    assert_eq!(east.len(), 81);
    assert_eq!(east[0], (0, 0));
    assert_eq!(east[1], (1, -1));
    assert_eq!(west[1], (-1, -1));
    assert!(
        east.windows(2).all(
            |pair| pair[0].0.abs().max(pair[0].1.abs()) <= pair[1].0.abs().max(pair[1].1.abs())
        )
    );
    assert_eq!(
        east.iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        81
    );
    assert_eq!(
        west.iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        81
    );
}
