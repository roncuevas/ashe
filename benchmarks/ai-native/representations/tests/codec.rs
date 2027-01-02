//! AI-5.2c: every source goes through G1-complete, with and without the
//! additions of G1.1-E, and back.

mod common;

use ashe_representations::{Decoded, Diagnostic, Form, Refusal, Steps, check, print};
use common::corpus;

const BASE: Form = form(false, false);

/// G1-complete, and what G1.1-E adds, each on its own and together.
const FORMS: [Form; 4] = [BASE, form(true, false), form(false, true), form(true, true)];

const fn form(ends: bool, closers: bool) -> Form {
    Form { ends, closers }
}

fn encode(source: &str) -> Result<String, Refusal> {
    ashe_representations::encode(source, BASE)
}

fn decode(agent: &str) -> Result<Decoded, Diagnostic> {
    ashe_representations::decode(agent, BASE)
}

fn check_agent(agent: &str, steps: Steps) -> Result<(), Vec<Diagnostic>> {
    ashe_representations::check_agent(agent, BASE, steps)
}

#[test]
fn every_source_goes_both_ways() {
    let mut failures = Vec::new();
    let corpus = corpus();
    assert!(corpus.len() >= 90, "only {} sources found", corpus.len());
    for (form, (path, text)) in FORMS
        .iter()
        .flat_map(|&form| corpus.iter().map(move |source| (form, source)))
    {
        let encode = |source: &str| ashe_representations::encode(source, form);
        // C1: `encode` returns only what decodes to the same program.
        let agent = match encode(text) {
            Ok(agent) => agent,
            Err(refusal) => {
                failures.push(format!("{path} {form:?}: {refusal}"));
                continue;
            }
        };
        let decoded =
            ashe_representations::decode(&agent, form).unwrap_or_else(|e| panic!("{path}: {e}"));
        check(text, &decoded.source).unwrap_or_else(|e| panic!("{path}: {e}"));
        // C2: agent to human and back gives the same bytes.
        let human = print(&decoded.source).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(encode(&human).unwrap(), agent, "{path}: agent text");
        assert_eq!(encode(&decoded.source).unwrap(), agent, "{path}: unstable");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn body(statements: &str) -> String {
    format!("f main(){{{statements}}}")
}

fn stage(agent: &str) -> &'static str {
    decode(agent).expect_err(agent).stage
}

/// What each rule decides.
#[test]
fn the_rules_decide() {
    for (agent, human) in [
        ("f main(){<}", "fn main() { return }"),
        ("f main(){<x}", "fn main() { return x }"),
        ("f main(){a=x<y}", "fn main() { a = x < y }"),
        ("f main(){a=x;<y}", "fn main() { a = x return y }"),
        ("f main(){<;a()}", "fn main() { return a() }"),
        ("f main(){a=x^y;^e}", "fn main() { a = x ^ y throw e }"),
        (
            "f main(){c a:Int?=nil;?b{}}",
            "fn main() { const a: Int? = nil if b {} }",
        ),
        (
            "f main(){?c x=y{}?c{}}",
            "fn main() { if const x = y {} if c {} }",
        ),
        ("f main(){c x=1`c=x}", "fn main() { const x = 1 c = x }"),
        ("f main(){d{}k e{}}", "fn main() { do {} catch e {} }"),
        ("f f(f:E)>f=f", "fn f(f: E) -> f = f"),
        ("E E{f c}", "enum E { case f case c }"),
        ("f g()!A<B>>C{}", "fn g() throws A<B> -> C {}"),
        (
            "f g<T>(a:A<B<T>>)>A<B>=a",
            "fn g<T>(a: A<B<T>>) -> A<B> = a",
        ),
        ("f g()!A<B>>C<D>=x", "fn g() throws A<B> -> C<D> = x"),
    ] {
        // `<;a()` is the one of these the parser must refuse.
        if agent.starts_with("f main(){<;") {
            assert_eq!(stage(agent), "separator", "{agent}");
            continue;
        }
        let decoded = decode(agent).unwrap_or_else(|e| panic!("{agent}: {e}"));
        check(human, &decoded.source).unwrap_or_else(|e| panic!("{agent}: {e}"));
        assert_eq!(encode(human).unwrap(), format!("{agent}\n"), "{human}");
    }
}

/// Each addition of the form, taken away or misplaced, is refused.
#[test]
fn mutations_of_the_rules_are_refused() {
    // The `;` before `if`, `throw` and `return`.
    assert_eq!(stage(&body("a=x?b{}")), "parse");
    // The escape: `c(x)` is a tuple pattern.
    assert_eq!(stage(&body("c x=1`c(x)").replace('`', "")), "parse");
    // A `;` where nothing ends.
    assert_eq!(stage(&body("a=b;+1")), "separator");
    assert_eq!(stage(&body("a(b;c)")), "parse");
    assert_eq!(stage(&body("a=;b")), "separator");
    assert_eq!(stage(&body("`x=1")), "escape");
    assert_eq!(stage(&body("` c=1")), "escape");
    assert_eq!(stage(&body("a=1`")), "escape");
    assert_eq!(stage(&body("#[a=b]a=1")), "lexical");
    assert_eq!(stage(&body("a=\"open")), "lexical");
    // Each word or symbol where its rule does not reach.
    for agent in [
        "f main(){d{}x=1 k e{}}",
        "f main(){a(c x=1)}",
        "f main(){a(d{}k e{})}",
        "f main(){a=$}",
        "f g()>>C{}",
        "f g()!>C{}",
        "f (){}",
        "E E{a case}",
    ] {
        assert_eq!(stage(agent), "parse", "{agent}");
    }
}

#[test]
fn accepted_but_not_canonical_text_says_the_same() {
    for agent in ["f main(){a();}", "fn main(){a()}", "f main(){;a();;b()}"] {
        let decoded = decode(agent).unwrap_or_else(|e| panic!("{agent}: {e}"));
        assert_ne!(encode(&decoded.source).unwrap(), format!("{agent}\n"));
    }
}

#[test]
fn errors_are_placed_in_the_agent_text() {
    let agent = "f main(){\nc s=\"ñ\" c x:Bool=s}";
    let errors = check_agent(agent, Steps::All).unwrap_err();
    let first = &errors[0];
    let column = agent.lines().nth(1).unwrap().chars().position(|c| c == 'B');
    assert_eq!((first.stage, first.line), ("analyze", 2), "{first}");
    // At `s`, not where the longer human spelling would put it.
    assert_eq!(first.column, column.unwrap() + "Bool=".len() + 1, "{first}");
    let parse = decode("f main(){\nc x=)}").unwrap_err();
    assert_eq!((parse.stage, parse.line, parse.column), ("parse", 2, 5));
    assert!(check_agent("f main(){c x=1 print(x)}", Steps::All).is_ok());
    // Inside an interpolation, on a later line of a multiline string.
    let parse = decode("f main(){c s=\"\"\"\nuno\nñ \\(1 + )\n\"\"\" print(s)}").unwrap_err();
    assert_eq!((parse.stage, parse.line), ("parse", 3), "{parse}");
    assert!(parse.column > 3, "{parse}");
    // Cut off: reported where the text ends.
    let cut = decode("f main(){\n\n\n").unwrap_err();
    assert_eq!((cut.stage, cut.line, cut.column), ("parse", 4, 1), "{cut}");
    // And at the place of a check error, the same as in the human source.
    let agent = "f main(){c x:Bool=true c s=\"ñ \\(x + 1)\"print(s)}";
    let errors = check_agent(agent, Steps::All).unwrap_err();
    let at = agent.find("x + 1").unwrap();
    let column = agent[..at].chars().count() + 1;
    assert_eq!(errors[0].column, column, "{}", errors[0]);
}

#[test]
fn deep_nesting_and_comments_in_interpolations_are_refused() {
    let deep = body(&format!("a={}1{}", "(".repeat(80), ")".repeat(80)));
    assert_eq!(stage(&deep), "limit");
    assert_eq!(stage(&body("print(\"\\(a // b\n)\")")), "limit");
}

/// C7: damaged canonical text never panics, and whatever is still accepted has
/// a canonical form that says the same.
#[test]
fn damaged_text_is_refused_or_says_something() {
    const PIECES: [&str; 24] = [
        ";", "`", "$", "#", "<", ">", "^", "?", "!", "c", "d", "k", "f", "E", "{", "}", "(", ")",
        ":", "=", " ", "\n", "case ", "//x\n",
    ];
    let mut random = 0x2545_f491_4f6c_dd1d_u64;
    let mut below = move |limit: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % limit as u64) as usize
    };
    let corpus = corpus();
    for form in FORMS {
        let encode = |source: &str| ashe_representations::encode(source, form);
        let decode = |agent: &str| ashe_representations::decode(agent, form);
        let texts: Vec<String> = corpus
            .iter()
            .filter_map(|(_, text)| encode(text).ok())
            .collect();
        let mut accepted = 0;
        for round in 0..20_000 {
            let mut text: Vec<char> = texts[round % texts.len()].chars().collect();
            for _ in 0..=below(3) {
                let at = below(text.len());
                match below(3) {
                    0 => drop(text.remove(at)),
                    1 => drop(text.splice(at..at, PIECES[below(PIECES.len())].chars())),
                    _ => drop(text.splice(at..=at, PIECES[below(PIECES.len())].chars())),
                }
            }
            let damaged: String = text.into_iter().collect();
            let Ok(decoded) = decode(&damaged) else {
                continue;
            };
            accepted += 1;
            let canonical = encode(&decoded.source).unwrap_or_else(|e| panic!("{damaged}\n{e}"));
            let again = decode(&canonical).unwrap();
            check(&decoded.source, &again.source).unwrap_or_else(|e| panic!("{damaged}\n{e}"));
        }
        assert!(accepted > 0, "{form:?}");
    }
}

