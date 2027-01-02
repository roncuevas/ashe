//! G1-complete (`docs/AI_NATIVE_AI5_2C_DESIGN.md`, section 3.2): the spellings,
//! and what a spelling means where it stands.
//!
//! The encoder and the decoder ask the same [`State`], so they cannot disagree.
//! It keeps the open braces and their kind, whether it is in a signature, the
//! depth of generic angles there, the previous token and the name of the
//! top-level declaration it is in. It parses nothing.

use ashe_lexer::TokenKind;

/// How the form writes a token of this kind, if not as Ashe does. Exhaustive,
/// so a new token kind does not compile until it has a rule.
pub(crate) fn spelling(kind: TokenKind) -> Option<&'static str> {
    use TokenKind::*;
    match kind {
        Fn => Some("f"),
        Enum => Some("E"),
        Throws => Some("!"),
        Arrow => Some(">"),
        If => Some("?"),
        Throw => Some("^"),
        Return => Some("<"),
        Do => Some("d"),
        Const => Some("c"),
        Try => Some("$"),
        Catch => Some("k"),
        Async | Await | TaskGroup | Concurrent | Task | Foreign | Unsafe | At | Struct
        | Protocol | TypeAlias | Import | Private | Package | Public | Case | Switch | Var
        | Else | While | For | In | Break | Continue | True | False | Nil | Or | Otherwise
        | Identifier | IntegerLiteral | FloatLiteral | StringLiteral | CharacterLiteral
        | LeftParen | RightParen | LeftBracket | RightBracket | LeftBrace | RightBrace | Colon
        | Less | LessEqual | Greater | GreaterEqual | Comma | Dot | RangeHalfOpen | RangeClosed
        | Equal | EqualEqual | NotEqual | Bang | AndAnd | Ampersand | OrOr | Pipe | Caret
        | Tilde | ShiftLeft | ShiftRight | QuestionMark | NilCoalescing | Plus | Minus | Star
        | Slash | Percent | Eof => None,
    }
}

/// The identifiers the form also uses as keywords.
pub(crate) fn reserved(word: &str) -> bool {
    matches!(word, "E" | "f" | "c" | "d" | "k")
}

/// Whether an expression can end with a token of this kind.
fn ends_operand(kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        kind,
        Identifier
            | IntegerLiteral
            | FloatLiteral
            | StringLiteral
            | CharacterLiteral
            | True
            | False
            | Nil
            | RightParen
            | RightBracket
    )
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Brace {
    Block,
    Do,
    Switch,
    Unsafe,
    Enum,
    /// The body of a `struct` or `protocol`.
    Fields,
    Foreign,
}

