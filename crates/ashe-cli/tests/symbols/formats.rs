//! The formats and the response budget of the query commands (AI-5.1). The
//! JSON document is the oracle: `json-min` must parse to it and `text` must
//! decode to it.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

use super::support::*;

#[path = "../../src/response/decode.rs"]
mod decode;

const SHAPES: &str = "public protocol Named { var name: String { get } }
public struct Point: Named { name: String, x: Int }
public enum Shape { case dot(Point) case empty }
public fn label<T: Named>(_ value: borrow T) -> String { return value.name }
";

const MAIN: &str = "import Geo.Shapes

typealias Pair = (Int, Array<Point>)

foreign \"C\" from \"m\" {
    fn fabs(_ value: Float64) -> Float64
}

fn texts() -> String {
    // é 🦀 \"quoted\" and item 0 source
    const long = \"\"\"
    omitted 1 2 looks.like#a:line
      indented } {
    \"\"\"
    return long
}

fn paired(_ value: borrow Int, _ at: copy Int) -> Pair {
    return (value, [Point(name: \"p\", x: at)])
}

fn main() {
    const point = Point(name: \"a b\", x: 1)
    const pair = paired(point.x, 2)
    print(label(point))
    print(texts())
    print(pair.0)
}
";

fn fixture() -> std::path::PathBuf {
    // The package root itself has a space: no response holds absolute paths.
    write_package(
        "formats with space",
        &[("main.ashe", MAIN), ("Geo/Shapes.ashe", SHAPES)],
    )
}

fn run(root: &Path, command: &str, format: &str, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args([command, "--format", format])
        .arg(root)
        .args(extra)
        .output()
        .expect("run ashe")
}

fn printed(output: &Output) -> String {
    assert!(output.status.success(), "{}", stderr(output));
    String::from_utf8(output.stdout.clone()).expect("UTF-8")
}

/// The queries of the four commands, over every kind of record they print.
fn queries() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("symbols", vec![]),
        (
            "context",
            vec![
                "--symbol",
                "Fixture.main#function:main",
                "--budget",
                "100000",
            ],
        ),
        (
            "context",
            vec![
                "--symbol",
                "Fixture.main#function:texts",
                "--budget",
                "100000",
            ],
        ),
        (
            "context",
            vec![
                "--symbol",
                "Fixture.Geo.Shapes#struct:Point",
                "--budget",
                "60",
            ],
        ),
        (
            "references",
            vec!["--symbol", "Fixture.Geo.Shapes#struct:Point"],
        ),
        (
            "references",
            vec!["--symbol", "Fixture.Geo.Shapes#struct:Point.name"],
        ),
        (
            "references",
            vec!["--symbol", "Fixture.Geo.Shapes#enum:Shape"],
        ),
        ("types", vec!["--file", "Sources/main.ashe"]),
        ("types", vec!["--file", "Sources/main.ashe", "--limit", "2"]),
    ]
}

#[test]
fn every_format_carries_the_document() {
    let root = fixture();
    for (command, extra) in queries() {
        let pretty = printed(&run(&root, command, "json", &extra));
        let document: Value = serde_json::from_str(&pretty).expect("JSON");

        let min = printed(&run(&root, command, "json-min", &extra));
        assert_eq!(min.lines().count(), 1, "{command}");
        assert_eq!(serde_json::from_str::<Value>(&min).unwrap(), document);
        assert!(min.len() < pretty.len());

        let text = printed(&run(&root, command, "text", &extra));
        assert_eq!(
            decode::decode(&text),
            document,
            "{command} {extra:?}\n{text}"
        );
        assert!(text.len() < min.len(), "{command}");
        // Deterministic, byte for byte.
        assert_eq!(text, printed(&run(&root, command, "text", &extra)));
    }
}

/// Every limit up to the whole response: never over it, never fewer records
/// for more bytes, always a valid document.
fn every_limit(command: &str, extra: &[&str], records: &str, key: &str) {
    let root = fixture();
    for format in ["json", "json-min", "text"] {
        let parse = |text: &str| -> Value {
            if format == "text" {
                decode::decode(text)
            } else {
                serde_json::from_str(text).expect("JSON")
            }
        };
        let full = parse(&printed(&run(&root, command, format, extra)));
        let full = full[records].as_array().expect("records");
        let budgeted = |limit: usize| {
            let limit = limit.to_string();
            let mut arguments = extra.to_vec();
            arguments.extend(["--max-response", &limit]);
            run(&root, command, format, &arguments)
        };
        let ample = printed(&budgeted(1_000_000)).len();
        let (mut least, mut seen) = (None, 0);
        // Every byte of a small range, then a stride, then the end.
        for limit in (1..=ample + 8).filter(|n| *n < 40 || n % 7 == 0 || *n + 24 > ample) {
            let output = budgeted(limit);
            if !output.status.success() {
                assert!(least.is_none(), "{format}: {limit} fails after {least:?}");
                assert_eq!(failure_codes(&output), [key], "{format} {limit}");
                continue;
            }
            least.get_or_insert(limit);
            assert!(output.stdout.len() <= limit, "{format}: {limit}");
            let document = parse(&printed(&output));
            let got = document[records].as_array().expect("records");
            assert!(got.len() >= seen, "{format}: {limit}");
            seen = got.len();
            assert_eq!(got[..], full[..got.len()], "{format}: a prefix");
            let dropped = full.len() - got.len();
            if command == "symbols" {
                assert_eq!(document["omittedCount"], dropped);
                assert_eq!(document["truncated"], dropped > 0);
            }
        }
        assert_eq!(seen, full.len(), "{format}: an ample limit returns all");
        // The stated minimum is enough, and one byte less is not.
        let message = stderr(&budgeted(1));
        let needed: usize = message
            .split("takes ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|number| number.parse().ok())
            .expect("the diagnostic states the bytes needed");
        assert!(budgeted(needed).status.success(), "{format}: {needed}");
        assert!(!budgeted(needed - 1).status.success(), "{format}: {needed}");
    }
}

#[test]
fn symbols_stay_within_every_response_limit() {
    every_limit("symbols", &[], "symbols", "query.response_budget_too_small");
}

#[test]
fn context_stays_within_every_response_limit() {
    let extra = [
        "--symbol",
        "Fixture.main#function:main",
        "--budget",
        "100000",
    ];
    every_limit(
        "context",
        &extra,
        "items",
        "context.response_budget_too_small",
    );
}

/// The limit counts bytes, not characters: the target holds `é` and `🦀`.
#[test]
fn context_counts_the_bytes_of_multibyte_source() {
    let extra = [
        "--symbol",
        "Fixture.main#function:texts",
        "--budget",
        "100000",
    ];
    every_limit(
        "context",
        &extra,
        "items",
        "context.response_budget_too_small",
    );
}

#[test]
fn context_counts_every_declaration_it_leaves_out() {
    let root = fixture();
    let base = [
        "--symbol",
        "Fixture.main#function:main",
        "--budget",
        "100000",
    ];
    let all: Value = serde_json::from_str(&printed(&run(&root, "context", "json", &base))).unwrap();
    let total = all["items"].as_array().unwrap().len();
    for limit in (1000..4000).step_by(100) {
        let limit = limit.to_string();
        let mut extra = base.to_vec();
        extra.extend(["--max-response", &limit]);
        let value: Value =
            serde_json::from_str(&printed(&run(&root, "context", "json", &extra))).unwrap();
        let items = value["items"].as_array().unwrap();
        assert_eq!(
            value["omittedCount"].as_u64().unwrap() as usize,
            total - items.len()
        );
        assert!(value["omitted"].as_array().unwrap().len() <= total - items.len());
        let used: usize = items
            .iter()
            .map(|i| i["text"].as_str().unwrap().len())
            .sum();
        assert_eq!(value["budget"]["used"], used);
        for file in value["files"].as_array().unwrap() {
            assert!(items.iter().any(|item| item["file"] == file["file"]));
        }
    }
}

#[test]
fn an_empty_listing_and_bad_options() {
    let empty = write_package("formats-empty", &[("Lib.ashe", "// nothing\n")]);
    let text = printed(&run(&empty, "symbols", "text", &[]));
    assert_eq!(text, "ashe-text 1 symbols 1\n");
    let text = printed(&run(&empty, "symbols", "text", &["--max-response", "200"]));
    assert_eq!(decode::decode(&text)["omittedCount"], 0);
    let small = run(&empty, "symbols", "json", &["--max-response", "3"]);
    assert_eq!(failure_codes(&small), ["query.response_budget_too_small"]);

    let root = fixture();
    for (command, format, extra) in [
        ("symbols", "yaml", vec![]),
        ("symbols", "json", vec!["--max-response", "x"]),
        (
            "types",
            "json",
            vec!["--file", "Sources/main.ashe", "--max-response", "10"],
        ),
        (
            "references",
            "json",
            vec![
                "--symbol",
                "Fixture.main#function:main",
                "--max-response",
                "10",
            ],
        ),
    ] {
        // A usage error: the help text on stdout, no document.
        let output = run(&root, command, format, &extra);
        assert_eq!(output.status.code(), Some(2), "{command} {extra:?}");
    }
}
