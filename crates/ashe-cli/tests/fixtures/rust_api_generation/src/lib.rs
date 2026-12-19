pub fn add(left: i64, right: i64) -> i64 {
    left + right
}

pub fn scale(value: f64, factor: f64) -> f64 {
    value * factor
}

pub fn record() {}

pub fn zero() -> i64 {
    19
}

pub fn panic_value() -> i64 {
    panic!("fixture panic for generated adapter containment test")
}

struct PanicOnDrop;

impl Drop for PanicOnDrop {
    fn drop(&mut self) {
        panic!("fixture panic while dropping panic_any payload");
    }
}

pub fn panic_value_drop() -> i64 {
    std::panic::panic_any(PanicOnDrop)
}

pub fn normalize(input: &str) -> String {
    input.trim().to_owned()
}

pub fn panic_text(_input: &str) -> String {
    panic!("fixture panic for generated String adapter containment test")
}

pub fn panic_text_drop(_input: &str) -> String {
    std::panic::panic_any(PanicOnDrop)
}

pub fn generic<T>(value: T) -> T {
    value
}
