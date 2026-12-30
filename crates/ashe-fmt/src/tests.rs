use super::*;
use ashe_lexer::TokenKind;
use ashe_parser::parse;

#[track_caller]
fn formats(source: &str, expected: &str) {
    assert_eq!(format(source).as_deref(), Ok(expected), "{source:?}");
    assert_eq!(
        format(expected).as_deref(),
        Ok(expected),
        "not idempotent: {source:?}"
    );
}

#[track_caller]
fn unchanged(source: &str) {
    formats(source, source);
}

/// Inside a function, for statements and expressions.
#[track_caller]
fn body(source: &str, expected: &str) {
    let wrap = |text: &str| std::format!("fn f() {{\n{text}\n}}\n");
    formats(&wrap(source), &wrap(expected));
}

#[test]
fn indentation_is_four_spaces_per_open_block() {
    formats(
        "struct P {\nx: Int,\n\ty: Int,\n}\nfn main() {\n  if true {\n          print(1)\n  } else {\n print(2)\n  }\n}\n",
        "struct P {\n    x: Int,\n    y: Int,\n}\nfn main() {\n    if true {\n        print(1)\n    } else {\n        print(2)\n    }\n}\n",
    );
    // Delimiters opened on one line indent once and close with that line.
    body(
        "f(g(\n1\n))\ng([\n(1),\n])",
        "    f(g(\n        1,\n    ))\n    g([\n        (1),\n    ])",
    );
}

#[test]
fn switch_labels_stand_at_the_level_of_the_switch() {
    body(
        "switch d {\n        case .north:\nprint(1)\n  // south\n        case .south: print(2)\n default:\nswitch d {\ncase _: print(3)\n}\n// last\n}",
        "    switch d {\n    case .north:\n        print(1)\n    // south\n    case .south: print(2)\n    default:\n        switch d {\n        case _: print(3)\n        }\n        // last\n    }",
    );
    // `case` in an enum is a member, not a switch label.
    unchanged("enum D {\n    case north\n    case south(Int)\n}\n");
}

#[test]
fn continued_lines_are_indented_one_level_more() {
    body(
        "const x = a\n.b()\n.c\nconst y = 1 +\n2\nconst z =\n3\nif a\n&& b {\nc()\n}\nd()\n-e",
        "    const x = a\n        .b()\n        .c\n    const y = 1 +\n        2\n    const z =\n        3\n    if a\n        && b {\n        c()\n    }\n    d()\n        - e",
    );
    body(
        "const x = list\n.map(g(\ny\n))\nz()",
        "    const x = list\n        .map(g(\n            y,\n        ))\n    z()",
    );
}

#[test]
fn spacing_of_operators_and_expressions() {
    for (source, expected) in [
        ("x=a+b*c/d%e", "x = a + b * c / d % e"),
        ("x=-a- -b", "x = -a - -b"),
        ("x=!a&&~b||c", "x = !a && ~b || c"),
        ("x=a==b!=c<=d>=e<f>g", "x = a == b != c <= d >= e < f > g"),
        ("x=a&b|c^d<<e>>f", "x = a & b | c ^ d << e >> f"),
        (
            "x = a  ??  b otherwise c or d",
            "x = a ?? b otherwise c or d",
        ),
        ("x = ( a+( b-c ) )*-( d )", "x = (a + (b - c)) * -(d)"),
        ("x = [ 1 , -2 ] [ 0 ]", "x = [1, -2][0]"),
        (
            "x = a . b . 0 . c ( d : 1 , _ : -2 )",
            "x = a.b.0.c(d: 1, _: -2)",
        ),
        ("for i in 0 ..< n {}", "for i in 0..<n {}"),
        ("for i in -1 ... -n { }", "for i in -1...-n {}"),
        ("return ( 1,2 )", "return (1, 2)"),
        ("x = try await g ( )", "x = try await g()"),
        ("if(a){b()}", "if (a) { b() }"),
        ("x = unsafe{g()}", "x = unsafe { g() }"),
    ] {
        body(source, &std::format!("    {expected}"));
    }
}

#[test]
fn spacing_of_types_and_declarations() {
    formats(
        "fn  f < T : A&B , U > (_ a : own (T,U) , b : borrow mutable Array < Array < U >> , c : copy Int ? ) throws E->(T,U){}\n",
        "fn f<T: A & B, U>(_ a: own (T, U), b: borrow mutable Array<Array<U>>, c: copy Int?) throws E -> (T, U) {}\n",
    );
    formats(
        "@ export ( abi : \"c\" , name : \"g\" )\npublic fn g()->Int{return 0}\n",
        "@export(abi: \"c\", name: \"g\")\npublic fn g() -> Int { return 0 }\n",
    );
}

