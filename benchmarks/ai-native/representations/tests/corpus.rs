//! Q1, Q3 and Q5 over every `.ashe` file of the repository.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ashe_lexer::{TokenKind, lex};
use ashe_parser::{NodeIndex, NodeKind};
use ashe_representations::{Refusal, check, compact, print};

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                files(&path, found);
            }
        } else if name.ends_with(".ashe") {
            found.push(path);
        }
    }
}

/// The sources the parser accepts, the written cases included.
fn corpus() -> Vec<(String, String)> {
    let mut paths = Vec::new();
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."),
        &mut paths,
    );
    paths.sort();
    paths
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            ashe_parser::parse(&text).ok()?;
            Some((path.display().to_string(), text))
        })
        .collect()
}

#[test]
fn every_source_converts_both_ways() {
    let corpus = corpus();
    assert!(corpus.len() >= 90, "only {} sources found", corpus.len());
    for (path, text) in corpus {
        let fail = |step: &str, error: Refusal| -> String { panic!("{path}: {step}: {error}") };
        let printed = print(&text).unwrap_or_else(|e| fail("print", e));
        let small = compact(&text).unwrap_or_else(|e| fail("compact", e));
        check(&small, &printed).unwrap_or_else(|e| panic!("{path}: {e}"));
        // The layout of the input does not matter.
        let from_small = print(&small).unwrap_or_else(|e| fail("print compact", e));
        assert_eq!(from_small, printed, "{path}: layout dependent");
        // Every token apart. Comments are tied to their line, so without any.
        let (_, index) = NodeIndex::parse(&text).unwrap();
        if index.comments().is_empty() {
            let apart: Vec<&str> = lex(&text)
                .unwrap()
                .iter()
                .map(|token| &text[token.span.start..token.span.end])
                .collect();
            let apart = apart.join(" ");
            let spread = print(&apart).unwrap_or_else(|e| fail("print apart", e));
            assert_eq!(spread, printed, "{path}: depends on spacing");
            assert_eq!(
                compact(&apart).unwrap(),
                small,
                "{path}: depends on spacing"
            );
        }
        assert_eq!(print(&printed).unwrap(), printed, "{path}: not idempotent");
        assert_eq!(print(&text).unwrap(), printed, "{path}: not deterministic");
        assert_eq!(
            ashe_fmt::format(&printed).unwrap(),
            printed,
            "{path}: fmt changes it"
        );
        // Agent form to human and back gives the same bytes.
        assert_eq!(compact(&printed).unwrap(), small, "{path}: compact differs");
        assert_eq!(
            compact(&small).unwrap(),
            small,
            "{path}: compact not stable"
        );
    }
}

macro_rules! node_kinds {
    ($($kind:ident)*) => {{
        // Exhaustive, so a new node kind does not compile until listed.
        fn name(kind: NodeKind) -> &'static str {
            match kind {
                $(NodeKind::$kind => stringify!($kind),)*
                // Never a node of the index.
                NodeKind::Token => "Token",
            }
        }
        (name as fn(NodeKind) -> &'static str, vec![$(stringify!($kind)),*])
    }};
}

macro_rules! token_kinds {
    ($($kind:ident)*) => {{
        // Exhaustive, so a new token kind does not compile until listed.
        fn name(kind: TokenKind) -> &'static str {
            match kind {
                $(TokenKind::$kind => stringify!($kind),)*
                TokenKind::Eof => "Eof",
            }
        }
        (name as fn(TokenKind) -> &'static str, vec![$(stringify!($kind)),*])
    }};
}

#[test]
fn every_node_and_token_kind_is_converted() {
    let (name, expected) = token_kinds!(
        Async Await TaskGroup Concurrent Task Foreign Unsafe At Fn Enum Struct Protocol TypeAlias
        Import Private Package Public Case Switch Const Var Return Throw If Else While For In Break
        Continue Do Catch Throws Try True False Nil Or Otherwise Identifier IntegerLiteral
        FloatLiteral StringLiteral CharacterLiteral LeftParen RightParen LeftBracket RightBracket
        LeftBrace RightBrace Colon Less LessEqual Greater GreaterEqual Comma Dot RangeHalfOpen
        RangeClosed Equal EqualEqual NotEqual Bang AndAnd Ampersand OrOr Pipe Caret Tilde
        ShiftLeft ShiftRight QuestionMark NilCoalescing Plus Minus Star Slash Percent Arrow
    );
    let (node, node_kinds) = node_kinds!(
        Program Import ForeignBlock ForeignFunction ExportAttribute Function Parameter
        TypeParameter TypeAlias Protocol Requirement Enum EnumCase Struct Field Type Block
        SyntheticBlock Binding Pattern Assignment Return SyntheticReturn Throw If IfLet While
        DoWhile ForRange ForCollection Break Continue DoCatch TaskGroup Task Switch SwitchCase
        CaseBody ExpressionStatement Expression Argument FieldValue
    );
    let mut nodes = HashSet::new();
    let mut tokens = HashSet::new();
    let mut sources: Vec<String> = corpus().into_iter().map(|(_, text)| text).collect();
    sources.push(include_str!("cases.ashe").to_owned());
    for text in &sources {
        let (_, index) = NodeIndex::parse(text).unwrap();
        nodes.extend(index.nodes().iter().map(|found| node(found.kind)));
        tokens.extend(lex(text).unwrap().iter().map(|token| name(token.kind)));
    }
    let missing: Vec<_> = expected.iter().filter(|k| !tokens.contains(*k)).collect();
    assert!(
        missing.is_empty(),
        "token kinds never converted: {missing:?}"
    );
    let missing: Vec<_> = node_kinds.iter().filter(|k| !nodes.contains(*k)).collect();
    assert!(
        missing.is_empty(),
        "node kinds never converted: {missing:?}"
    );
}
