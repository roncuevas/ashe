pub fn add(left: i64, right: i64) -> i64 {
    left + right
}

pub fn scale(value: f64, factor: f64) -> f64 {
    value * factor
}

pub fn record() {}

pub fn normalize(input: &str) -> String {
    input.trim().to_owned()
}

pub fn static_text(input: &'static str) -> &'static str {
    input
}

pub fn nested_result() -> Result<i64, ()> {
    Ok(1)
}

pub fn generic<T: Copy>(value: T) -> T {
    value
}

pub unsafe fn unsafe_value(value: i64) -> i64 {
    value
}

pub async fn async_value(value: i64) -> i64 {
    value
}

#[macro_export]
macro_rules! fixture_macro {
    () => {};
}

#[cfg(feature = "extra_api")]
pub fn feature_only(value: i64) -> i64 {
    value
}

#[cfg(target_arch = "aarch64")]
pub fn aarch64_only(value: i64) -> i64 {
    value
}

#[cfg(target_arch = "x86_64")]
pub fn x86_64_only(value: i64) -> i64 {
    value
}

#[cfg(target_arch = "wasm32")]
pub fn wasm_only(value: i64) -> i64 {
    value
}

pub mod private_api {
    pub fn hidden_by_parent(value: i64) -> i64 {
        value
    }
}
