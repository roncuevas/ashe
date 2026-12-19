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

pub fn normalize(input: &str) -> String {
    input.trim().to_owned()
}

pub fn panic_text(_input: &str) -> String {
    panic!("fixture panic for generated String adapter containment test")
}

pub fn generic<T>(value: T) -> T {
    value
}
