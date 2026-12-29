#![no_main]

use ashe_lexer::{PieceKind, TokenKind, lex, lex_lossless};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let source = String::from_utf8_lossy(bytes);
    let tokens = lex(&source);
    let lossless = lex_lossless(&source);

    // Every byte is in exactly one non-empty piece.
    let mut at = 0;
    for piece in lossless.pieces() {
        assert_eq!(piece.span.start, at);
        assert!(piece.span.end > at);
        assert!(lossless.text(piece.span).is_some());
        at = piece.span.end;
    }
    assert_eq!(at, source.len());

    // The same tokens or the same errors as `lex`.
    match tokens {
        Ok(tokens) => {
            assert!(lossless.errors().is_empty());
            let mut expected = tokens.iter().filter(|token| token.kind != TokenKind::Eof);
            for piece in lossless.pieces() {
                assert_ne!(piece.kind, PieceKind::Error);
                if let PieceKind::Token(kind) = piece.kind {
                    let token = expected.next().expect("a token for each piece");
                    assert_eq!((token.kind, token.span), (kind, piece.span));
                }
            }
            assert!(expected.next().is_none());
        }
        Err(errors) => assert_eq!(lossless.errors(), errors),
    }
});
