use std::sync::atomic::{AtomicUsize, Ordering};

static RECORD_COUNT: AtomicUsize = AtomicUsize::new(0);

pub fn add(left: i64, right: i64) -> i64 {
    left + right
}

pub fn scale(value: f64) -> f64 {
    value * 2.5
}

pub fn record() {
    RECORD_COUNT.fetch_add(1, Ordering::Relaxed);
}

pub fn record_count() -> usize {
    RECORD_COUNT.load(Ordering::Relaxed)
}

pub fn panic_value() -> i64 {
    panic!("fixture panic for scalar adapter containment test");
}

pub fn owned_string(value: String) -> String {
    value
}

pub fn generic_identity<T>(value: T) -> T {
    value
}

pub fn borrowed_identity<'a>(value: &'a str) -> &'a str {
    value
}