/// The map of positions, everywhere in every canonical text: what both write
/// alike is found at the place it is mapped to, places never go back, and the
/// two ends meet.
#[test]
fn positions_are_carried_everywhere() {
    use ashe_lexer::{PieceKind, TokenKind, lex_lossless};
    for (form, (path, text)) in FORMS
        .iter()
        .flat_map(|&form| corpus().into_iter().map(move |source| (form, source)))
    {
        let agent = ashe_representations::encode(&text, form).unwrap();
        // With and without the line break that ends the canonical text.
        for agent in [agent.as_str(), agent.trim_end()] {
            let decoded = ashe_representations::decode(agent, form).unwrap();
            let source = decoded.source.as_str();
            let mut last = 0;
            for offset in 0..=source.len() {
                let mapped = decoded.agent_offset(offset);
                assert!(mapped >= last, "{path}: {offset} goes back");
                last = mapped;
            }
            assert_eq!(decoded.agent_offset(source.len()), agent.len(), "{path}");
            for piece in lex_lossless(source).pieces() {
                let alike = matches!(
                    piece.kind,
                    PieceKind::Comment
                        | PieceKind::LineBreak
                        | PieceKind::Token(TokenKind::StringLiteral | TokenKind::Identifier)
                );
                if alike {
                    let (start, end) = (piece.span.start, piece.span.end);
                    for offset in (start..end).filter(|&at| source.is_char_boundary(at)) {
                        let mapped = decoded.agent_offset(offset);
                        assert_eq!(
                            agent[mapped..].chars().next(),
                            source[offset..].chars().next(),
                            "{path}: {offset}"
                        );
                    }
                }
            }
        }
    }
}

