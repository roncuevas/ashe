//! AI-5.2c-2: what the terminators and the closing names of G1.1-E decide, and
//! what they refuse.

use ashe_representations::{Form, check, decode, encode};

const ENDS: Form = Form {
    ends: true,
    closers: false,
};
const CLOSERS: Form = Form {
    ends: false,
    closers: true,
};
const BOTH: Form = Form {
    ends: true,
    closers: true,
};

/// `human` written in `form` is `agent`, and `agent` reads back as `human`.
fn decides(form: Form, human: &str, agent: &str) {
    assert_eq!(
        encode(human, form).unwrap(),
        format!("{agent}\n"),
        "{human}"
    );
    let decoded = decode(agent, form).unwrap_or_else(|e| panic!("{agent}: {e}"));
    check(human, &decoded.source).unwrap_or_else(|e| panic!("{agent}: {e}"));
}

fn refused(form: Form, agent: &str) -> (&'static str, usize, String) {
    let error = decode(agent, form).expect_err(agent);
    (error.stage, error.column, error.message)
}

fn stage(form: Form, agent: &str) -> &'static str {
    refused(form, agent).0
}

#[test]
fn a_terminator_ends_each_statement_without_a_block() {
    for (human, agent) in [
        ("fn main() { a = x return y }", "f main(){a=x;<y;}"),
        ("fn main() { return }", "f main(){<;}"),
        (
            "fn main() { const a = 1 if a < 2 { break } continue }",
            "f main(){c a=1;?a<2{break;}continue;}",
        ),
        // A `do`-`while` ends in its condition, so it takes one too.
        (
            "fn main() { do { a() } while b throw e }",
            "f main(){d{a();}while b;^e;}",
        ),
        (
            "fn main() { const a = unsafe { 1 } unsafe { b() } }",
            "f main(){c a=unsafe{1;};unsafe{b();};}",
        ),
        (
            "fn main() { switch x { case _: return default: c() } }",
            "f main(){switch x{case _:<;default:`c();}}",
        ),
        // No statement, no terminator.
        (
            "struct S { a: Int }\nfn f() -> Int = 1",
            "struct S{a:Int}f f()>Int=1",
        ),
    ] {
        decides(ENDS, human, agent);
    }
}

#[test]
fn a_terminator_is_required_there_and_nowhere_else() {
    let at = |agent| {
        let (stage, column, message) = refused(ENDS, agent);
        assert_eq!(stage, "separator", "{agent}: {message}");
        (column, message)
    };
    // Missing: reported where the statement ends.
    let missing = "a `;` ends this statement".to_owned();
    assert_eq!(at("f main(){a=x y=1;}"), (13, missing.clone()));
    assert_eq!(at("f main(){a()}"), (13, missing.clone()));
    assert_eq!(at("f main(){a=x<y}"), (15, missing));
    // Extra: reported where it stands.
    let extra = "`;` does not end a statement here".to_owned();
    assert_eq!(at("f main(){a();;}"), (14, extra.clone()));
    assert_eq!(at("f main(){;a();}"), (10, extra.clone()));
    assert_eq!(at("f main(){?b{};}"), (14, extra.clone()));
    assert_eq!(at("f main(){a();};"), (15, extra));
}

#[test]
fn a_declaration_with_a_body_closes_with_its_name() {
    for (human, agent) in [
        (
            "fn parse() { a() }\nstruct S { a: Int }\nenum E { case b }\nprotocol P {}",
            "f parse(){a()}parse struct S{a:Int}S E E{b}E protocol P{}P",
        ),
        // No body of its own, no name: an expression body and a foreign block.
        (
            "fn a() -> Int = 1\nforeign \"C\" from \"m\" { fn b() }\nfn c() {}",
            "f a()>Int=1foreign\"C\"from\"m\"{f b()}f c(){}c",
        ),
        // A name the form also uses as a keyword.
        ("fn f() {}\nfn E() {}", "f f(){}f f E(){}E"),
        (
            "public async fn run<T: P>(a: T) throws X -> T { return a }",
            "public async f run<T:P>(a:T)!X>T{<a}run",
        ),
    ] {
        decides(CLOSERS, human, agent);
    }
}

#[test]
fn a_closing_name_is_required_and_must_match() {
    let closes = "`a` closes with `}a`".to_owned();
    for (agent, column) in [
        // Missing at the end, and before the next declaration.
        ("f a(){}", 7),
        ("f a(){}f b(){}b", 7),
        // Another name.
        ("f a(){}b", 7),
        // A `}` too many closes the declaration early.
        ("f a(){x()}}a", 10),
    ] {
        assert_eq!(
            refused(CLOSERS, agent),
            ("closer", column, closes.clone()),
            "{agent}"
        );
    }
    assert_eq!(stage(CLOSERS, "f a(){}a a"), "parse");
    // A `}` too few, and a text cut off, name the declaration left open.
    for agent in ["f a(){?b{c()}a", "f a(){c("] {
        let (stage, _, message) = refused(CLOSERS, agent);
        assert_eq!(stage, "parse", "{agent}: {message}");
        assert!(message.ends_with(", in `a`"), "{agent}: {message}");
    }
    // Without closing names the message is the parser's alone.
    assert!(!refused(ENDS, "f a(){c(").2.contains("in `"));
}

#[test]
fn both_together() {
    decides(
        BOTH,
        "fn parse(a: Int) -> Int { const b = a return b }\nfn main() { parse(1) }",
        "f parse(a:Int)>Int{c b=a;<b;}parse f main(){parse(1);}main",
    );
    assert_eq!(stage(BOTH, "f main(){a()}main"), "separator");
    assert_eq!(stage(BOTH, "f main(){a();}"), "closer");
}

/// A form's text is not silently another's.
#[test]
fn the_forms_do_not_read_each_other() {
    let human = "fn main() { a = 1 return }";
    let base = Form::default();
    for (writer, reader) in [
        (base, ENDS),
        (base, CLOSERS),
        (ENDS, CLOSERS),
        (CLOSERS, base),
        (CLOSERS, ENDS),
        (BOTH, base),
    ] {
        let agent = encode(human, writer).unwrap();
        assert!(
            decode(&agent, reader).is_err(),
            "{writer:?} {reader:?} {agent}"
        );
    }
}

/// What a terminator does not catch: the `;` before `<` or `^` is also what
/// makes it `return` or `throw`, and without it the operator can end where the
/// remaining `;` stands.
#[test]
fn a_dropped_terminator_can_make_an_operator() {
    for (two, one) in [
        ("f main(){a=x;<y;}", "f main(){a=x<y;}"),
        ("f main(){a=x;^y;}", "f main(){a=x^y;}"),
    ] {
        let two = decode(two, ENDS).unwrap_or_else(|e| panic!("{two}: {e}"));
        let one = decode(one, ENDS).unwrap_or_else(|e| panic!("{one}: {e}"));
        assert!(check(&two.source, &one.source).is_err(), "{}", one.source);
    }
    // Elsewhere the tokens and so the parse are the same, and the `;` is missed.
    assert_eq!(stage(ENDS, "f main(){a=x;b()}"), "separator");
}