#[test]
fn line_breaks_blank_lines_and_the_end_of_the_file_are_kept() {
    unchanged("");
    unchanged("\n\n");
    formats("  \t\n \n", "\n\n");
    formats(
        "fn f() {}   \n\n\n\nfn g() {}",
        "fn f() {}\n\n\n\nfn g() {}",
    );
    formats(
        "fn f() {\r\n a()\r\n\r\n}\r\n",
        "fn f() {\r\n    a()\r\n\r\n}\r\n",
    );
    // Mixed endings stay mixed.
    unchanged("fn f() {}\r\nfn g() {}\n");
}

#[test]
fn comments_keep_their_text_and_order() {
    formats(
        "// é 😀  \nfn f(){ // open\n// inside\n\n  x()    // aligned\n  y()// close\n// end\n}\n// after",
        "// é 😀  \nfn f() { // open\n    // inside\n\n    x()    // aligned\n    y() // close\n    // end\n}\n// after",
    );
}

#[test]
fn literals_escapes_and_interpolations_are_never_touched() {
    body(
        "x = \"  a\\n\\t\\\" \\( 1+f( \"b\" ) ) é \"\ny = '\\''\nz = \"\"\"\n   raw   \n\t  \"\"\"\nw = 007 + 1.50",
        "    x = \"  a\\n\\t\\\" \\( 1+f( \"b\" ) ) é \"\n    y = '\\''\n    z = \"\"\"\n   raw   \n\t  \"\"\"\n    w = 007 + 1.50",
    );
}

#[test]
fn a_list_closed_on_its_own_line_gets_a_trailing_comma() {
    for (source, expected) in [
        (
            "fn f(\na: Int,\nb: Int\n) {}",
            "fn f(\n    a: Int,\n    b: Int,\n) {}",
        ),
        ("struct S {\na: Int\n}", "struct S {\n    a: Int,\n}"),
        (
            "enum E {\ncase a(\nInt\n)\n}",
            "enum E {\n    case a(\n        Int,\n    )\n}",
        ),
        (
            "fn f(a: (\nInt,\nInt\n)) {}",
            "fn f(a: (\n    Int,\n    Int,\n)) {}",
        ),
        (
            "fn f() {\ng(\n1, // one\n2 // two\n)\n}",
            "fn f() {\n    g(\n        1, // one\n        2, // two\n    )\n}",
        ),
        (
            "fn f() {\nx = [\n1\n]\ny = (\n1,\n2\n)\nz = g(a: 1\n)\n}",
            "fn f() {\n    x = [\n        1,\n    ]\n    y = (\n        1,\n        2,\n    )\n    z = g(a: 1,\n    )\n}",
        ),
        (
            "struct P { x: Int }\nfn f() {\np = P(\nx: 1\n)\nswitch p {\ncase .a(\nq\n): g()\n}\nconst (\na,\nb\n) = p\n}",
            "struct P { x: Int }\nfn f() {\n    p = P(\n        x: 1,\n    )\n    switch p {\n    case .a(\n        q,\n    ): g()\n    }\n    const (\n        a,\n        b,\n    ) = p\n}",
        ),
    ] {
        formats(source, expected);
    }
}

#[test]
fn no_comma_where_none_is_allowed_or_needed() {
    for source in [
        // Closed on the line of the last element, empty, or already there.
        "fn f() {\n    g(1, 2)\n    g(\n    )\n    g(\n        1,\n    )\n}\n",
        // A parenthesized expression or type would become a tuple.
        "fn f(a: (\n    Int\n)) {\n    x = (\n        1\n    )\n}\n",
        // Generic lists take no trailing comma.
        "fn f<\n    T,\n    U\n>(a: Array<\n    T\n>) {}\n",
    ] {
        let formatted = format(source).expect("valid");
        assert_eq!(
            formatted.matches(',').count(),
            source.matches(',').count(),
            "{source:?} -> {formatted:?}"
        );
    }
}

#[test]
fn invalid_sources_are_refused() {
    for source in ["fn f( {}", "fn f() { \"open }", "§", "\u{feff}fn f() {}"] {
        assert!(
            matches!(format(source), Err(FormatError::Invalid(_))),
            "{source:?}"
        );
    }
    for (source, character) in [
        ("fn f() {}\rfn g() {}", '\r'),
        ("fn f() {}\u{2028}", '\u{2028}'),
        ("fn\u{c}f() {}", '\u{c}'),
    ] {
        assert_eq!(
            format(source),
            Err(FormatError::LineBreakCharacter { line: 1, character })
        );
    }
    // The same characters inside a comment or a literal are content.
    unchanged("// a\rb\u{2028}\nfn f() { x = \"\u{2028}\" }\n");
}

