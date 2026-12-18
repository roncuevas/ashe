use std::ptr;
use std::sync::OnceLock;
use std::time::Instant;

static BENCH_START: OnceLock<Instant> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "C" fn adapter_bench_now_ns() -> u64 {
    BENCH_START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_normalize(
    input: *const u8,
    input_length: u64,
    output: *mut *mut u8,
    output_length: *mut u64,
) -> i32 {
    if output.is_null() {
        if !output_length.is_null() {
            unsafe { output_length.write(0) };
        }
        return 1;
    }
    if output_length.is_null() {
        unsafe { output.write(ptr::null_mut()) };
        return 1;
    }
    unsafe {
        output.write(ptr::null_mut());
        output_length.write(0);
    }
    if input.is_null() && input_length != 0 {
        return 1;
    }
    if input_length > isize::MAX as u64 {
        return 3;
    }
    let input = if input_length == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(input, input_length as usize) }
    };
    if std::str::from_utf8(input).is_err() {
        return 2;
    }
    let mut bytes = b"normalized:".to_vec();
    bytes.extend_from_slice(input);
    let boxed = bytes.into_boxed_slice();
    let length = boxed.len() as u64;
    let data = Box::into_raw(boxed) as *mut u8;
    unsafe {
        output.write(data);
        output_length.write(length);
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn adapter_normalize_release(data: *mut u8, length: u64) {
    if data.is_null() && length == 0 {
        return;
    }
    if data.is_null() || length == 0 || length > isize::MAX as u64 {
        return;
    }
    unsafe {
        drop(Box::from_raw(ptr::slice_from_raw_parts_mut(
            data,
            length as usize,
        )));
    }
}
