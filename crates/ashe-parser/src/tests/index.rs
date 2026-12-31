use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ashe_ast::NodeKind;
use ashe_lexer::{PieceKind, TokenKind, lex, lex_lossless};

use super::*;
use crate::{NameRole, parse, parse_with_names};

/// Words the parser reads as identifiers that are not names.
const CONTEXTUAL: [&str; 10] = [
    "_", "abi", "borrow", "copy", "export", "from", "get", "mutable", "name", "own",
];

/// What holds for every file the index accepts.
fn check(source: &str) -> usize {
    let (program, index) = NodeIndex::parse(source).expect("parses");
    assert_eq!(program, parse(source).expect("parses"), "another program");
    // The names a load records are the index's, in the same order.
    let (named, names) = parse_with_names(source).expect("parses");
    assert_eq!(named, program, "another program");
    assert_eq!(names, index.names(), "other names in {source:?}");

    let tokens = lex(source).expect("lexes");
    let starts: HashSet<usize> = tokens.iter().map(|token| token.span.start).collect();
    let mut ends: HashSet<usize> = tokens.iter().map(|token| token.span.end).collect();
    // A generic list closed by the first half of `>>` ends inside that token.
    ends.extend(
        tokens
            .iter()
            .filter(|token| token.kind == TokenKind::ShiftRight)
            .map(|token| token.span.start + 1),
    );
    let nodes = index.nodes();
    assert_eq!(nodes[0].kind, NodeKind::Program);
    let mut end_of_sibling = vec![0; nodes.len()];
    for (at, node) in nodes.iter().enumerate().skip(1) {
        let parent = node.parent.expect("only the root has no parent").index();
        let outer = nodes[parent].range;
        assert!(parent < at);
        assert!(
            outer.start <= node.range.start && node.range.end <= outer.end,
            "{node:?} leaves {outer:?} in {source:?}"
        );
        assert!(
            end_of_sibling[parent] <= node.range.start,
            "{node:?} crosses a sibling in {source:?}"
        );
        end_of_sibling[parent] = node.range.end;
        if node.text != NodeText::Interpolated {
            assert!(
                starts.contains(&node.range.start) && ends.contains(&node.range.end),
                "{node:?} is off token bounds in {source:?}"
            );
        }
    }

    for pair in index.names().windows(2) {
        assert!(pair[0].span.end <= pair[1].span.start, "names overlap");
    }
    let named: HashSet<usize> = index.names().iter().map(|name| name.span.start).collect();
    for token in &tokens {
        let text = &source[token.span.start..token.span.end];
        assert!(
            token.kind != TokenKind::Identifier
                || named.contains(&token.span.start)
                || CONTEXTUAL.contains(&text)
                || text == "default",
            "the name `{text}` at {} is not recorded in {source:?}",
            token.span.start
        );
    }

    let comments = lex_lossless(source)
        .pieces()
        .iter()
        .filter(|piece| piece.kind == PieceKind::Comment)
        .count();
    assert_eq!(index.comments().len(), comments);
    nodes.len()
}

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() != "target" {
                files(&path, found);
            }
        } else if path.extension().is_some_and(|found| found == "ashe") {
            found.push(path);
        }
    }
}

#[test]
fn every_repository_file_that_parses_holds_the_invariants() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("examples").is_dir() {
        return; // A packaged crate has no repository around it.
    }
    let mut found = Vec::new();
    files(&root, &mut found);
    let mut checked = 0;
    for path in found {
        let source = std::fs::read_to_string(&path).expect("readable");
        if parse(&source).is_ok() {
            check(&source);
            checked += 1;
        }
    }
    assert!(checked >= 90, "only {checked} files were checked");
}

const RICH: &str = r#"// File header — ñandú 🦀.

import App.Core.Types // trailing import

// Leading alias.
public typealias Pair = (Int, Int)?

protocol Named { var name: String { get } }

struct Box<T: Named & Printable, U>: Named, Printable {
    name: String, // the name
    value: T,
    other: List<List<U>>
}

public enum Shape<T> {
    case circle(T) // round
    // Above square.
    case square((Int, Int))
}

foreign "c" from "m" {
    async fn abs_value(value: Int) -> Int
}

@export(abi: "c", name: "área_total")
public async fn total<T: Named>(label other: own T, x: borrow mutable Int, _ y: copy Int) throws Error -> Int {
    const (a, _) = pair // tuple
    var nandu = "é \(total(label: a, x: (a)) + [1, 2][0]) ü 🦀"
    async const child = work(x: x)
    if const found = lookup(Box(name: "n", value: 1, other: [])) { print(found) } else { return 0 }
    switch shape {
    case .circle(radius): // circle
        total = radius.value.0
    case _:
        print(((x)) * -y) /* not a comment */ (y)
    // dangling
    }
    for item in 0..<10 { continue }
    for item in items { break }
    while ok { x = try risky() }
    do { throw Error.bad } catch failure { print(failure) }
    do { x = 1 } while x < 3
    taskgroup { task { await work(x: unsafe { raw() }) } }
    return call(a, // first
        b)
}