impl Brace {
    fn holds_statements(self) -> bool {
        matches!(self, Self::Block | Self::Do | Self::Switch | Self::Unsafe)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Previous {
    Start,
    /// `;`
    Separator,
    /// The `:` of a switch label.
    Label,
    Closed(Brace),
    Token(TokenKind),
}

/// The token after the one being read, as far as a rule looks.
#[derive(Clone, Copy)]
pub(crate) struct Next {
    /// It is an identifier as the lexer reads it.
    pub word: bool,
    pub colon: bool,
}

pub(crate) struct State {
    /// Each open brace, and the parentheses open where it was.
    braces: Vec<(Brace, usize)>,
    parens: usize,
    /// The kind of the next `{`.
    pending: Option<Brace>,
    /// In a signature, the depth of generic angles.
    signature: Option<usize>,
    /// A `case` or `default` of a switch waits for its `:`.
    label: bool,
    previous: Previous,
    /// The name of the last top-level declaration whose body is not closed.
    name: Option<String>,
    /// That name, once its body has just closed.
    closed: Option<String>,
}

impl State {
    pub fn new() -> Self {
        Self {
            braces: Vec::new(),
            parens: 0,
            pending: None,
            signature: None,
            label: false,
            previous: Previous::Start,
            name: None,
            closed: None,
        }
    }

    fn inside(&self) -> Option<Brace> {
        self.braces.last().map(|(brace, _)| *brace)
    }

    /// Where `<`, `^` and `?` are `return`, `throw` and `if`.
    fn keyword_boundary(&self) -> bool {
        self.inside().is_some_and(Brace::holds_statements)
            && match self.previous {
                Previous::Token(kind) => kind == TokenKind::LeftBrace,
                Previous::Closed(brace) => brace != Brace::Unsafe,
                Previous::Separator | Previous::Label => true,
                Previous::Start => false,
            }
    }

    /// Where `c` and `d` are `const` and `do`.
    fn statement_position(&self) -> bool {
        self.inside().is_some_and(Brace::holds_statements)
            && (self.keyword_boundary()
                || match self.previous {
                    Previous::Closed(brace) => brace == Brace::Unsafe,
                    Previous::Token(kind) => ends_operand(kind) || kind == TokenKind::Async,
                    _ => false,
                })
    }

    /// Where `E` and `f` are `enum` and `fn`.
    fn declaration_position(&self) -> bool {
        use TokenKind::*;
        matches!(self.inside(), None | Some(Brace::Foreign))
            && self.parens == 0
            && match self.previous {
                Previous::Start | Previous::Separator | Previous::Label | Previous::Closed(_) => {
                    true
                }
                Previous::Token(kind) => {
                    ends_operand(kind)
                        || matches!(
                            kind,
                            LeftBrace
                                | QuestionMark
                                | Greater
                                | ShiftRight
                                | Async
                                | Public
                                | Private
                                | Package
                                | Unsafe
                        )
                }
            }
    }

    /// What the lexed token `kind`, written `text`, stands for here: one token,
    /// or two when the lexer joined an arrow to what stands beside it.
    pub fn read(&self, kind: TokenKind, text: &str, next: Next) -> (TokenKind, Option<TokenKind>) {
        use TokenKind::*;
        let signature = self.signature.filter(|_| self.parens == 0);
        let one = |kind| (kind, None);
        match (kind, text) {
            (Identifier, "f") if next.word && self.declaration_position() => one(Fn),
            (Identifier, "E") if next.word && self.declaration_position() => one(Enum),
            (Identifier, "c") if next.word && self.previous == Previous::Token(If) => one(Const),
            (Identifier, "c") if self.statement_position() => one(Const),
            (Identifier, "d") if self.statement_position() => one(Do),
            (Identifier, "k") if self.previous == Previous::Closed(Brace::Do) => one(Catch),
            (Less, _) if self.keyword_boundary() => one(Return),
            (Caret, _) if self.keyword_boundary() => one(Throw),
            (QuestionMark, _) if self.keyword_boundary() => one(If),
            (Bang, _) if signature == Some(0) && self.previous == Previous::Token(RightParen) => {
                one(Throws)
            }
            (Greater, _) if signature == Some(0) => one(Arrow),
            (ShiftRight, _) if signature == Some(1) => (Greater, Some(Arrow)),
            (GreaterEqual, _) if signature == Some(1) => (Greater, Some(Equal)),
            _ => one(kind),
        }
    }

    /// Takes the `;` of the form.
    pub fn separator(&mut self) {
        self.previous = Previous::Separator;
    }

    /// The name that closes the declaration whose body the last `}` closed
    /// (G1.1-E). A `foreign` block and an expression body have none.
    pub fn take_closer(&mut self) -> Option<String> {
        self.closed.take()
    }

    /// The declaration whose body is still open.
    pub fn open_declaration(&self) -> Option<&str> {
        self.name.as_deref().filter(|_| !self.braces.is_empty())
    }

    /// Takes an Ashe token.
    pub fn advance(&mut self, kind: TokenKind, text: &str, next: Next) {
        use TokenKind::*;
        let mut previous = Previous::Token(kind);
        match kind {
            LeftParen | LeftBracket => self.parens += 1,
            RightParen | RightBracket => self.parens = self.parens.saturating_sub(1),
            Enum => self.pending = Some(Brace::Enum),
            Struct | Protocol => self.pending = Some(Brace::Fields),
            Foreign => self.pending = Some(Brace::Foreign),
            Switch => self.pending = Some(Brace::Switch),
            Fn => self.signature = Some(0),
            LeftBrace => {
                let brace = match self.previous {
                    Previous::Token(Unsafe) => Brace::Unsafe,
                    Previous::Token(Do) => Brace::Do,
                    _ => self.pending.take().unwrap_or(Brace::Block),
                };
                self.braces.push((brace, self.parens));
                self.parens = 0;
                self.signature = None;
            }
            RightBrace => {
                if let Some((brace, parens)) = self.braces.pop() {
                    self.parens = parens;
                    previous = Previous::Closed(brace);
                    let body = matches!(brace, Brace::Block | Brace::Enum | Brace::Fields);
                    if body && self.braces.is_empty() {
                        self.closed = self.name.take();
                    }
                }
                self.signature = None;
            }
            Less => self.signature = self.signature.map(|depth| depth + 1),
            Greater => self.signature = self.signature.map(|depth| depth.saturating_sub(1)),
            ShiftRight => self.signature = self.signature.map(|depth| depth.saturating_sub(2)),
            // The body of an expression function.
            Equal if self.signature == Some(0) && self.parens == 0 => self.signature = None,
            Case if self.inside() == Some(Brace::Switch) => self.label = true,
            Identifier
                if text == "default" && next.colon && self.inside() == Some(Brace::Switch) =>
            {
                self.label = true;
            }
            Colon if self.label && self.parens == 0 => {
                self.label = false;
                previous = Previous::Label;
            }
            Identifier
                if self.braces.is_empty()
                    && matches!(
                        self.previous,
                        Previous::Token(Fn | Enum | Struct | Protocol)
                    ) =>
            {
                self.name = Some(text.to_owned());
            }
            _ => {}
        }
        self.previous = previous;
    }

    /// Whether an arrow or `=` may touch the `>` before it: the two are read
    /// apart although the lexer joins them.
    pub fn joins_generic_close(&self, kind: TokenKind) -> bool {
        matches!(kind, TokenKind::Arrow | TokenKind::Equal)
            && self.signature == Some(0)
            && self.parens == 0
            && self.previous == Previous::Token(TokenKind::Greater)
    }

    /// Whether an identifier here is the name of an enum case, which is written
    /// without `case`.
    pub fn bare_case(&self) -> bool {
        self.inside() == Some(Brace::Enum) && self.parens == 0
    }

    pub fn follows_case(&self) -> bool {
        self.previous == Previous::Token(TokenKind::Case)
    }
}
