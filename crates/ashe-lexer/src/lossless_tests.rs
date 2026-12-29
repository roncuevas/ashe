use super::*;

/// Every byte in exactly one non-empty piece, and agreement with `lex`.
pub(crate) fn assert_accounted(source: &str) {
    let lossless = lex_lossless(source);
    let mut at = 0;
    let mut rebuilt = String::new();
    for piece in lossless.pieces() {
        assert_eq!(piece.span.start, at, "a gap or overlap in {source:?}");
        assert!(piece.span.end > piece.span.start, "empty in {source:?}");
        at = piece.span.end;
        rebuilt.push_str(lossless.text(piece.span).expect("on char boundaries"));
    }
    assert_eq!(rebuilt, source);
    let tokens: Vec<Token> = lossless
        .pieces()
        .iter()
        .filter_map(|piece| match piece.kind {
            PieceKind::Token(kind) => Some(Token {
                kind,
                span: piece.span,
            }),
            _ => None,
        })
        .collect();
    match lex(source) {
        Ok(mut expected) => {
            assert_eq!(expected.pop().map(|eof| eof.kind), Some(TokenKind::Eof));
            assert_eq!(tokens, expected, "{source:?}");
            assert!(lossless.errors().is_empty());
            assert!(
                lossless.pieces().iter().all(|p| p.kind != PieceKind::Error),
                "an error piece in valid {source:?}"
            );
        }
        Err(errors) => assert_eq!(lossless.errors(), errors, "{source:?}"),
    }
    assert_eq!(lossless, lex_lossless(source), "not deterministic");
}

fn pieces(source: &str) -> Vec<(PieceKind, &str)> {
    let lossless = lex_lossless(source);
    lossless
        .pieces()
        .iter()
        .map(|piece| (piece.kind, lossless.text(piece.span).expect("in range")))
        .collect()
}

#[test]
fn trivia_delimiters_literals_and_escapes_are_kept_as_written() {
    use PieceKind::{Comment, LineBreak, Token, Whitespace};
    use TokenKind::{Const, Equal, Identifier, StringLiteral};
    let source = "\tconst é\u{a0}= \"a\\n\\(b /* */)\" // ño\r\n\n";
    // `é` is not an identifier character, so it is an error of its own.
    assert_eq!(
        pieces(source),
        [
            (Whitespace, "\t"),
            (Token(Const), "const"),
            (Whitespace, " "),
            (PieceKind::Error, "é"),
            (Whitespace, "\u{a0}"),
            (Token(Equal), "="),
            (Whitespace, " "),
            (Token(StringLiteral), "\"a\\n\\(b /* */)\""),
            (Whitespace, " "),
            (Comment, "// ño"),
            (LineBreak, "\r\n"),
            (LineBreak, "\n"),
        ]
    );
    assert_eq!(
        pieces("x='\\''")[..],
        [
            (Token(Identifier), "x"),
            (Token(Equal), "="),
            (Token(TokenKind::CharacterLiteral), "'\\''"),
        ]
    );
}

#[test]
fn line_endings_and_the_edges_of_a_file() {
    use PieceKind::{Comment, LineBreak, Whitespace};
    assert!(pieces("").is_empty());
    assert_eq!(pieces("//"), [(Comment, "//")]);
    // A lone `\r` is whitespace, and part of a comment that it does not end.
    assert_eq!(pieces("\r"), [(Whitespace, "\r")]);
    assert_eq!(pieces("//a\rb\n"), [(Comment, "//a\rb"), (LineBreak, "\n")]);
    assert_eq!(pieces("//a\r"), [(Comment, "//a\r")]);
    assert_eq!(
        pieces(" \r\r\n "),
        [(Whitespace, " \r"), (LineBreak, "\r\n"), (Whitespace, " ")]
    );
}

#[test]
fn invalid_input_is_accounted_for_too() {
    for source in [
        "§",
        "a § b §§",
        "\"open",
        "\"open\nfn",
        "'x",
        "'\n'",
        "\"\"\"never closed",
        "\"\\(",
        "\"\\( // )\n x",
        "a \"\\(f(\"b\")\" c",
        "\u{feff}fn main() {}",
        "// ok\n§ // after\r\n'",
    ] {
        assert!(!lex_lossless(source).errors().is_empty(), "{source:?}");
        assert_accounted(source);
    }
}

/// Text made of the fragments that change what the lexer does, in every order a
/// seeded generator reaches.
#[test]
fn any_mix_of_fragments_is_accounted_for() {
    const FRAGMENTS: [&str; 32] = [
        " ", "\t", "\n", "\r", "\r\n", "//", "/", "\"", "\"\"\"", "'", "\\", "\\(", "(", ")", "{",
        "}", "<", ">", "=", ".", "..<", "-", "a", "fn", "1", "é", "§", "\u{a0}", "\u{2028}",
        "\u{feff}", "😀", "?",
    ];
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    };
    for _ in 0..20_000 {
        let source: String = (0..next(24))
            .map(|_| FRAGMENTS[next(FRAGMENTS.len())])
            .collect();
        assert_accounted(&source);
    }
}

#[test]
fn a_span_that_is_not_in_the_source_has_no_text() {
    let lossless = lex_lossless("é");
    for span in [
        Span { start: 1, end: 2 },
        Span { start: 0, end: 9 },
        Span { start: 2, end: 0 },
        Span {
            start: usize::MAX,
            end: usize::MAX,
        },
    ] {
        assert_eq!(lossless.text(span), None, "{span:?}");
    }
}

/// Every `.ashe` file of the repository, in LF and CRLF.
#[test]
fn every_source_file_of_the_repository_round_trips() {
    fn visit(directory: &std::path::Path, count: &mut usize) {
        for entry in std::fs::read_dir(directory).expect("read directory") {
            let path = entry.expect("entry").path();
            let name = path.file_name().and_then(|name| name.to_str());
            if path.is_dir() {
                if !name.is_some_and(|name| name == "target" || name.starts_with('.')) {
                    visit(&path, count);
                }
            } else if path
                .extension()
                .is_some_and(|extension| extension == "ashe")
            {
                let source = std::fs::read_to_string(&path).expect("read source");
                assert_accounted(&source);
                assert_accounted(&source.replace('\n', "\r\n"));
                *count += 1;
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // A packaged crate has no repository around it.
    if root.join("benchmarks").is_dir() {
        let mut count = 0;
        visit(&root, &mut count);
        assert!(count > 50, "only {count} files");
    }
}