private fn double(x: Int) -> Int = x * 2
"#;

#[test]
fn a_file_with_every_shape_holds_the_invariants_with_both_line_breaks() {
    let source = RICH.replace("/* not a comment */", "/ 2 *");
    let nodes = check(&source);
    assert_eq!(check(&source.replace('\n', "\r\n")), nodes);
}

fn ranges(source: &str, kind: NodeKind) -> Vec<&str> {
    let (_, index) = NodeIndex::parse(source).expect("parses");
    index
        .nodes()
        .iter()
        .filter(|node| node.kind == kind)
        .map(|node| index.text(node.range))
        .collect()
}

#[test]
fn ranges_take_in_what_the_spans_leave_out() {
    let source = "@export(abi: \"c\", name: \"f\")\npublic fn f() {}\n\
                  package struct S<T: A & B> { v: T }\nprivate typealias N = Int";
    assert!(ranges(source, NodeKind::Function)[0].starts_with("@export"));
    assert!(ranges(source, NodeKind::Struct)[0].starts_with("package struct"));
    assert_eq!(
        ranges(source, NodeKind::TypeAlias),
        ["private typealias N = Int"]
    );
    assert_eq!(ranges(source, NodeKind::TypeParameter), ["T: A & B"]);

    let source = "fn f() { switch e {\n case .a(x): g(x) // c\n\n default: h()\n } }";
    assert_eq!(
        ranges(source, NodeKind::SwitchCase),
        ["case .a(x): g(x)", "default: h()"]
    );
    assert_eq!(ranges(source, NodeKind::CaseBody), [": g(x)", ": h()"]);
    let empty = "fn f() { switch e { case .a: case .b: g() } }";
    assert_eq!(ranges(empty, NodeKind::CaseBody), [":", ": g()"]);
}

#[test]
fn synthetic_parenthesized_and_interpolated_nodes_say_so() {
    let (_, index) = NodeIndex::parse("fn f(x: Int) -> Int = (x)").expect("parses");
    let shared: Vec<_> = index
        .nodes()
        .iter()
        .filter(|node| index.text(node.range) == "(x)")
        .map(|node| (node.kind, node.text, node.parenthesized))
        .collect();
    assert_eq!(
        shared,
        [
            (NodeKind::SyntheticBlock, NodeText::Synthetic, false),
            (NodeKind::SyntheticReturn, NodeText::Synthetic, false),
            (NodeKind::Expression, NodeText::Own, true),
        ]
    );

    let source = "fn f() { print(\"a \\(g(x: (1 + 2)).b) c\") }";
    let (_, index) = NodeIndex::parse(source).expect("parses");
    let inside: Vec<_> = index
        .nodes()
        .iter()
        .filter(|node| node.text == NodeText::Interpolated)
        .map(|node| index.text(node.range))
        .collect();
    assert_eq!(
        inside,
        [
            "g(x: (1 + 2)).b",
            "g(x: (1 + 2))",
            "g",
            "x: (1 + 2)",
            "(1 + 2)",
            "1",
            "2"
        ]
    );
    check(source);
    let nested = r#"fn f() { print("\("\(x)")") }"#;
    assert_eq!(
        NodeIndex::parse(nested).map(|(program, _)| program),
        parse(nested)
    );
}

#[test]
fn a_name_carries_its_role() {
    let source = "struct a<a: a>: a { a: a }\nfn a(a a: a) { const a = a.a(a: a(a: a)) }\n\
                  fn b() { const c = a(a: 1) }";
    let (_, index) = NodeIndex::parse(source).expect("parses");
    check(source);
    let roles: Vec<_> = index.names().iter().map(|name| name.role).collect();
    use NameRole::*;
    assert_eq!(
        roles,
        [
            Declaration,
            Declaration,
            Constraint,
            Conformance,
            Declaration,
            Reference, // struct
            Declaration,
            Label,
            Parameter,
            Reference, // signature
            Binding,
            Reference,
            Member,
            Label,
            Reference,
            Member,
            Reference, // body
            Declaration,
            Binding,
            Reference,
            Member, // struct literal
        ]
    );
}

#[test]
fn declarations_keep_the_order_of_the_file() {
    let shape = |source: &str| {
        let (_, index) = NodeIndex::parse(source).expect("parses");
        index
            .nodes()
            .iter()
            .map(|node| (node.kind, node.parent))
            .collect::<Vec<_>>()
    };
    let written = "fn f() { g(a || b) }\nstruct S { v: Int }\nfn g(x: Bool) {}";
    let respelled = "fn f ( ) {\n  g( a or b )\n}\n// c\nstruct S { v : Int, }\nfn g(x: Bool) { }";
    let reordered = "struct S { v: Int }\nfn f() { g(a || b) }\nfn g(x: Bool) {}";
    assert_eq!(shape(written), shape(respelled));
    assert_ne!(shape(written), shape(reordered));
}

