//! Q2 and Q4: what is kept, and what is rejected.

use ashe_representations::{Difference, MAX_NESTING, Refusal, check, compact, print};

const CASES: &str = include_str!("cases.ashe");

#[test]
fn comments_strings_and_unicode_survive_both_forms() {
    let printed = print(CASES).unwrap();
    let small = compact(CASES).unwrap();
    assert_eq!(print(&small).unwrap(), printed);
    assert_eq!(compact(&printed).unwrap(), small);
    for kept in [
        "//! Documentation of the file: ñ, 漢字, 🦀.",
        "// A free comment, separated by an empty line.\n\n",
        "id: Id, // trailing on a field\n",
        "    first \"line\" // not a comment\n      second \\(1 + 2)\n",
        "// own line in a list\n",
        "// after everything\n",
        "'é'",
        "pair.1.0",
        "} else {\n",
        "var id: Int { get }",
        "concurrent {",
        "case _:",
    ] {
        assert!(printed.contains(kept), "lost {kept:?} in\n{printed}");
    }
    assert!(!small.contains("\n    fn labs"));
}

#[test]
fn statements_get_a_line_each_and_declarations_a_blank_one() {
    let printed = print("import A import B fn main(){const x=1 if x==1{print(x)}else{}}").unwrap();
    assert_eq!(
        printed,
        "import A\nimport B\n\nfn main() {\n    const x = 1\n    if x == 1 {\n        print(x)\n    } else {}\n}\n"
    );
}

#[test]
fn crlf_input_gives_the_same_text() {
    let source = "fn main() { // c\n    print(1)\n}\n";
    assert_eq!(
        print(&source.replace('\n', "\r\n")).unwrap(),
        print(source).unwrap()
    );
}

fn rejected(original: &str, converted: &str) -> Difference {
    match check(original, converted) {
        Err(Refusal::Differs(difference)) => difference,
        other => panic!("{converted:?}: {other:?}"),
    }
}

#[test]
fn every_kind_of_wrong_conversion_is_named() {
    let original = "struct A { a: Int }\nfn f(x: Int) -> Int {\n    // why\n    const y = x || true\n    return y\n}\n";
    let with = |from: &str, to: &str| {
        assert!(original.contains(from), "{from:?}");
        original.replacen(from, to, 1)
    };
    for changed in [
        with("return y", "return"),
        with("return y", "return y\n    return y"),
        with("x: Int", "x: Float"),
        with(
            "const y = x || true\n    return y",
            "const z = x || true\n    return z",
        ),
        with("||", "or"),
        format!(
            "{}struct A {{ a: Int }}\n",
            with("struct A { a: Int }\n", "")
        ),
    ] {
        let found = rejected(original, &changed);
        assert!(matches!(found, Difference::Token { .. }), "{found:?}");
    }
    let lost = with("    // why\n", "");
    assert_eq!(rejected(original, &lost), Difference::Comment { at: 0 });
    let changed = with("// why", "// how");
    assert_eq!(rejected(original, &changed), Difference::Comment { at: 0 });
    let moved = with(
        "    // why\n    const y = x || true\n",
        "    const y = x || true\n    // why\n",
    );
    assert_eq!(
        rejected(original, &moved),
        Difference::CommentOwner { at: 0 }
    );
    let trailing = with("\n    // why\n", " // why\n");
    assert_eq!(
        rejected(original, &trailing),
        Difference::CommentOwner { at: 0 }
    );
}

#[test]
fn a_text_that_does_not_parse_is_refused() {
    assert!(matches!(print("fn {"), Err(Refusal::Invalid(_))));
    assert!(matches!(
        check("fn main() {}", "fn main( {}"),
        Err(Refusal::Invalid(_))
    ));
}

#[test]
fn comments_inside_interpolations_are_refused() {
    let source = "fn main() {\n    print(\"\"\"\n\\(1 // )\n)\n\"\"\")\n}\n";
    ashe_parser::parse(source).expect("the case must parse to test the refusal");
    for result in [print(source), compact(source)] {
        assert!(
            matches!(result, Err(Refusal::InterpolationComment { .. })),
            "{result:?}"
        );
    }
}

#[test]
fn deep_nesting_is_refused_before_the_parser_reads_it() {
    let deep = format!(
        "fn main() {{ print({}1{}) }}",
        "(".repeat(100_000),
        ")".repeat(100_000)
    );
    assert!(matches!(print(&deep), Err(Refusal::TooDeep { .. })));
    let near = MAX_NESTING - 2;
    let ok = format!(
        "fn main() {{ print({}1{}) }}",
        "(".repeat(near),
        ")".repeat(near)
    );
    print(&ok).unwrap();
}

/// `3 . 5` is three tokens and `3.5` is one; after a dot, `0.1` is three.
#[test]
fn a_number_a_dot_and_a_number_stay_three_tokens() {
    for (access, written) in [
        ("1 .0", "1. 0"),
        ("1. 0", "1. 0"),
        ("1 . 0", "1. 0"),
        ("pair.1.0", "pair.1.0"),
        ("pair . 1 . 0", "pair.1.0"),
        ("1 .0 .1", "1. 0.1"),
    ] {
        let source = format!("fn main() {{ print({access}) }}");
        let small = compact(&source).unwrap();
        assert_eq!(
            small,
            format!("fn main(){{print({written})}}\n"),
            "{access}"
        );
        let printed = print(&source).unwrap();
        assert!(
            printed.contains(&format!("print({written})")),
            "{access}: {printed}"
        );
        assert_eq!(compact(&printed).unwrap(), small, "{access}");
    }
}

#[test]
fn whitespace_at_the_end_of_a_comment_is_part_of_it() {
    // A Markdown hard break, before a declaration, after code and last.
    let source = "// note  \nfn main() {\n    print(1) // one\t\n}\n// end  \n";
    assert_eq!(print(source).unwrap(), source);
    assert_eq!(print(&source.replace('\n', "\r\n")).unwrap(), source);
    let small = compact(source).unwrap();
    for comment in ["// note  \n", "// one\t\n", "// end  \n"] {
        assert!(small.contains(comment), "{small:?}");
    }
    let trimmed = source.replace("// note  ", "// note");
    assert_eq!(rejected(source, &trimmed), Difference::Comment { at: 0 });
}
