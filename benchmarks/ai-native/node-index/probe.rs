//! Cost of `parse` and of the node index on one file (AI-4C, budgets B1, B3,
//! B5). Built by `run.py` outside the workspace, against one source tree.
//!
//! Usage: probe FILE parse|names|index ITERATIONS
//! `sizes` prints the size in bytes of one node and one name.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

fn grew(size: usize) {
    ALLOCATIONS.fetch_add(1, Relaxed);
    BYTES.fetch_add(size, Relaxed);
    let live = LIVE.fetch_add(size, Relaxed) + size;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: every method hands its arguments to `System` unchanged and returns
// what it returns; the counters touch no allocated memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grew(layout.size());
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        // SAFETY: `pointer` came from `System` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        LIVE.fetch_sub(layout.size(), Relaxed);
        grew(size);
        // SAFETY: as `dealloc`, and `size` is the caller's.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Runs once, returning the number of nodes (0 for `parse`).
fn run(source: &str, mode: &str) -> usize {
    match mode {
        "parse" => {
            black_box(ashe_parser::parse(source).expect("parses"));
            0
        }
        #[cfg(feature = "index")]
        "names" => {
            black_box(ashe_parser::parse_with_names(source).expect("parses"));
            0
        }
        #[cfg(feature = "index")]
        "index" => {
            let (program, index) = ashe_parser::NodeIndex::parse(source).expect("parses");
            black_box(&program);
            black_box(index.nodes().len())
        }
        _ => panic!("unknown mode {mode}"),
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "index")]
    if arguments == ["sizes"] {
        println!(
            "{{\"node\":{},\"name\":{}}}",
            size_of::<ashe_parser::Node>(),
            size_of::<ashe_parser::Name>()
        );
        return;
    }
    let source = std::fs::read_to_string(&arguments[0]).expect("readable");
    let (mode, iterations) = (&arguments[1], arguments[2].parse::<usize>().expect("a count"));
    run(&source, mode); // warm-up, the same for every size and mode

    let (allocations, bytes, live) = (
        ALLOCATIONS.load(Relaxed),
        BYTES.load(Relaxed),
        LIVE.load(Relaxed),
    );
    PEAK.store(live, Relaxed);
    let nodes = run(&source, mode);
    let (allocations, bytes, peak) = (
        ALLOCATIONS.load(Relaxed) - allocations,
        BYTES.load(Relaxed) - bytes,
        PEAK.load(Relaxed) - live,
    );

    let mut times: Vec<u128> = (0..iterations)
        .map(|_| {
            let start = Instant::now();
            run(&source, mode);
            start.elapsed().as_nanos()
        })
        .collect();
    times.sort_unstable();
    println!(
        "{{\"allocations\":{allocations},\"bytes\":{bytes},\"peak\":{peak},\"nodes\":{nodes},\"median_ns\":{}}}",
        times[times.len() / 2]
    );
}