/// The owner of each comment as `(comment, relation, first line of the node)`.
fn owners(source: &str) -> Vec<(&str, &'static str, &str)> {
    let (_, index) = NodeIndex::parse(source).expect("parses");
    index
        .comments()
        .into_iter()
        .map(|comment| {
            let (relation, id) = match comment.owner {
                CommentOwner::Trailing(id) => ("after", id),
                CommentOwner::Leading(id) => ("above", id),
                CommentOwner::Free(id) => ("in", id),
            };
            let node = index.node(id).expect("an owner is a node");
            let text = index.text(node.range);
            (
                index.text(comment.span),
                relation,
                text.lines().next().unwrap_or(""),
            )
        })
        .collect()
}

#[test]
fn a_comment_belongs_to_what_it_is_plainly_written_with() {
    let source = "// header\n\n// f\n// still f\nfn f() { // open\n    a() // a\n\n    // alone\n\n\
                  \x20   g(1, // inside\n      2)\n    // last\n}\nstruct S {\n    // x\n    x: Int, // after x\n}\n// end";
    assert_eq!(
        owners(source),
        [
            ("// header", "in", "// header"),
            ("// f", "above", "fn f() { // open"),
            ("// still f", "above", "fn f() { // open"),
            ("// open", "in", "{ // open"),
            ("// a", "after", "a()"),
            ("// alone", "in", "{ // open"),
            ("// inside", "in", "{ // open"),
            ("// last", "in", "{ // open"),
            ("// x", "above", "x: Int"),
            ("// after x", "after", "x: Int"),
            ("// end", "in", "// header"),
        ]
    );
}

#[test]
fn a_comment_inside_an_interpolation_is_reported() {
    let source = "fn f() {\n    print(\"\"\"é \\(unsafe { // open\n        // above\n        const a = 1 // after\n        a }) // not a comment\n\\(g(1) // last\n    )\"\"\") // whole\n}";
    assert_eq!(
        owners(source),
        [
            ("// open", "in", "{ // open"),
            ("// above", "above", "const a = 1"),
            ("// after", "after", "const a = 1"),
            ("// last", "in", "{"),
            ("// whole", "after", "print(\"\"\"é \\(unsafe { // open"),
        ]
    );
}

#[test]
fn a_comment_after_a_closing_brace_is_the_outermost_nodes() {
    let source = "fn f() { g() } // whole\nfn h() {\n    const a = 1 const b = (2, // open\n 3)\n}";
    assert_eq!(
        owners(source),
        [
            ("// whole", "after", "fn f() { g() }"),
            ("// open", "in", "{"),
        ]
    );
}

#[test]
fn a_node_starts_at_its_first_word() {
    let source = r#"import A
foreign "c" from "m" { async fn a() -> Int }
@export(abi: "c", name: "b") public async fn b() {
    async const c = a()
    const (d, e) = c
    switch d { case .f: g() default: h() }
    taskgroup { task { i() } }
}
package enum E {
    case j
    case k(Int)
}
protocol P { var l: Int { get } }
struct S { m: Int }
"#;
    let (_, index) = NodeIndex::parse(source).expect("parses");
    let first: Vec<_> = index
        .nodes()
        .iter()
        .filter(|node| {
            use NodeKind::*;
            matches!(
                node.kind,
                Import
                    | ForeignBlock
                    | ForeignFunction
                    | Function
                    | Enum
                    | EnumCase
                    | Protocol
                    | Requirement
                    | Struct
                    | Field
                    | Binding
                    | Switch
                    | SwitchCase
                    | TaskGroup
                    | Task
            )
        })
        .map(|node| {
            let text = index.text(node.range);
            let end = text.find([' ', '\n', ':', '(']).unwrap_or(text.len());
            (node.kind, &text[..end])
        })
        .collect();
    use NodeKind::*;
    assert_eq!(
        first,
        [
            (Import, "import"),
            (ForeignBlock, "foreign"),
            (ForeignFunction, "async"),
            (Function, "@export"),
            (Binding, "async"),
            (Binding, "const"),
            (Switch, "switch"),
            (SwitchCase, "case"),
            (SwitchCase, "default"),
            (TaskGroup, "taskgroup"),
            (Task, "task"),
            (Enum, "package"),
            (EnumCase, "case"),
            (EnumCase, "case"),
            (Protocol, "protocol"),
            (Requirement, "var"),
            (Struct, "struct"),
            (Field, "m"),
        ]
    );

    // So a comment above a case is the case's.
    let (_, index) = NodeIndex::parse("enum E {\n// doc\ncase a\n}").expect("parses");
    assert!(matches!(
        index.comments()[0].owner,
        CommentOwner::Leading(id) if index.node(id).is_some_and(|node| node.kind == EnumCase)
    ));
}
