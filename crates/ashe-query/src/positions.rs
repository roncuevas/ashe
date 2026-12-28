//! Line and column of many offsets in one file.
//!
//! [`crate::collect::location`] reads the file from its start, so placing `n`
//! names in a file of `L` bytes costs O(n·L), quadratic when the names grow
//! with the file. Here one pass of O(L) keeps a checkpoint every `SPACING`
//! bytes, and each offset then costs O(log(L / SPACING) + SPACING), whatever the
//! length of its line. Memory is one checkpoint per `SPACING` bytes of a file.

use crate::symbol::Location;

const SPACING: usize = 128;

/// `(byte offset, line, column)` of characters of one source, in order.
pub(crate) struct Positions {
    checkpoints: Vec<(usize, usize, usize)>,
}

/// The position after `character`, which is at `(line, column)`.
fn advance((line, column): (usize, usize), character: char) -> (usize, usize) {
    if character == '\n' {
        (line + 1, 1)
    } else {
        (line, column + 1)
    }
}

impl Positions {
    pub(crate) fn new(source: &str) -> Self {
        let mut checkpoints = vec![(0, 1, 1)];
        let (mut position, mut last) = ((1, 1), 0);
        for (offset, character) in source.char_indices() {
            if offset - last >= SPACING {
                checkpoints.push((offset, position.0, position.1));
                last = offset;
            }
            position = advance(position, character);
        }
        Self { checkpoints }
    }

    /// As [`crate::collect::location`], for the source this was built from.
    pub(crate) fn location(&self, source: &str, offset: usize) -> Location {
        let after = self
            .checkpoints
            .partition_point(|checkpoint| checkpoint.0 <= offset);
        let (start, line, column) = self.checkpoints[after - 1];
        let (line, column) = source
            .get(start..offset)
            .expect("an offset lies on a char boundary of its source")
            .chars()
            .fold((line, column), advance);
        Location { line, column }
    }
}

#[cfg(test)]
mod tests {
    use super::{Positions, SPACING};
    use crate::collect::location;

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
