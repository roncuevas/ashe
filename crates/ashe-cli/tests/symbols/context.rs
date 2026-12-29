//! `ashe context` (AI-3 delivery 3b): which declarations surround a target,
//! their text, and what a byte budget keeps.
//!
//! Expected texts, tiers and places are written by hand from the fixtures, so
//! no expectation comes from the binary under test.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::generated::{V1_MAIN, v1};
use super::support::*;

const TYPES: &str = "public protocol Named { var name: String { get } }
public struct Point { x: Int }
public struct Unused { y: Int }
public fn make(_ x: Int) -> Point { return Point(x: x) }
";

const MAIN: &str = "import Geo.Types

struct Tag: Named { name: String }

// Not part of the fragment.
public fn label<T: Named>(_ value: borrow T, _ at: Int) -> Point {
    // é: stays in the fragment
    print(value.name)
    return make(at)
}

fn first() { const p = label(Tag(name: \"a\"), 1) print(p.x) }

fn main() { first() const q = label(Tag(name: \"b\"), 2) print(q.x) }
";

const LABEL: &str = "Fixture.main#function:label";

const LABEL_SOURCE: &str = "fn label<T: Named>(_ value: borrow T, _ at: Int) -> Point {
    // é: stays in the fragment
    print(value.name)
    return make(at)
}";

/// `(tier, id, form, text)` of the whole context of `label`, in order.
const LABEL_ITEMS: [(u64, &str, &str, &str); 6] = [
    (0, LABEL, "source", LABEL_SOURCE),
    (
        1,
        "Fixture.Geo.Types#protocol:Named",
        "source",
        "protocol Named { var name: String { get } }",
    ),
    (
        1,
        "Fixture.Geo.Types#struct:Point",
        "source",
        "struct Point { x: Int }",
    ),
    (
        2,
        "Fixture.Geo.Types#function:make",
        "signature",
        "fn make(_ x: borrow Int) -> Point",
    ),
    (3, "Fixture.main#function:first", "signature", "fn first()"),
    (3, "Fixture.main#function:main", "signature", "fn main()"),
];

fn package(label: &str) -> PathBuf {
    write_package(label, &[("Geo/Types.ashe", TYPES), ("main.ashe", MAIN)])
}

fn context(root: &Path, selector: &[&str], budget: usize) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["context", "--format", "json"])
        .arg(root)
        .args(selector)
        .args(["--budget", &budget.to_string()])
        .output()
        .expect("run ashe context")
}

fn all(root: &Path, id: &str) -> Value {
    stdout_json(&context(root, &["--symbol", id], 1_000_000))
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().expect("an array")
}

fn items(value: &Value) -> Vec<(u64, &str, &str, &str)> {
    array(value, "items")
        .iter()
        .map(|item| {
            (
                item["tier"].as_u64().expect("tier"),
                item["id"].as_str().expect("id"),
                item["form"].as_str().expect("form"),
                item["text"].as_str().expect("text"),
            )
        })
        .collect()
}

/// `tier name form` of each item, for cases where the texts are not the point.
fn outline(value: &Value) -> Vec<String> {
    items(value)
        .into_iter()
        .map(|(tier, id, form, _)| {
            let name = id.rsplit(':').next().expect("a name");
            format!("{tier} {name} {form}")
        })
        .collect()
}

/// The names of the target an item's `uses` select.
fn used_text(source: &str, item: &Value) -> Vec<String> {
    array(item, "uses")
        .iter()
        .map(|range| {
            let start = range["start"].as_u64().expect("start") as usize;
            let end = range["end"].as_u64().expect("end") as usize;
            source[start..end].to_owned()
        })
        .collect()
}

#[test]
fn a_target_is_surrounded_by_what_it_names_and_who_uses_it() {
    let root = package("context-tiers");
    let value = all(&root, LABEL);
    assert_eq!(value["command"], "context");
    assert_eq!(value["target"], LABEL);
    assert_eq!(value["truncated"], false);
    assert!(array(&value, "omitted").is_empty());
    assert_eq!(items(&value), LABEL_ITEMS);
    let used: usize = LABEL_ITEMS.iter().map(|item| item.3.len()).sum();
    assert_eq!(value["budget"]["unit"], "utf8CodeBytes");
    assert_eq!(value["budget"]["used"], used);
    for item in array(&value, "items") {
        let expected = if item["tier"] == 3 {
            vec!["label".to_owned()]
        } else {
            Vec::new()
        };
        assert_eq!(used_text(MAIN, item), expected, "{}", item["id"]);
    }
    assert_eq!(array(&value, "items")[0]["visibility"], "public");
}

/// Every budget gives a prefix of the whole answer, the rest listed with the
/// bytes it would take; sizes are UTF-8 bytes, not characters.
#[test]
fn a_budget_keeps_a_prefix_and_names_what_it_left_out() {
    let root = package("context-budget");
    let lengths = LABEL_ITEMS.map(|item| item.3.len());
    assert!(
        lengths[0] > LABEL_SOURCE.chars().count(),
        "a multibyte text"
    );
    let mut total = 0;
    let mut steps = Vec::new();
    for length in lengths {
        total += length;
        steps.push(total);
    }
    for (kept, &used) in steps
        .iter()
        .enumerate()
        .map(|(index, used)| (index + 1, used))
    {
        // Exactly enough for `kept` items, and one byte short of the next.
        let next = steps.get(kept).map_or(used + 10, |next| next - 1);
        for budget in [used, next] {
            let value = stdout_json(&context(&root, &["--symbol", LABEL], budget));
            assert_eq!(items(&value), LABEL_ITEMS[..kept], "budget {budget}");
            assert_eq!(value["budget"]["limit"], budget);
            assert_eq!(value["budget"]["used"], used);
            assert_eq!(value["truncated"], kept < LABEL_ITEMS.len());
            let omitted: Vec<_> = array(&value, "omitted")
                .iter()
                .map(|entry| {
                    (
                        entry["tier"].as_u64().expect("tier"),
                        entry["id"].as_str().expect("id"),
                        entry["bytes"].as_u64().expect("bytes") as usize,
                    )
                })
                .collect();
            let expected: Vec<_> = LABEL_ITEMS[kept..]
                .iter()
                .map(|item| (item.0, item.1, item.3.len()))
                .collect();
            assert_eq!(omitted, expected, "budget {budget}");
        }
    }

    let short = context(&root, &["--symbol", LABEL], LABEL_SOURCE.len() - 1);
    let message = stderr(&short);
    assert_eq!(failure_codes(&short), ["context.budget_too_small"]);
    assert!(
        message.contains(&format!("takes {} bytes", LABEL_SOURCE.len())),
        "{message}"
    );
}

/// An item that does not fit ends the answer even if a later one would fit.
#[test]
fn nothing_is_taken_past_the_first_item_that_does_not_fit() {
    let root = write_package(
        "context-prefix",
        &[(
            "main.ashe",
            "struct Wide { first: Int, second: Int, third: Int }
struct Z { a: Int }
fn take(_ w: borrow Wide, _ z: borrow Z) {}
fn main() {}
",
        )],
    );
    let target = "fn take(_ w: borrow Wide, _ z: borrow Z) {}";
    let narrow = "struct Z { a: Int }";
    let value = stdout_json(&context(
        &root,
        &["--symbol", "Fixture.main#function:take"],
        target.len() + narrow.len(),
    ));
    assert_eq!(outline(&value), ["0 take source"]);
    let omitted: Vec<_> = array(&value, "omitted")
        .iter()
        .map(|entry| entry["id"].as_str().expect("id"))
        .collect();
    assert_eq!(
        omitted,
        ["Fixture.main#struct:Wide", "Fixture.main#struct:Z"]
    );
}

#[test]
fn texts_come_from_the_hashed_files_and_match_the_listing() {
    let root = package("context-sources");
    let value = all(&root, LABEL);
    let listing = stdout_json(&symbols(&root));
    let mut files = Vec::new();
    for item in array(&value, "items") {
        let file = item["file"].as_str().expect("file");
        let source = fs::read_to_string(root.join(file)).expect("read");
        let start = item["range"]["start"].as_u64().expect("start") as usize;
        let end = item["range"]["end"].as_u64().expect("end") as usize;
        let listed = array(&listing, "symbols")
            .iter()
            .find(|symbol| symbol["id"] == item["id"])
            .expect("listed");
        assert_eq!(listed["range"], item["range"], "{}", item["id"]);
        if item["form"] == "source" {
            assert_eq!(item["text"], source[start..end]);
        } else {
            assert_eq!(item["text"], listed["signature"]);
        }
        let digest: String = Sha256::digest(&source)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        files.push((file.to_owned(), digest));
    }
    files.sort();
    files.dedup();
    let reported: Vec<_> = array(&value, "files")
        .iter()
        .map(|entry| {
            (
                entry["file"].as_str().expect("file").to_owned(),
                entry["sha256"].as_str().expect("digest").to_owned(),
            )
        })
        .collect();
    assert_eq!(reported, files);
    let again = context(&root, &["--symbol", LABEL], 1_000_000);
    assert_eq!(
        again.stdout,
        context(&root, &["--symbol", LABEL], 1_000_000).stdout
    );
}

/// Types and protocols are named by users that have no signature, which are
/// then shown whole.
#[test]
fn users_of_types_and_protocols_are_shown() {
    let root = package("context-type-targets");
    let point = all(&root, "Fixture.Geo.Types#struct:Point");
    assert_eq!(
        outline(&point),
        ["0 Point source", "3 make signature", "3 label signature"]
    );
    // `make` names it twice: in its result and in the literal.
    let make = &array(&point, "items")[1];
    assert_eq!(used_text(TYPES, make), ["Point", "Point"]);

    let named = all(&root, "Fixture.Geo.Types#protocol:Named");
    assert_eq!(
        outline(&named),
        ["0 Named source", "3 Tag source", "3 label signature"]
    );
    let tag = &array(&named, "items")[1];
    assert_eq!(tag["text"], "struct Tag: Named { name: String }");
    assert_eq!(used_text(MAIN, tag), ["Named"]);
}

/// Direct edges only, each declaration once, and never the target again.
#[test]
fn edges_are_direct_and_deduplicated() {
    let root = write_package(
        "context-edges",
        &[(
            "main.ashe",
            "struct Deep { n: Int }
fn third(_ d: borrow Deep) -> Int { return d.n }
fn second(_ n: copy Int) -> Int { if n > 0 { return first(n - 1) } return third(Deep(n: n)) }
fn first(_ n: copy Int) -> Int { if n > 1 { return first(n - 1) } return second(n) }
fn main() { print(second(1)) }
",
        )],
    );
    let value = all(&root, "Fixture.main#function:first");
    // `second` both is called and calls; `third` and `Deep` are two steps away.
    assert_eq!(outline(&value), ["0 first source", "2 second signature"]);
    assert_eq!(
        array(&value, "items")[1]["uses"].as_array().map(Vec::len),
        Some(1)
    );
}

#[test]
fn a_position_selects_the_declaration_that_holds_it() {
    let root = package("context-position");
    let inside = MAIN
        .find("print(value.name)")
        .expect("in `label`")
        .to_string();
    let value = stdout_json(&context(
        &root,
        &["--file", "Sources/main.ashe", "--offset", &inside],
        1_000_000,
    ));
    assert_eq!(value["target"], LABEL);
    assert_eq!(items(&value), LABEL_ITEMS);

    let comment = MAIN.find("// Not part").expect("outside").to_string();
    let code = |selector: &[&str]| failure_codes(&context(&root, selector, 1_000_000));
    assert_eq!(
        code(&["--file", "Sources/main.ashe", "--offset", &comment]),
        ["context.no_declaration_at_position"]
    );
    assert_eq!(
        code(&[
            "--file",
            "Sources/main.ashe",
            "--offset",
            &usize::MAX.to_string()
        ]),
        ["context.no_declaration_at_position"]
    );
    assert_eq!(
        code(&["--file", "Sources/absent.ashe", "--offset", "0"]),
        ["query.unknown_file"]
    );
    assert_eq!(
        code(&["--symbol", "Fixture.main#struct:Tag.name"]),
        ["context.unsupported_target"]
    );
    assert_eq!(
        code(&["--symbol", "Fixture.main#function:label/param:at@0"]),
        ["context.unsupported_target"]
    );
    assert_eq!(
        code(&["--symbol", "Fixture.main#function:absent"]),
        ["query.unknown_symbol"]
    );
}

#[test]
fn incomplete_requests_are_usage_errors() {
    let root = package("context-usage");
    for arguments in [
        &["--symbol", LABEL][..],
        &["--budget", "10"],
        &["--symbol", LABEL, "--budget", "-1"],
        &[
            "--symbol",
            LABEL,
            "--file",
            "Sources/main.ashe",
            "--budget",
            "1",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["context", "--format", "json"])
            .arg(&root)
            .args(arguments)
            .output()
            .expect("run ashe context");
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
    }
}

/// Dependency and `Std` declarations appear as what the target names; their own
/// uses of a target are not users.
#[test]
fn dependencies_and_the_standard_library_are_named_but_not_users() {
    let app = write_package(
        "context-dependency",
        &[(
            "main.ashe",
            "import Lib.Api
import Std.Math
fn main() {
    print(twice(minInt(1, 2)))
}
",
        )],
    );
    let library = app.parent().expect("parent").join(format!(
        "{}-lib",
        app.file_name().expect("name").to_string_lossy()
    ));
    fs::create_dir_all(library.join("Sources")).expect("create");
    fs::write(
        library.join("Package.ashe"),
        "package \"Lib\" {\n    version \"0.1.0\"\n}\n",
    )
    .expect("write");
    fs::write(
        library.join("Sources/Api.ashe"),
        "public fn twice(_ n: copy Int) -> Int { return n * 2 }
public fn four() -> Int { return twice(2) }
",
    )
    .expect("write");
    fs::write(
        app.join("Package.ashe"),
        format!(
            "package \"Fixture\" {{\n    version \"0.1.0\"\n    dependencies {{ package \"Lib\" path \"../{}\" }}\n}}\n",
            library.file_name().expect("name").to_string_lossy()
        ),
    )
    .expect("write manifest");

    let main = all(&app, "Fixture.main#function:main");
    assert_eq!(
        outline(&main),
        ["0 main source", "2 twice signature", "2 minInt signature"]
    );
    let origins: Vec<_> = array(&main, "items")
        .iter()
        .map(|item| item["origin"].as_str().expect("origin"))
        .collect();
    assert_eq!(origins, ["source", "dependency", "std"]);

    let twice = all(&app, "Lib.Api#function:twice");
    assert_eq!(outline(&twice), ["0 twice source", "3 main signature"]);
}

/// A generated function's body is a placeholder, so only its signature is given.
#[test]
fn generated_functions_are_signatures() {
    let root = v1();
    let main = V1_MAIN.replace(
        "fn main() {}",
        "fn main() {\n    do {\n        print(try normalize(\"{}\"))\n    } catch error {\n        print(0)\n    }\n}",
    );
    fs::write(root.join("Sources/main.ashe"), main).expect("write source");
    let value = all(&root, "Demo.JSON#function:normalize");
    let target = &array(&value, "items")[0];
    assert_eq!(target["form"], "signature");
    assert_eq!(target["origin"], "generated");
    assert!(
        target["text"]
            .as_str()
            .expect("text")
            .starts_with("fn normalize(")
    );
    assert!(outline(&value).contains(&"3 main signature".to_owned()));
}
