use std::sync::Arc;

pub(super) const INDEX_AFTER_ERRORS: usize = 512;

#[derive(Clone, Debug)]
pub(super) struct SourceLineIndex(Arc<[usize]>);

impl SourceLineIndex {
    pub(super) fn new(source: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(offset, _)| offset + 1))
            .collect::<Vec<_>>();
        Self(starts.into())
    }

    pub(super) fn position(&self, source: &str, offset: usize) -> (usize, usize) {
        let offset = offset.min(source.len());
        let line_index = self.0.partition_point(|start| *start <= offset) - 1;
        let column = source[self.0[line_index]..offset].chars().count() + 1;
        (line_index + 1, column)
    }
}

pub(super) fn position(source: &str, offset: usize) -> (usize, usize) {
    let prefix = &source[..offset.min(source.len())];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(1, |line| line.chars().count() + 1);
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::SourceLineIndex;

    fn previous_position(source: &str, offset: usize) -> (usize, usize) {
        let prefix = &source[..offset.min(source.len())];
        let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
        let column = prefix
            .rsplit('\n')
            .next()
            .map_or(1, |line| line.chars().count() + 1);
        (line, column)
    }

    #[test]
    fn indexed_positions_match_previous_ascii_and_unicode_behavior() {
        for source in ["", "one\ntwo", "a\nñ🙂\nlast\n"] {
            let index = SourceLineIndex::new(source);
            for (offset, _) in source
                .char_indices()
                .chain(std::iter::once((source.len(), ' ')))
            {
                assert_eq!(
                    index.position(source, offset),
                    previous_position(source, offset),
                    "source={source:?}, offset={offset}"
                );
            }
        }
    }
}
