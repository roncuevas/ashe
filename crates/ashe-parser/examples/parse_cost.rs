//! Cost of parsing one file (issue #171): time and allocations.
//!
//! Usage: parse_cost <file> <repeats>; prints the median nanoseconds, the
//! allocations and allocated bytes of one parse, and the declarations parsed.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call is forwarded unchanged to the system allocator; the only
// addition is two relaxed counters, which allocate nothing.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's contract is passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is passed on.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(size as u64, Ordering::Relaxed);
        // SAFETY: the caller's contract is passed on.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let path = arguments.next().expect("a file");
    let repeats: usize = arguments
        .next()
        .expect("repeats")
        .parse()
        .expect("a number");
    let source = std::fs::read_to_string(path).expect("read");
    let mut samples = Vec::with_capacity(repeats);
    let (mut allocations, mut bytes, mut items) = (0, 0, 0);
    for _ in 0..repeats {
        let before = (
            ALLOCATIONS.load(Ordering::Relaxed),
            BYTES.load(Ordering::Relaxed),
        );
        let started = Instant::now();
        let program = black_box(ashe_parser::parse(black_box(&source)).expect("parses"));
        samples.push(started.elapsed().as_nanos());
        allocations = ALLOCATIONS.load(Ordering::Relaxed) - before.0;
        bytes = BYTES.load(Ordering::Relaxed) - before.1;
        items = program.structs.len() + program.functions.len();
    }
    samples.sort_unstable();
    println!(
        "{} {allocations} {bytes} {items}",
        samples[samples.len() / 2]
    );
}
