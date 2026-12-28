//! Line and column of many offsets in one file.
//!
//! Counting from the start of the file for each name would cost O(n·L) for `n`
//! names in `L` bytes, quadratic when the names grow with the file. One pass of O(L) keeps a checkpoint every `SPACING`
//! bytes, and each offset then costs O(log(L / SPACING) + SPACING), whatever the
//! length of its line. Memory is one checkpoint per `SPACING` bytes of a file.

use crate::symbol::Location;

const SPACING: usize = 128;

/// `(byte offset, line, column)` of characters of one source, in order.
pub(crate) struct Positions {
    checkpoints: Vec<(usize, usize, usize)>,
}

/// A byte that starts a character; the others only continue one.
fn starts_character(byte: u8) -> bool {
    byte & 0b1100_0000 != 0b1000_0000
}

/// The position after `byte`, whose character is at `(line, column)`.
fn advance((line, column): (usize, usize), byte: u8) -> (usize, usize) {
    match byte {
        b'\n' => (line + 1, 1),
        byte if starts_character(byte) => (line, column + 1),
        _ => (line, column),
    }
}

impl Positions {
    /// Counts over bytes: cheaper than decoding, which shows in unoptimized
    /// builds when a large file has only a few names to place.
    pub(crate) fn new(source: &str) -> Self {
        let mut checkpoints = vec![(0, 1, 1)];
        let (mut position, mut last) = ((1, 1), 0);
        for (offset, byte) in source.bytes().enumerate() {
            if offset - last >= SPACING && starts_character(byte) {
                checkpoints.push((offset, position.0, position.1));
                last = offset;
            }
            position = advance(position, byte);
        }
        Self { checkpoints }
    }

    /// The one-based line and scalar-value column of `offset` in `source`,
    /// which must be the source this was built from.
    pub(crate) fn location(&self, source: &str, offset: usize) -> Location {
        let after = self
            .checkpoints
            .partition_point(|checkpoint| checkpoint.0 <= offset);
        let (start, line, column) = self.checkpoints[after - 1];
        let (line, column) = source
            .get(start..offset)
            .expect("an offset lies on a char boundary of its source")
            .bytes()
            .fold((line, column), advance);
        Location { line, column }
    }
}

#[cfg(test)]
mod tests {
    use super::{Positions, SPACING};
    use crate::symbol::Location;

    /// The definition: count from the start of the file.
    fn location(source: &str, offset: usize) -> Location {
        let before = &source[..offset];
        let line_start = before.rfind('\n').map_or(0, |index| index + 1);
        Location {
            line: before.matches('\n').count() + 1,
            column: before[line_start..].chars().count() + 1,
        }
    }

    #[test]
    fn columns_count_scalar_values_not_bytes() {
        // Line 2 is `éé fn`: `fn` is at scalar column 4, though at byte 8.
        let source = "é\néé fn";
        let offset = source.find("fn").expect("fn present");
        let found = Positions::new(source).location(source, offset);
        assert_eq!((found.line, found.column), (2, 4));
    }

    /// Every char boundary of each source, against the direct computation.
    #[test]
    fn agrees_with_the_direct_computation_everywhere() {
        let long_line = "é=1;".repeat(SPACING);
        let many_lines = "const x = 1\r\n// ñandú 🦀\n\n".repeat(SPACING / 4);
        let boundary = format!(
            "{}é\n{}\r\nlast",
            "a".repeat(SPACING - 1),
            "b".repeat(SPACING)
        );
        let sources = [
            "",
            "\n",
            "\r\n",
            "\n\n\n",
            "no newline",
            "trailing newline\n",
            "a\r\nb\r\n",
            "lone\rcarriage",
            "é 🦀 ñ\nú",
            &long_line,
            &many_lines,
            &boundary,
        ];
        for source in sources {
            let positions = Positions::new(source);
            for offset in (0..=source.len()).filter(|&at| source.is_char_boundary(at)) {
                let expected = location(source, offset);
                let found = positions.location(source, offset);
                assert_eq!(
                    (found.line, found.column),
                    (expected.line, expected.column),
                    "{source:?} at {offset}"
                );
            }
        }
    }
}
