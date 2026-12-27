use std::fs;
use std::io;
use std::path::Path;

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
    decode_source(fs::read(path).map_err(SourceReadError::Io)?)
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
