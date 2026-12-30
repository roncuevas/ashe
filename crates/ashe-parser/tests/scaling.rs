//! Issue #171: each interpolation copied every struct name, so a file with many
//! of both cost their product. Allocations are counted instead of time, which
//! makes the check deterministic.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call is forwarded unchanged to the system allocator; the only
// addition is a thread-local counter with a constant initializer, which
// allocates nothing. `realloc` uses the default, which calls `alloc`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        // SAFETY: the caller's contract is passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is passed on.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations_of_parsing(n: usize) -> usize {
    let mut source: String = (0..n)
        .map(|i| format!("struct S{i} {{\n    value: Int\n}}\n"))
        .collect();
    source.push_str("fn main() {\n");
    for i in 0..n {
        source.push_str(&format!("    print(\"\\({i})\")\n"));
    }
    source.push_str("}\n");
    let before = ALLOCATIONS.with(Cell::get);
    let program = ashe_parser::parse(&source).expect("parses");
    let counted = ALLOCATIONS.with(Cell::get) - before;
    assert_eq!(program.structs.len(), n);
    counted
}

#[test]
fn a_struct_declared_later_is_still_constructed_inside_an_interpolation() {
    let source = "fn f(value: Int) -> Int {\n    return value\n}\n\
                  fn main() {\n    print(\"\\(P(x: 1).x) \\(f(value: 2))\")\n}\n\
                  struct P {\n    x: Int\n}\n";
    let program = format!("{:?}", ashe_parser::parse(source).expect("parses"));
    assert_eq!(program.matches("StructLiteral").count(), 1, "{program}");
    assert_eq!(program.matches("Call {").count(), 2, "{program}");
}

#[test]
fn allocations_grow_linearly_with_structs_and_interpolations() {
    let small = allocations_of_parsing(200);
    let large = allocations_of_parsing(2_000);
    assert!(large <= small * 11, "{small} -> {large}");
}
