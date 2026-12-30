use std::fs;
use std::io;
use std::path::Path;

#[cfg(test)]
use std::cell::RefCell;

#[cfg(test)]
thread_local! {
    static SOURCE_READS: RefCell<Vec<std::path::PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Failure to read a source file as UTF-8 text.
pub enum SourceReadError {
    Io(io::Error),
    InvalidUtf8 {
        bytes: Vec<u8>,
        valid_up_to: usize,
        error_len: Option<usize>,
    },
}

/// Reads a source file and validates it as UTF-8.
pub fn read_source(path: &Path) -> Result<String, SourceReadError> {
    #[cfg(test)]
    SOURCE_READS.with(|reads| reads.borrow_mut().push(path.to_path_buf()));
    decode_source(fs::read(path).map_err(SourceReadError::Io)?)
}

#[cfg(test)]
pub(crate) fn take_source_reads() -> Vec<std::path::PathBuf> {
    SOURCE_READS.with(|reads| std::mem::take(&mut *reads.borrow_mut()))
}

/// Decodes source bytes a caller has already read, such as verified generated
/// output, with the same UTF-8 error as `read_source`.
pub fn decode_source(bytes: Vec<u8>) -> Result<String, SourceReadError> {
    String::from_utf8(bytes).map_err(|error| {
        let valid_up_to = error.utf8_error().valid_up_to();
        let error_len = error.utf8_error().error_len();
        SourceReadError::InvalidUtf8 {
            bytes: error.into_bytes(),
            valid_up_to,
            error_len,
        }
    })
}
