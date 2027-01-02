//! The original G1 of a G1-complete text: without the `;` and `` ` `` that
//! G1-complete adds. G1 has no decoder; `measure_codec.py` counts its size.
//!
//! `original_g1 FILE.g1c`, to stdout.

use ashe_lexer::{PieceKind, lex_lossless};

/// Only those two, as pieces of the lexer: inside a literal or a comment they
/// are text.
fn original(agent: &str) -> String {
    lex_lossless(agent)
        .pieces()
        .iter()
        .filter(|piece| {
            let text = &agent[piece.span.start..piece.span.end];
            piece.kind != PieceKind::Error || !matches!(text, ";" | "`")
        })
        .map(|piece| &agent[piece.span.start..piece.span.end])
        .collect()
}

fn main() -> std::io::Result<()> {
    let path = std::env::args()
        .nth(1)
        .expect("usage: original_g1 FILE.g1c");
    print!("{}", original(&std::fs::read_to_string(path)?));
    Ok(())
}

#[test]
fn literals_and_comments_keep_their_characters() {
    let agent = "f main(){c x=';' c y='`';`c=\"\\(g(\";\"))`\"}//;`";
    let stripped = "f main(){c x=';' c y='`'c=\"\\(g(\";\"))`\"}//;`";
    assert_eq!(original(agent), stripped);
}
