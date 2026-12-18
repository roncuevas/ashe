use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ALLOCATION_COUNT: AtomicU64 = AtomicU64::new(0);
static COUNT_ALLOCATIONS: AtomicBool = AtomicBool::new(false);

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

unsafe extern "C" {
    fn adapter_bench_now_ns() -> u64;
}

fn normalize(input: &str) -> String {
    let mut output = String::with_capacity("normalized:".len() + input.len());
    output.push_str("normalized:");
    output.push_str(input);
    output
}

fn main() {
    println!("{}", normalize("BENCH_PAYLOAD"));
    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::Relaxed);
    let start = unsafe { adapter_bench_now_ns() };
    for _ in 0..5000 {
        black_box(normalize(black_box("BENCH_PAYLOAD")));
    }
    let elapsed = unsafe { adapter_bench_now_ns() } - start;
    COUNT_ALLOCATIONS.store(false, Ordering::Relaxed);
    println!("{elapsed}");
    println!("{}", ALLOCATION_COUNT.load(Ordering::Relaxed));
}
