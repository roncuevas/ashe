use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use ashe_modules::ModuleSource;
use ashe_query::{Facts, ReferenceQuery, Snapshot, package_symbols};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static REQUESTED_BYTES: AtomicU64 = AtomicU64::new(0);

struct CountingAllocator;

// This allocator is linked only into the opt-in query benchmark executable.
// SAFETY: every allocation and deallocation is forwarded to `System` unchanged.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forward the requested layout unchanged.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() && ACTIVE.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            REQUESTED_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forward the requested layout unchanged.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() && ACTIVE.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            REQUESTED_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forward the original allocation and requested size unchanged.
        let pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !pointer.is_null() && ACTIVE.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            REQUESTED_BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: forward the allocation and its original layout unchanged.
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = args
        .next()
        .map(PathBuf::from)
        .expect("usage: allocation_probe <package-root> <symbols|references|package-symbols>");
    let operation = args
        .next()
        .and_then(|value| value.into_string().ok())
        .expect("operation is UTF-8");
    assert!(args.next().is_none(), "unexpected extra argument");

    let generated = |_: &Path, _: &str| Ok(Vec::<ModuleSource>::new());
    let (answer, snapshot, elapsed_ns) = if operation == "package-symbols" {
        ALLOCATIONS.store(0, Ordering::Relaxed);
        REQUESTED_BYTES.store(0, Ordering::Relaxed);
        ACTIVE.store(true, Ordering::Relaxed);
        let started = Instant::now();
        let records = match package_symbols(&root, &generated) {
            Ok(records) => records,
            Err(_) => panic!("fixture package symbols resolve"),
        };
        let elapsed_ns = started.elapsed().as_nanos();
        ACTIVE.store(false, Ordering::Relaxed);
        (Answer::Symbols(records), None, elapsed_ns)
    } else {
        let facts = match operation.as_str() {
            "symbols" => Facts::default(),
            "references" => Facts {
                references: true,
                ..Facts::default()
            },
            _ => panic!("operation must be symbols, references, or package-symbols"),
        };
        let snapshot = match Snapshot::load(&root, &generated, facts) {
            Ok(snapshot) => snapshot,
            Err(_) => panic!("fixture snapshot loads"),
        };
        ALLOCATIONS.store(0, Ordering::Relaxed);
        REQUESTED_BYTES.store(0, Ordering::Relaxed);
        ACTIVE.store(true, Ordering::Relaxed);
        let started = Instant::now();
        let answer = match operation.as_str() {
            "symbols" => Answer::Symbols(snapshot.symbols()),
            "references" => {
                let query = ReferenceQuery::Symbol("Root.file00000#function:symbol00000_00".to_owned());
                match snapshot.references(&query) {
                    Ok(references) => Answer::References(references),
                    Err(_) => panic!("fixture symbol references resolve"),
                }
            }
            _ => unreachable!(),
        };
        let elapsed_ns = started.elapsed().as_nanos();
        ACTIVE.store(false, Ordering::Relaxed);
        (answer, Some(snapshot), elapsed_ns)
    };
    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    let requested_bytes = REQUESTED_BYTES.load(Ordering::Relaxed);
    let (items, fingerprint, root_matches) = answer.fingerprint();

    let started = Instant::now();
    drop(answer);
    let answer_drop_ns = started.elapsed().as_nanos();
    let snapshot_drop_ns = if let Some(snapshot) = snapshot {
        let started = Instant::now();
        drop(snapshot);
        started.elapsed().as_nanos()
    } else {
        0
    };

    println!(
        "{{\"root_matches\":{root_matches},\"operation\":\"{}\",\"items\":{},\"fingerprint\":\"{fingerprint:016x}\",\"elapsed_ns\":{elapsed_ns},\"allocations\":{allocations},\"requested_bytes\":{requested_bytes},\"answer_drop_ns\":{answer_drop_ns},\"snapshot_drop_ns\":{snapshot_drop_ns}}}",
        operation,
        items,
    );
}

enum Answer {
    Symbols(Vec<ashe_query::SymbolRecord>),
    References(ashe_query::References),
}

impl Answer {
    fn fingerprint(&self) -> (usize, u64, bool) {
        let mut hash = 0xcbf29ce484222325_u64;
        let (items, root_matches) = match self {
            Self::Symbols(records) => {
                for record in records {
                    feed(&mut hash, record.id.package.as_bytes());
                    for segment in &record.id.module {
                        feed(&mut hash, segment.as_bytes());
                        feed(&mut hash, b".");
                    }
                    feed(&mut hash, record.id.name.as_bytes());
                    feed(&mut hash, record.id.kind.as_str().as_bytes());
                    feed_optional(&mut hash, record.id.discriminator.as_deref());
                    feed_optional(&mut hash, record.visibility.map(ashe_query::visibility_text));
                    feed_optional(&mut hash, record.signature.as_deref());
                    feed_optional(&mut hash, record.abi.as_deref());
                    feed_optional(&mut hash, record.library.as_deref());
                    feed(&mut hash, record.file.as_bytes());
                    feed(&mut hash, &record.range.start.to_le_bytes());
                    feed(&mut hash, &record.range.end.to_le_bytes());
                    feed(&mut hash, &record.location.line.to_le_bytes());
                    feed(&mut hash, &record.location.column.to_le_bytes());
                }
                (records.len(), records.iter().all(|record| record.id.package == "Root"))
            }
            Self::References(answer) => {
                feed(&mut hash, answer.target.id.as_bytes());
                feed(&mut hash, answer.definition.file.as_bytes());
                feed(&mut hash, &answer.definition.range.start.to_le_bytes());
                feed(&mut hash, &answer.definition.range.end.to_le_bytes());
                for place in &answer.references {
                    feed(&mut hash, place.file.as_bytes());
                    feed(&mut hash, &place.range.start.to_le_bytes());
                    feed(&mut hash, &place.range.end.to_le_bytes());
                }
                (answer.references.len() + 1, answer.target.id.starts_with("Root."))
            }
        };
        (items, hash, root_matches)
    }
}

fn feed(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash = (*hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    *hash = (*hash ^ 0xff).wrapping_mul(0x100000001b3);
}

fn feed_optional(hash: &mut u64, value: Option<&str>) {
    match value {
        Some(value) => {
            feed(hash, b"Some");
            feed(hash, value.as_bytes());
        }
        None => feed(hash, b"None"),
    }
}
