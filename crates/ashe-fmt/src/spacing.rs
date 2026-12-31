//! Whether two tokens on one line are separated by a space.

use ashe_lexer::{TokenKind, lex};

/// A token together with what the parser says of it.
#[derive(Clone, Copy)]
pub(crate) struct Code<'source> {
    pub kind: TokenKind,
    pub text: &'source str,
    pub start: usize,
    /// Opens or closes a generic list.
    pub generic: bool,
}

impl Code<'_> {
    pub fn opens(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace
        )
    }

    pub fn closes(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace
        )
    }

    /// Whether an operator after this token takes it as its left operand.
    pub fn ends_operand(&self) -> bool {
        use TokenKind::*;
        self.closes()
            || matches!(
                self.kind,
                Identifier
                    | IntegerLiteral
                    | FloatLiteral
                    | StringLiteral
                    | CharacterLiteral
                    | True
                    | False
                    | Nil
                    | QuestionMark
            )
            || (self.generic && matches!(self.kind, Greater | ShiftRight))
    }

    /// An operator written between two operands.
    pub fn is_binary(&self) -> bool {
        use TokenKind::*;
        !self.generic
            && matches!(
                self.kind,
                Plus | Minus
                    | Star
                    | Slash
                    | Percent
                    | EqualEqual
                    | NotEqual
                    | Less
                    | LessEqual
                    | Greater
                    | GreaterEqual
                    | AndAnd
                    | OrOr
                    | Or
                    | Otherwise
                    | NilCoalescing
                    | Ampersand
                    | Pipe
                    | Caret
                    | ShiftLeft
                    | ShiftRight
            )
    }
}

/// `before` is the token ahead of `left`; it tells a unary operator apart.
pub(crate) fn space(before: Option<Code<'_>>, left: Code<'_>, right: Code<'_>) -> bool {
    wanted(before, left, right) || would_merge(left, right) || would_make_float(before, left, right)
}

/// `3. 5` is three tokens and `3.5` is one, which no pair of them shows. Where
/// the author kept a number, a dot and a number apart, they stay apart.
/// (`pair.0.1`, written together, stays together.)
fn would_make_float(before: Option<Code<'_>>, left: Code<'_>, right: Code<'_>) -> bool {
    left.kind == TokenKind::Dot
        && right.kind == TokenKind::IntegerLiteral
        && before.is_some_and(|number| {
            number.kind == TokenKind::IntegerLiteral
                && (number.start + number.text.len() < left.start
                    || left.start + left.text.len() < right.start)
        })
}

fn wanted(before: Option<Code<'_>>, left: Code<'_>, right: Code<'_>) -> bool {
    use TokenKind::*;
    if matches!(left.kind, LeftParen | LeftBracket)
        || matches!(right.kind, RightParen | RightBracket)
    {
        return false;
    }
    if left.kind == LeftBrace {
        return right.kind != RightBrace;
    }
    if right.kind == RightBrace {
        return true;
    }
    if matches!(right.kind, Comma | Colon) {
        return false;
    }
    if matches!(left.kind, Comma | Colon) {
        return true;
    }
    if left.kind == At || right.generic || (left.generic && left.kind == Less) {
        return false;
    }
    if left.generic
        && matches!(
            right.kind,
            LeftParen | LeftBracket | QuestionMark | Dot | Greater
        )
    {
        return false;
    }
    if right.kind == QuestionMark || left.kind == Dot {
        return false;
    }
    if matches!(left.kind, RangeHalfOpen | RangeClosed)
        || matches!(right.kind, RangeHalfOpen | RangeClosed)
    {
        return false;
    }
    if right.kind == Dot {
        return !left.ends_operand();
    }
    let unary = matches!(left.kind, Minus | Bang | Tilde)
        && !before.is_some_and(|token| token.ends_operand());
    if unary {
        return false;
    }
    if matches!(right.kind, LeftParen | LeftBracket) {
        // `x: own (Int, Int)`: an ownership word is a plain identifier.
        let ownership = matches!(left.text, "borrow" | "mutable" | "own" | "copy")
            && before.is_some_and(|token| token.kind == Colon || token.text == "borrow");
        return ownership || !left.ends_operand() || left.kind == RightBrace;
    }
    true
}

/// Whether writing the two together would be read as other tokens.
fn would_merge(left: Code<'_>, right: Code<'_>) -> bool {
    let joins = |c: char| c.is_ascii_alphanumeric() || "_<>=!&|.?-+*/".contains(c);
    if !(left.text.ends_with(joins) && right.text.starts_with(joins)) {
        return false;
    }
    let together = [left.text, right.text].concat();
    match lex(&together) {
        Ok(tokens) => {
            !(tokens.len() == 3
                && tokens[0].span.end == left.text.len()
                && tokens[0].kind == left.kind)
        }
        Err(_) => true,
    }
}
