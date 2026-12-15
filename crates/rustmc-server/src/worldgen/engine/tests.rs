//! The whole engine on the operator's data.

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use super::*;

fn start(workers: usize, deliver: impl Fn(Made) + Send + Sync + 'static) -> Engine {
    let data =
        PathBuf::from(std::env::var_os("RUSTMC_VANILLA_DATA").expect("set RUSTMC_VANILLA_DATA"));
    let settings = Settings {
        data: &data,
        seed: 2026,
        workers,
        biome_id: &|_| Some(1),
        biome_count: 67,
    };
    Engine::start(&settings, |_, _| Lookup::New, deliver).expect("engine")
}

/// Chunks per second for a square view, from the request to the last packet.
#[test]
#[ignore = "needs RUSTMC_VANILLA_DATA; run in release mode"]
fn engine_speed() {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    for (workers, radius) in [(1, 6), (cores, 12), (cores, 24)] {
        let (sender, made) = channel();
        let engine = start(workers, move |chunk| {
            let _ = sender.send(chunk.packet.len());
        });
        let mut view: Vec<(i32, i32)> = (-radius..=radius)
            .flat_map(|z| (-radius..=radius).map(move |x| (x, z)))
            .collect();
        view.sort_by_key(|(x, z)| x * x + z * z);
        let begin = Instant::now();
        engine.ask(&view);
        let mut bytes = 0;
        for _ in 0..view.len() {
            bytes += made.recv_timeout(Duration::from_secs(60)).expect("chunk");
        }
        let seconds = begin.elapsed().as_secs_f64();
        println!(
            "{workers} workers, {} chunks: {seconds:.2} s, {:.0} chunks/s, {} bytes each",
            view.len(),
            view.len() as f64 / seconds,
            bytes / view.len()
        );
    }
}