fn corpus(mut visit: impl FnMut(&std::path::Path, &str)) {
    fn walk(directory: &std::path::Path, visit: &mut dyn FnMut(&std::path::Path, &str)) {
        for entry in std::fs::read_dir(directory).expect("read directory") {
            let path = entry.expect("entry").path();
            let name = path.file_name().and_then(|name| name.to_str());
            if path.is_dir() {
                if !name.is_some_and(|name| name == "target" || name.starts_with('.')) {
                    walk(&path, visit);
                }
            } else if path
                .extension()
                .is_some_and(|extension| extension == "ashe")
            {
                visit(&path, &std::fs::read_to_string(&path).expect("read source"));
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // A packaged crate has no repository around it.
    if root.join("benchmarks").is_dir() {
        walk(&root, &mut visit);
    }
}

/// Significant tokens without any comma, so that only an added one differs.
fn words(source: &str) -> Vec<(TokenKind, &str)> {
    ashe_lexer::lex(source)
        .expect("lexes")
        .iter()
        .filter(|token| token.kind != TokenKind::Comma)
        .map(|token| (token.kind, &source[token.span.start..token.span.end]))
        .collect()
}

/// Every source of the repository that parses, as written and with its
/// whitespace stripped or multiplied.
#[test]
fn every_source_of_the_repository_formats_safely() {
    let mut count = 0;
    corpus(|path, source| {
        if parse(source).is_err() {
            return;
        }
        count += 1;
        let flat: String = source
            .lines()
            .map(|line| std::format!("{}\n", line.trim()))
            .collect();
        let wide: String = source
            .lines()
            .map(|line| std::format!("\t  {line}  \r\n"))
            .collect();
        for variant in [source, &flat, &wide] {
            // A multiline literal is content: skip variants that change one.
            if parse(variant).is_err() {
                continue;
            }
            let once = format(variant).unwrap_or_else(|error| panic!("{path:?}: {error}"));
            assert_eq!(format(&once).as_ref(), Ok(&once), "{path:?} not idempotent");
            assert_eq!(words(&once), words(variant), "{path:?}");
            assert_eq!(once.matches('\n').count(), variant.matches('\n').count());
        }
    });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        !root.join("benchmarks").is_dir() || count > 50,
        "only {count}"
    );
}

/// The structural comparison relies on every position being visited.
#[test]
fn every_position_of_a_program_is_visited() {
    corpus(|path, source| {
        let Ok(mut program) = parse(source) else {
            return;
        };
        program.shift_spans(1_000_000);
        let text = std::format!("{program:?}");
        for part in text.split("Span { start: ").skip(1) {
            let start: usize = part
                .split(',')
                .next()
                .and_then(|number| number.parse().ok())
                .expect("a number");
            assert!(
                start >= 1_000_000,
                "{path:?}: a span at {start} was skipped"
            );
        }
    });
}

/// Seeded mixes of fragments: whatever parses must format, stably, and the
/// self-check must never be what stops it.
#[test]
fn generated_programs_format_stably() {
    const FRAGMENTS: [&str; 44] = [
        " ", "  ", "\n", "\r\n", "// c\n", "a", "b", "1", "2.5", "\"s\"", "(", ")", "[", "]", "{",
        "}", ",", ":", ".", "..<", "+", "-", "*", "/", "<", ">", ">>", "=", "==", "!", "&", "|",
        "?", "??", "->", "if", "else", "switch", "case", "return", "const", "for", "in", "try",
    ];
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    };
    let mut parsed = 0;
    for _ in 0..200_000 {
        let fragments: String = (0..next(16))
            .map(|_| std::format!("{} ", FRAGMENTS[next(FRAGMENTS.len())]))
            .collect();
        let source = std::format!("fn f() {{ {fragments} }}");
        if parse(&source).is_err() {
            continue;
        }
        parsed += 1;
        match format(&source) {
            Ok(once) => assert_eq!(format(&once).as_ref(), Ok(&once), "{source:?}"),
            Err(error) => panic!("{source:?}: {error}"),
        }
    }
    assert!(parsed > 2_000, "only {parsed} parsed");
}

/// Found by fuzzing: joining `3 . 5` would read as one float literal.
#[test]
fn a_number_a_dot_and_a_number_written_apart_stay_apart() {
    body("x = a.0.1", "    x = a.0.1");
    body("x = 3. 5", "    x = 3. 5");
    body("x = 3 .5", "    x = 3. 5");
}

#[test]
fn generic_struct_and_enum_declarations_keep_tight_angles() {
    formats(
        "struct Pair < A , B : Equatable > {\n    first : A,\n    second : B\n}\nenum Maybe < T > {\n    case some ( T )\n}\n",
        "struct Pair<A, B: Equatable> {\n    first: A,\n    second: B,\n}\nenum Maybe<T> {\n    case some(T)\n}\n",
    );
}

#[test]
fn the_output_limit_is_exact_and_refuses_before_writing() {
    let source = "fn main() {\nif true {\nif true {\nprint( 1 )\n}\n}\n}\n";
    let formatted = format(source).expect("formats");
    let bytes = formatted.len();
    assert_eq!(
        crate::format_within(source, bytes + 1),
        Ok(formatted.clone())
    );
    assert_eq!(crate::format_within(source, bytes), Ok(formatted));
    assert_eq!(
        crate::format_within(source, bytes - 1),
        Err(FormatError::TooLarge { bytes })
    );
}
