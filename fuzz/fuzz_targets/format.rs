#![no_main]

use ashe_fmt::{FormatError, format};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let source = String::from_utf8_lossy(bytes);
    match format(&source) {
        // The formatter's own check must never be what stops it.
        Err(error @ FormatError::Unsafe(_)) => panic!("{error}"),
        Err(_) => {}
        Ok(once) => {
            assert_eq!(format(&once).as_deref(), Ok(once.as_str()), "not idempotent");
            assert_eq!(
                once.matches('\n').count(),
                source.matches('\n').count(),
                "a line break changed"
            );
        }
    }
});
