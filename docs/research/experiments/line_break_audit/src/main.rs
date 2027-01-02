use ashe_lexer::{TokenKind as K, lex};
use ashe_parser::parse_with_roles;

fn ends_expr(k: K) -> bool {
    matches!(
        k,
        K::Identifier
            | K::IntegerLiteral
            | K::FloatLiteral
            | K::StringLiteral
            | K::CharacterLiteral
            | K::True
            | K::False
            | K::Nil
            | K::RightParen
            | K::RightBracket
            | K::RightBrace
            | K::QuestionMark
    )
}
fn binary(k: K) -> bool {
    matches!(
        k,
        K::Plus
            | K::Minus
            | K::Star
            | K::Slash
            | K::Percent
            | K::EqualEqual
            | K::NotEqual
            | K::Less
            | K::LessEqual
            | K::Greater
            | K::GreaterEqual
            | K::AndAnd
            | K::OrOr
            | K::Or
            | K::Otherwise
            | K::NilCoalescing
            | K::RangeHalfOpen
            | K::RangeClosed
            | K::Equal
            | K::Ampersand
            | K::Pipe
            | K::Caret
            | K::ShiftLeft
            | K::ShiftRight
    )
}

fn main() {
    let (mut parsed, mut skipped, mut breaks) = (0, 0, 0);
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path).unwrap();
        let (Ok((_, roles)), Ok(tokens)) = (parse_with_roles(&source), lex(&source)) else {
            skipped += 1;
            continue;
        };
        parsed += 1;
        let mut open: Vec<K> = Vec::new();
        for i in 0..tokens.len() {
            let cur = tokens[i];
            if cur.kind == K::Eof {
                break;
            }
            let generic = roles.generic_angles.contains(&cur.span.start);
            if i > 0 && source[tokens[i - 1].span.end..cur.span.start].contains('\n') {
                breaks += 1;
                let prev = tokens[i - 1];
                let prev_generic = roles.generic_angles.contains(&prev.span.start);
                let in_paren = open.last() == Some(&K::LeftParen);
                let line = source[..cur.span.start].matches('\n').count() + 1;
                let text = source[cur.span.start..].lines().next().unwrap_or("");
                let hit = |rule: &str| println!("{rule}\t{path}:{line}\t{text}");
                if binary(prev.kind) && !prev_generic && !in_paren {
                    hit("op-at-end");
                }
                if binary(cur.kind) && !generic && !in_paren && ends_expr(prev.kind) {
                    hit("op-at-start");
                }
                if matches!(cur.kind, K::LeftParen | K::LeftBracket)
                    && (ends_expr(prev.kind) || prev_generic)
                {
                    hit("open-at-start");
                }
                if prev.kind == K::Return && !matches!(cur.kind, K::RightBrace | K::Case) {
                    hit("return-break");
                }
            }
            match cur.kind {
                K::LeftParen | K::LeftBracket | K::LeftBrace => open.push(cur.kind),
                K::RightParen | K::RightBracket | K::RightBrace => {
                    open.pop();
                }
                _ => {}
            }
        }
    }
    println!("parsed={parsed} not_parsed={skipped} line_breaks={breaks}");
}
