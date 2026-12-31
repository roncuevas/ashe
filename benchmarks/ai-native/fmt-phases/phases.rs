//! Diagnostic only, macOS. phases <file> <iterations>
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static REALLOCS: AtomicU64 = AtomicU64::new(0);
static MOVED: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);

struct Counting;
fn grow(n: u64) {
    let live = LIVE.fetch_add(n, Relaxed) + n;
    PEAK.fetch_max(live, Relaxed);
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(l.size() as u64, Relaxed);
        grow(l.size() as u64);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as u64, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        REALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(n.saturating_sub(l.size()) as u64, Relaxed);
        let q = unsafe { System.realloc(p, l, n) };
        if q != p {
            MOVED.fetch_add(l.size().min(n) as u64, Relaxed);
        }
        if n > l.size() {
            grow((n - l.size()) as u64);
        } else {
            LIVE.fetch_sub((l.size() - n) as u64, Relaxed);
        }
        q
    }
}
#[global_allocator]
static A: Counting = Counting;

unsafe extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    fn getrusage(who: i32, usage: *mut i64) -> i32;
}

#[derive(Clone, Copy)]
struct Snap {
    at: Instant,
    values: [u64; 8],
}

fn snap() -> Snap {
    let mut info = [0u64; 64];
    let mut usage = [0i64; 32];
    // SAFETY: both buffers are larger than rusage_info_v4 and struct rusage.
    unsafe {
        assert_eq!(proc_pid_rusage(std::process::id() as i32, 4, info.as_mut_ptr()), 0);
        assert_eq!(getrusage(0, usage.as_mut_ptr()), 0);
    }
    Snap {
        at: Instant::now(),
        values: [
            info[31],
            info[32],
            (usage[8] + usage[9]) as u64,
            ALLOCS.load(Relaxed),
            BYTES.load(Relaxed),
            REALLOCS.load(Relaxed),
            MOVED.load(Relaxed),
            PEAK.swap(LIVE.load(Relaxed), Relaxed),
        ],
    }
}

static LOG: Mutex<Vec<(&'static str, Snap)>> = Mutex::new(Vec::new());

fn mark(name: &'static str) {
    let now = snap();
    LOG.lock().unwrap().push((name, now));
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let source = std::fs::read_to_string(arguments.next().expect("file")).expect("read");
    let iterations: usize = arguments.next().expect("n").parse().expect("number");
    ashe_fmt::MARK.set(mark).expect("once");
    LOG.lock().unwrap().reserve(16 * iterations);
    for i in 0..iterations {
        LOG.lock().unwrap().clear();
        let start = snap();
        let out = ashe_fmt::format(&source).expect("formats");
        let length = out.len();
        drop(out);
        mark("9 liberar resto");
        let mut previous = start;
        for (name, now) in LOG.lock().unwrap().iter() {
            let d = |k: usize| now.values[k] - previous.values[k];
            println!(
                "{i}|{name}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{length}",
                d(0), d(1), d(2), d(3), d(4), d(5), d(6), now.values[7],
                now.at.duration_since(previous.at).as_nanos()
            );
            previous = *now;
        }
    }
}
