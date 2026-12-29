//! Time and memory allocations per key. `cargo xtask bench` runs it in release mode.

mod common;

use common::data_lines;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use vkey_engine::{Engine, EngineConfig, Key, MacroRule, inverse::inverse_encode};

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const KEYS: usize = 50_000;

/// Vietnamese words with an English one after every third, and a correction in every tenth.
fn typing(cfg: &EngineConfig) -> Vec<Key> {
    let words: Vec<&str> = data_lines(include_str!("../../../tests/corpus/vietnamese_words.txt"))
        .flat_map(|(_, line)| line.split_whitespace())
        .collect();
    let english = [
        "research",
        "design",
        "kubernetes",
        "performance",
        "database",
        "macos",
    ];
    let mut keys = Vec::new();
    for at in 0.. {
        let word = inverse_encode(words[at % words.len()], &cfg.method);
        keys.extend(word.iter().copied().map(Key::Char));
        if at % 10 == 0 {
            keys.extend([Key::Backspace, Key::Char(word[word.len() - 1])]);
        }
        keys.push(Key::Boundary(if at % 12 == 0 { '.' } else { ' ' }));
        if at % 3 == 0 {
            keys.extend(english[at / 3 % english.len()].chars().map(Key::Char));
            keys.push(Key::Boundary(' '));
        }
        if keys.len() >= KEYS {
            keys.truncate(KEYS);
            break;
        }
    }
    keys
}

#[test]
#[ignore = "measures speed, so it needs a release build"]
fn p99_is_under_50_microseconds() {
    let telex = EngineConfig::default();
    let everything = EngineConfig {
        auto_capitalise: true,
        quick_telex: true,
        macros_enabled: true,
        macros: (0..200)
            .map(|n| MacroRule {
                trigger: format!("macro{n}").into(),
                expansion: "x".into(),
            })
            .collect(),
        keep_words: (0..200).map(|n| format!("word{n}").into()).collect(),
        ..telex.clone()
    };
    let vni = EngineConfig {
        method: vkey_methods::vni(),
        ..telex.clone()
    };
    for (name, cfg) in [("Telex", telex), ("VNI", vni), ("all options", everything)] {
        let keys = typing(&cfg);
        let mut engine = Engine::new(cfg);
        for &key in &keys[..2_000] {
            black_box(engine.process(key));
        }
        engine.reset();
        let mut times = Vec::with_capacity(keys.len());
        let before = ALLOCATIONS.load(Relaxed);
        for &key in &keys {
            let start = Instant::now();
            black_box(engine.process(key));
            times.push(start.elapsed().as_nanos() as f64 / 1000.0);
        }
        let allocations = (ALLOCATIONS.load(Relaxed) - before) as f64 / keys.len() as f64;
        times.sort_by(f64::total_cmp);
        let at = |percent: usize| times[times.len() * percent / 100];
        println!(
            "{name:<12} p50 {:.2} µs, p95 {:.2} µs, p99 {:.2} µs, max {:.2} µs, {allocations:.1} allocations per key",
            at(50),
            at(95),
            at(99),
            times[times.len() - 1],
        );
        assert!(at(99) < 50.0, "{name}: p99 is {:.2} µs", at(99));
    }
}
