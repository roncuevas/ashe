use super::{
    HTTP_RESPONSE_LIMIT, STATUS_CLOSED, STATUS_INVALID, STATUS_PANIC, STATUS_SATURATED,
    STATUS_STALE, lock_sink, producer_call, tokio_provider,
};

#[cfg(all(feature = "http", not(test)))]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_tokio_http_get(
    handle: u64,
    url: *const u8,
    url_length: u32,
    response_limit: u32,
) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        let length = url_length as usize;
        if url.is_null()
            || length == 0
            || length > tokio_provider::HTTP_MAX_URL_BYTES
            || response_limit == 0
            || response_limit > HTTP_RESPONSE_LIMIT
        {
            return STATUS_INVALID;
        }
        // The C fixture owns this input for the duration of this synchronous call.
        let bytes = unsafe { std::slice::from_raw_parts(url, length) };
        let Ok(url) = std::str::from_utf8(bytes) else {
            return STATUS_INVALID;
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return STATUS_INVALID;
        }
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        tokio_provider::start_http(&sink, producer.operation, url, response_limit)
    })
}

#[cfg(all(feature = "http", not(test)))]
#[unsafe(no_mangle)]
pub extern "C" fn ashe_io_tokio_http_take_result(
    handle: u64,
    output: *mut u8,
    output_capacity: u32,
    output_length: *mut u32,
    http_status: *mut u16,
) -> i32 {
    producer_call(handle, STATUS_PANIC, |producer| {
        if output_length.is_null() || http_status.is_null() {
            return STATUS_INVALID;
        }
        let Some(sink) = producer.sink.upgrade() else {
            return STATUS_CLOSED;
        };
        let mut state = lock_sink(&sink);
        let Some(result) = state.http_results.get(&producer.operation) else {
            return STATUS_STALE;
        };
        if result.body.len() > output_capacity as usize
            || (!result.body.is_empty() && output.is_null())
        {
            return STATUS_SATURATED;
        }
        let code = result.code;
        let status = result.status;
        let body_length = result.body.len() as u32;
        if !result.body.is_empty() {
            // The caller provides a writable buffer of `output_capacity` bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(result.body.as_ptr(), output, result.body.len());
            }
        }
        unsafe {
            output_length.write(body_length);
            http_status.write(status);
        }
        state.http_results.remove(&producer.operation);
        code
    })
}