/// The kind of each node in source order, and which of them holds it.
fn nodes(source: &str) -> Vec<String> {
    let (_, index) = ashe_parser::NodeIndex::parse(source).unwrap();
    index
        .nodes()
        .iter()
        .map(|node| format!("{:?} in {:?}", node.kind, node.parent))
        .collect()
}

/// A comment in every gap between two tokens of the written cases: whatever
/// the human printer accepts, the form accepts too.
#[test]
fn a_comment_anywhere_is_carried() {
    let mut refused = std::collections::BTreeSet::new();
    let mut accepted = 0;
    for source in [include_str!("cases.ashe"), include_str!("g1c.ashe")] {
        for token in ashe_lexer::lex(source).unwrap() {
            let (before, after) = source.split_at(token.span.start);
            for comment in ["\n// own line\n", " // trailing\n"] {
                let text = [before, comment, after].concat();
                if print(&text).is_err() {
                    continue;
                }
                accepted += 1;
                for form in FORMS {
                    let encode = |source: &str| ashe_representations::encode(source, form);
                    let agent = match encode(&text) {
                        Ok(agent) => agent,
                        Err(refusal) => {
                            let at: String = after.chars().take(12).collect();
                            refused.insert(format!("{form:?} before {at:?}: {refusal}"));
                            continue;
                        }
                    };
                    // Tokens, comments and their owners, nodes and AST; the
                    // parent of each node; and the same canonical bytes again.
                    let decoded = ashe_representations::decode(&agent, form).unwrap();
                    check(&text, &decoded.source).unwrap();
                    assert_eq!(nodes(&text), nodes(&decoded.source), "{agent}");
                    assert_eq!(encode(&decoded.source).unwrap(), agent);
                }
            }
        }
    }
    assert!(accepted > 1000, "only {accepted}");
    assert!(refused.is_empty(), "{refused:#?}");
}

