use super::{LexErrorKind, TokenKind, lex};

fn kinds(source: &str) -> Vec<TokenKind> {
    lex(source)
        .expect("source should lex")
        .into_iter()
        .map(|token| token.kind)
        .collect()
}

#[test]
fn lexes_the_initial_program_shape() {
    assert_eq!(
        kinds("fn main() {\n    const version: Float64 = 0.1\n    print(\"Ashe\")\n}"),
        [
            TokenKind::Fn,
            TokenKind::Identifier,
            TokenKind::LeftParen,
            TokenKind::RightParen,
            TokenKind::LeftBrace,
            TokenKind::Const,
            TokenKind::Identifier,
            TokenKind::Colon,
            TokenKind::Identifier,
            TokenKind::Equal,
            TokenKind::FloatLiteral,
            TokenKind::Identifier,
            TokenKind::LeftParen,
            TokenKind::StringLiteral,
            TokenKind::RightParen,
            TokenKind::RightBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_keywords_and_operator_pair() {
    assert_eq!(
        kinds("var ready = true\nreturn false -> nil\nbreak continue let"),
        [
            TokenKind::Var,
            TokenKind::Identifier,
            TokenKind::Equal,
            TokenKind::True,
            TokenKind::Return,
            TokenKind::False,
            TokenKind::Arrow,
            TokenKind::Nil,
            TokenKind::Break,
            TokenKind::Continue,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_async_keyword() {
    assert_eq!(
        kinds("async fn load() { await read() taskgroup {} concurrent {} task {} }"),
        [
            TokenKind::Async,
            TokenKind::Fn,
            TokenKind::Identifier,
            TokenKind::LeftParen,
            TokenKind::RightParen,
            TokenKind::LeftBrace,
            TokenKind::Await,
            TokenKind::Identifier,
            TokenKind::LeftParen,
            TokenKind::RightParen,
            TokenKind::TaskGroup,
            TokenKind::LeftBrace,
            TokenKind::RightBrace,
            TokenKind::Concurrent,
            TokenKind::LeftBrace,
            TokenKind::RightBrace,
            TokenKind::Task,
            TokenKind::LeftBrace,
            TokenKind::RightBrace,
            TokenKind::RightBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_ffi_tokens() {
    assert_eq!(
        kinds("foreign unsafe @export"),
        [
            TokenKind::Foreign,
            TokenKind::Unsafe,
            TokenKind::At,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_symbolic_and_word_operator_spellings() {
    assert_eq!(
        kinds("value ?? fallback value otherwise fallback !ready && left || right or third"),
        [
            TokenKind::Identifier,
            TokenKind::NilCoalescing,
            TokenKind::Identifier,
            TokenKind::Identifier,
            TokenKind::Otherwise,
            TokenKind::Identifier,
            TokenKind::Bang,
            TokenKind::Identifier,
            TokenKind::AndAnd,
            TokenKind::Identifier,
            TokenKind::OrOr,
            TokenKind::Identifier,
            TokenKind::Or,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
    assert_eq!(
        kinds("left & right"),
        [
            TokenKind::Identifier,
            TokenKind::Ampersand,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
    assert_eq!(
        kinds("left | right ^ ~value"),
        [
            TokenKind::Identifier,
            TokenKind::Pipe,
            TokenKind::Identifier,
            TokenKind::Caret,
            TokenKind::Tilde,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_shift_operators_without_splitting_comparisons_or_generics() {
    assert_eq!(
        kinds("a << 2 >> b"),
        [
            TokenKind::Identifier,
            TokenKind::ShiftLeft,
            TokenKind::IntegerLiteral,
            TokenKind::ShiftRight,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
    assert_eq!(
        kinds("a <= b || c >= d"),
        [
            TokenKind::Identifier,
            TokenKind::LessEqual,
            TokenKind::Identifier,
            TokenKind::OrOr,
            TokenKind::Identifier,
            TokenKind::GreaterEqual,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
    // Nested generic closers lex as one `>>`; the parser splits it.
    assert_eq!(
        kinds("Array<Array<Int>>"),
        [
            TokenKind::Identifier,
            TokenKind::Less,
            TokenKind::Identifier,
            TokenKind::Less,
            TokenKind::Identifier,
            TokenKind::ShiftRight,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn keeps_chained_tuple_indices_separate_from_decimal_literals() {
    assert_eq!(
        kinds("pair.0.1 + 2.5"),
        [
            TokenKind::Identifier,
            TokenKind::Dot,
            TokenKind::IntegerLiteral,
            TokenKind::Dot,
            TokenKind::IntegerLiteral,
            TokenKind::Plus,
            TokenKind::FloatLiteral,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_enum_and_switch_keywords() {
    assert_eq!(
        kinds("enum Direction { case north } switch direction { case .north: }"),
        [
            TokenKind::Enum,
            TokenKind::Identifier,
            TokenKind::LeftBrace,
            TokenKind::Case,
            TokenKind::Identifier,
            TokenKind::RightBrace,
            TokenKind::Switch,
            TokenKind::Identifier,
            TokenKind::LeftBrace,
            TokenKind::Case,
            TokenKind::Dot,
            TokenKind::Identifier,
            TokenKind::Colon,
            TokenKind::RightBrace,
            TokenKind::Eof
        ]
    );
}

#[test]
fn recognizes_struct_keyword() {
    assert_eq!(
        kinds("struct Point { x: Int, y: Int }"),
        [
            TokenKind::Struct,
            TokenKind::Identifier,
            TokenKind::LeftBrace,
            TokenKind::Identifier,
            TokenKind::Colon,
            TokenKind::Identifier,
            TokenKind::Comma,
            TokenKind::Identifier,
            TokenKind::Colon,
            TokenKind::Identifier,
            TokenKind::RightBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_typealias_keyword() {
    assert_eq!(
        kinds("typealias UserId = Int"),
        [
            TokenKind::TypeAlias,
            TokenKind::Identifier,
            TokenKind::Equal,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_throw_keyword() {
    assert_eq!(
        kinds("throw Failure.invalid"),
        vec![
            TokenKind::Throw,
            TokenKind::Identifier,
            TokenKind::Dot,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn recognizes_comparison_operators_without_splitting_them() {
    assert_eq!(
        kinds("a < b <= c > d >= e == f != g"),
        [
            TokenKind::Identifier,
            TokenKind::Less,
            TokenKind::Identifier,
            TokenKind::LessEqual,
            TokenKind::Identifier,
            TokenKind::Greater,
            TokenKind::Identifier,
            TokenKind::GreaterEqual,
            TokenKind::Identifier,
            TokenKind::EqualEqual,
            TokenKind::Identifier,
            TokenKind::NotEqual,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn lexes_half_open_and_closed_ranges_as_single_tokens() {
    assert_eq!(
        kinds("for n in 0..<3 { } for n in 3...5 { }"),
        [
            TokenKind::For,
            TokenKind::Identifier,
            TokenKind::In,
            TokenKind::IntegerLiteral,
            TokenKind::RangeHalfOpen,
            TokenKind::IntegerLiteral,
            TokenKind::LeftBrace,
            TokenKind::RightBrace,
            TokenKind::For,
            TokenKind::Identifier,
            TokenKind::In,
            TokenKind::IntegerLiteral,
            TokenKind::RangeClosed,
            TokenKind::IntegerLiteral,
            TokenKind::LeftBrace,
            TokenKind::RightBrace,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn keeps_interpolation_text_inside_an_opaque_string_token() {
    assert_eq!(
        kinds(r#"print("Hello, \(language)!")"#),
        [
            TokenKind::Identifier,
            TokenKind::LeftParen,
            TokenKind::StringLiteral,
            TokenKind::RightParen,
            TokenKind::Eof,
        ]
    );
}

#[test]
fn escaped_quote_does_not_end_string_early() {
    assert_eq!(
        kinds(r#""say \"hi\"""#),
        [TokenKind::StringLiteral, TokenKind::Eof]
    );
}

#[test]
fn skips_line_comments_and_preserves_byte_spans() {
    let tokens = lex("// ignored\nname").expect("source should lex");
    let identifier = tokens[0];
    assert_eq!(identifier.kind, TokenKind::Identifier);
    assert_eq!(identifier.span.start, 11);
    assert_eq!(identifier.span.end, 15);
}

#[test]
fn reports_unexpected_characters_with_line_and_column() {
    let errors = lex("fn main() {\n  §\n}").expect_err("character should be rejected");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].kind, LexErrorKind::UnexpectedCharacter('§'));
    assert_eq!((errors[0].line, errors[0].column), (2, 3));
    assert_eq!((errors[0].span.start, errors[0].span.end), (14, 16));
}

#[test]
fn reports_unterminated_string_at_its_start() {
    let errors = lex("\n  \"unfinished").expect_err("string should be rejected");
    assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
    assert_eq!((errors[0].line, errors[0].column), (2, 3));
}

#[test]
fn rejects_multiline_strings_even_after_a_backslash() {
    let errors = lex("\"first\\\nsecond\"").expect_err("multiline string is not in this slice");
    assert_eq!(errors[0].kind, LexErrorKind::UnterminatedString);
}

#[test]
fn lexes_triple_quoted_strings_across_lines() {
    assert_eq!(
        kinds("\"\"\"first\nsecond\"\"\""),
        [TokenKind::StringLiteral, TokenKind::Eof]
    );
}

#[test]
fn lexes_percent_as_the_remainder_operator_token() {
    assert_eq!(
        kinds("a % b"),
        [
            TokenKind::Identifier,
            TokenKind::Percent,
            TokenKind::Identifier,
            TokenKind::Eof,
        ]
    );
}
