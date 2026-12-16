//! Per-key latency of the engine, measured over the test corpus and over
//! worst-case words that hit the key cap.
//!
//!     cargo run --release -p vkey-engine --example bench
//!     cargo run --release -p vkey-engine --example bench -- --max-p99-us 50   # fail above 50 µs
//!
//! No dependencies, so it runs anywhere CI does.

use std::hint::black_box;
use std::time::Instant;

use vkey_engine::{Engine, EngineConfig, Key, MAX_KEYS, MethodKind, encode};

const CORPUS: &str = include_str!("../../../tests/corpus/vi.txt");
const ROUNDS: usize = 200;

fn main() {
    let limit: Option<f64> = std::env::args()
        .skip_while(|a| a != "--max-p99-us")
        .nth(1)
        .and_then(|v| v.parse().ok());

    let words: Vec<Vec<char>> = CORPUS
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(|w| encode(w, MethodKind::Telex).expect("corpus word encodes"))
        .collect();
    // Worst cases: long words that never commit early, typed up to the cap.
    let worst: Vec<Vec<char>> = vec![
        "tieengs".chars().cycle().take(MAX_KEYS - 1).collect(),
        "abcdefghiklmnopqrstuvxy"
            .chars()
            .cycle()
            .take(MAX_KEYS - 1)
            .collect(),
        "dduwowngf".chars().cycle().take(MAX_KEYS - 1).collect(),
    ];

    let mut failed = false;
    for (name, set) in [("corpus", &words), ("worst case", &worst)] {
        let mut samples =
            Vec::with_capacity(set.iter().map(|w| w.len() + 2).sum::<usize>() * ROUNDS);
        let mut engine = Engine::new(EngineConfig::default());
        for _ in 0..ROUNDS {
            for word in set {
                for &k in word {
                    let t = Instant::now();
                    black_box(engine.process(Key::Char(k)));
                    samples.push(t.elapsed().as_nanos() as f64);
                }
                let t = Instant::now();
                black_box(engine.process(Key::Backspace));
                black_box(engine.process(Key::Char(' ')));
                samples.push(t.elapsed().as_nanos() as f64 / 2.0);
            }
        }
        samples.sort_by(f64::total_cmp);
        let pct = |p: f64| samples[((samples.len() - 1) as f64 * p) as usize] / 1000.0;
        let p99 = pct(0.99);
        println!(
            "{name:>10}: {:>8} keys   p50 {:>6.2} µs   p99 {:>6.2} µs   max {:>7.2} µs",
            samples.len(),
            pct(0.50),
            p99,
            pct(1.0)
        );
        if let Some(limit) = limit {
            if p99 > limit {
                eprintln!("{name}: p99 {p99:.2} µs is over the {limit} µs budget");
                failed = true;
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