/// C10 measures `--no-emit`, and neither command may generate code with it. A
/// symbol conflict is an error only emission reports, so it tells them apart.
#[test]
fn no_emit_generates_no_code() {
    let source = "@export(abi: \"C\", name: \"ashe_impl_helper\")\npublic fn entry() -> Int { return 1 }\n\
                  fn helper() -> Int { return 2 }\n";
    let directory = std::env::temp_dir().join(format!("ashe-no-emit-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (command, text) in [
        ("check-source", source.to_owned()),
        ("check-agent", encode(source).unwrap()),
    ] {
        let path = directory.join(command);
        std::fs::write(&path, text).unwrap();
        let run = |flags: &[&str]| {
            std::process::Command::new(env!("CARGO_BIN_EXE_ashe-representations"))
                .arg(command)
                .arg(&path)
                .args(flags)
                .output()
                .unwrap()
        };
        let emitted = run(&[]);
        let error = String::from_utf8_lossy(&emitted.stderr);
        assert!(error.contains("FfiSymbolConflict"), "{command}: {error}");
        assert!(run(&["--no-emit"]).status.success(), "{command}");
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// The two places of an enum `case`: omitted by the canonical text unless a
/// comment stands before the name, and read either way.
#[test]
fn an_enum_case_is_read_with_or_without_its_keyword() {
    for (human, keywords) in [
        ("enum E { case a\n case b(Int) }", 0),
        ("enum E { case\n// own line\na\n case b }", 1),
        ("enum E { case // trailing\na\n case // two\nb(Int) }", 2),
        ("enum E {\n// before it\ncase a }", 0),
    ] {
        let agent = encode(human).unwrap();
        assert_eq!(agent.matches("case").count(), keywords, "{agent}");
        let decoded = decode(&agent).unwrap();
        check(human, &decoded.source).unwrap();
        assert_eq!(encode(&decoded.source).unwrap(), agent);
    }
    // Accepted but not canonical: every keyword written, and only some.
    for agent in ["E E{case a case b(Int)c}", "E E{a case b(Int)case c}"] {
        let decoded = decode(agent).unwrap();
        check("enum E { case a case b(Int) case c }", &decoded.source).unwrap();
        assert_ne!(encode(&decoded.source).unwrap(), agent);
    }
    assert!(decode("E E{case case a}").is_err());
}
