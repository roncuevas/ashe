//! `ashe references` for parameters and local bindings (AI-2 slice 2b-1).
//!
//! The expectations are written into the fixture by hand: `⟦=A:x⟧` defines the
//! binding tagged `A`, and `⟦A:x⟧` is a use of it. The markers are removed
//! before the package is written.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::support::*;

#[derive(Default)]
pub(super) struct Binding {
    pub(super) name: String,
    pub(super) definition: Option<(usize, usize)>,
    pub(super) uses: Vec<(usize, usize)>,
}

/// Removes the markers, returning the source and the binding of each tag.
pub(super) fn annotated(marked: &str) -> (String, BTreeMap<String, Binding>) {
    let mut source = String::new();
    let mut bindings = BTreeMap::<String, Binding>::new();
    let mut rest = marked;
    while let Some(open) = rest.find('⟦') {
        source.push_str(&rest[..open]);
        let after = &rest[open + '⟦'.len_utf8()..];
        let close = after.find('⟧').expect("closed marker");
        let (tag, name) = after[..close].split_once(':').expect("tag:name");
        let range = (source.len(), source.len() + name.len());
        let (tag, defines) = match tag.strip_prefix('=') {
            Some(tag) => (tag, true),
            None => (tag, false),
        };
        let binding = bindings.entry(tag.to_owned()).or_default();
        binding.name = name.to_owned();
        if defines {
            assert!(binding.definition.replace(range).is_none(), "{tag}");
        } else {
            binding.uses.push(range);
        }
        source.push_str(name);
        rest = &after[close + '⟧'.len_utf8()..];
    }
    source.push_str(rest);
    (source, bindings)
}

const MAIN: &str = r#"struct Point { x: Int }
enum Choice {
    case both(Int, Int)
    case none
}
enum Failure { case bad }

fn origin() -> Int { return 0 }
fn may() throws Failure { throw Failure.bad }
fn labelled(count ⟦=LA:total⟧: Int, with ⟦=LB:inner⟧: Int) -> Int { return ⟦LA:total⟧ + ⟦LB:inner⟧ }
fn same(same ⟦=SM:same⟧: Int) -> Int { return ⟦SM:same⟧ }
fn first<T>(_ ⟦=G:value⟧: own T) -> T { return ⟦G:value⟧ }
fn bump(_ ⟦=BM:target⟧: borrow mutable Int) { ⟦BM:target⟧ = ⟦BM:target⟧ + 1 }

fn scopes(_ ⟦=P:i⟧: copy Int) {
    for ⟦=F:i⟧ in 0..<⟦P:i⟧ {
        print(⟦F:i⟧)
    }
    print(⟦P:i⟧)
    if true {
        const ⟦=S1:x⟧ = 1
        print(⟦S1:x⟧)
    }
    if true {
        const ⟦=S2:x⟧ = 2
        print((⟦S2:x⟧))
    }
    const ⟦=X:x⟧: Int? = 3
    if const ⟦=IC:x⟧ = ⟦X:x⟧ {
        print(⟦IC:x⟧)
    } else {
        const kept: Int? = ⟦X:x⟧
    }
    const ⟦=E:e⟧ = 4
    do {
        try may()
        print(⟦E:e⟧)
    } catch ⟦=CE:e⟧ {
        print("caught")
    }
    print(⟦E:e⟧)
}

fn patterns() {
    const (⟦=TA:left⟧, ⟦=TB:right⟧) = (1, 2)
    switch Choice.both(⟦TA:left⟧, ⟦TB:right⟧) {
    case .both(⟦=PA:a⟧, ⟦=PB:b⟧):
        print(⟦PA:a⟧ + ⟦PB:b⟧)
    case .none:
        print(⟦TA:left⟧)
    }
    var ⟦=V:values⟧ = [⟦TA:left⟧]
    ⟦V:values⟧.append(⟦TB:right⟧)
    ⟦V:values⟧[0] = ⟦V:values⟧.count
    for ⟦=EL:element⟧ in ⟦V:values⟧ {
        print("é \(⟦EL:element⟧ + ⟦TA:left⟧)")
    }
    var ⟦=PT:point⟧ = Point(x: ⟦TA:left⟧)
    ⟦PT:point⟧.x = ⟦PT:point⟧.x + 1
    var ⟦=N:number⟧ = 0
    bump(⟦N:number⟧)
    ⟦N:number⟧ = ⟦N:number⟧ + 1
    var ⟦=W:n⟧ = 0
    while ⟦W:n⟧ < 2 {
        ⟦W:n⟧ = ⟦W:n⟧ + 1
    }
    unsafe {
        const ⟦=U:hidden⟧ = ⟦W:n⟧
        print(⟦U:hidden⟧)
    }
}

fn operators(_ ⟦=OP:amount⟧: Int) -> Int {
    const ⟦=CK:checked⟧ = ⟦OP:amount⟧.checkedAdd(⟦OP:amount⟧)
    const ⟦=PR:pair⟧ = (⟦OP:amount⟧.wrappingAdd(1), Float64(⟦OP:amount⟧))
    const ⟦=CV:converted⟧ = Int(exactly: ⟦PR:pair⟧.1)
    const ⟦=AR:items⟧ = [⟦OP:amount⟧, -⟦OP:amount⟧]
    const ⟦=IX:index⟧ = 0
    const ⟦=GT:got⟧ = ⟦AR:items⟧.checkedAt(⟦IX:index⟧)
    switch ⟦CK:checked⟧ {
    case .success(⟦=OK:sum⟧):
        return ⟦OK:sum⟧ + ⟦AR:items⟧[⟦IX:index⟧] + ⟦PR:pair⟧.0
    case .failure(⟦=ER:problem⟧):
        return ⟦OP:amount⟧
    }
}

fn collisions() {
    const ⟦=CO:origin⟧ = 1
    const ⟦=CP:Point⟧ = 2
    print(⟦CO:origin⟧ + ⟦CP:Point⟧)
    print(Point(x: 1).x)
}

async fn later(_ ⟦=LT:base⟧: copy Int) -> Int { return ⟦LT:base⟧ }

fn tasks(_ ⟦=TP:seed⟧: Int) {
    const ⟦=C:captured⟧ = 1
    taskgroup {
        async const ⟦=AC:pending⟧ = later(⟦C:captured⟧)
        const ⟦=AW:ready⟧ = await ⟦AC:pending⟧
        print(⟦AW:ready⟧)
        const ⟦=FU:future⟧ = later(1)
        task {
            const ⟦=MV:moved⟧ = await ⟦FU:future⟧
            print(⟦MV:moved⟧)
        }
        task {
            print(⟦C:captured⟧ + ⟦TP:seed⟧)
            taskgroup {
                task {
                    print(⟦C:captured⟧)
                }
            }
        }
    }
    print(⟦C:captured⟧)
}

fn main() {
    print(labelled(count: 1, with: 2))
    print(first(1))
    print(operators(1))
    scopes(1)
    patterns()
    collisions()
    tasks(2)
}
"#;

fn fixture(label: &str) -> (PathBuf, String, BTreeMap<String, Binding>) {
    let (source, bindings) = annotated(MAIN);
    let root = write_package(label, &[("main.ashe", &source)]);
    (root, source, bindings)
}

fn references(root: &Path, selector: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["references", "--format", "json"])
        .arg(root)
        .args(selector)
        .output()
        .expect("run ashe references")
}

fn at(root: &Path, offset: usize) -> Output {
    let offset = offset.to_string();
    references(root, &["--file", "Sources/main.ashe", "--offset", &offset])
}

fn range(place: &Value) -> (usize, usize) {
    let end = |key| place["range"][key].as_u64().expect("offset") as usize;
    (end("start"), end("end"))
}

fn ranges(value: &Value) -> Vec<(usize, usize)> {
    value["references"]
        .as_array()
        .expect("references")
        .iter()
        .map(range)
        .collect()
}

#[test]
fn every_binding_has_exactly_its_hand_written_uses() {
    let (root, source, bindings) = fixture("locals");
    let digest: String = Sha256::digest(source.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    for (tag, binding) in &bindings {
        let definition = binding.definition.expect("a definition");
        let found = stdout_json(&at(&root, definition.0));
        assert_eq!(range(&found["target"]), definition, "{tag}");
        assert_eq!(found["target"]["name"], binding.name.as_str(), "{tag}");
        assert_eq!(ranges(&found), binding.uses, "{tag}");
        assert_eq!(found["files"][0]["sha256"], digest.as_str(), "{tag}");

        let id = found["target"]["id"].as_str().expect("id");
        let kind = found["target"]["kind"].as_str().expect("kind");
        assert!(matches!(kind, "parameter" | "local"), "{tag} {kind}");
        let suffix = format!("/{kind}:{}@{}", binding.name, definition.0);
        assert!(id.starts_with("Fixture.main#function:"), "{id}");
        assert!(id.ends_with(&suffix), "{tag}: {id} {suffix}");
        assert_eq!(
            stdout_json(&references(&root, &["--symbol", id])),
            found,
            "{tag}"
        );
        for used in &binding.uses {
            assert_eq!(stdout_json(&at(&root, used.0)), found, "{tag} at {used:?}");
        }
    }
}

const PARAMETERS: &[&str] = &["BM", "D", "G", "LA", "LB", "LT", "OP", "P", "SM", "TP"];

/// Every identifier offset of the fixture that is not marked names no binding,
/// so nothing is reported beyond the hand-written places.
#[test]
fn unmarked_names_are_not_bindings() {
    let (root, source, bindings) = fixture("locals-unmarked");
    let marked: Vec<(usize, usize)> = bindings
        .values()
        .flat_map(|binding| binding.definition.into_iter().chain(binding.uses.clone()))
        .collect();
    let names: std::collections::BTreeSet<&str> = bindings
        .values()
        .map(|binding| binding.name.as_str())
        .collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut checked = 0;
    for name in names {
        for (start, _) in source.match_indices(name) {
            let whole =
                !source[..start].ends_with(word) && !source[start + name.len()..].starts_with(word);
            if !whole || marked.iter().any(|range| range.0 == start) {
                continue;
            }
            checked += 1;
            let output = at(&root, start);
            if output.status.success() {
                let kind = stdout_json(&output)["target"]["kind"].clone();
                assert!(
                    kind != "parameter" && kind != "local",
                    "{name} at {start}: {kind}"
                );
            } else {
                assert_eq!(failure_codes(&output), ["query.no_symbol_at_position"]);
            }
        }
    }
    assert!(checked > 0, "labels, fields and declarations share names");
}

#[test]
fn kinds_distinguish_parameters_from_locals() {
    let (root, _, bindings) = fixture("locals-kinds");
    for (tag, binding) in &bindings {
        let found = stdout_json(&at(&root, binding.definition.expect("definition").0));
        let expected = if PARAMETERS.contains(&tag.as_str()) {
            "parameter"
        } else {
            "local"
        };
        assert_eq!(found["target"]["kind"], expected, "{tag}");
    }
}

/// Renaming a binding and exactly its reported uses keeps the package
/// analyzable with the same number of uses. With shadowing an omitted use can
/// also compile, so the hand-written lists above carry completeness.
#[test]
fn renaming_a_binding_with_its_uses_preserves_them() {
    let (root, source, bindings) = fixture("locals-rename");
    for (tag, binding) in &bindings {
        let definition = binding.definition.expect("a definition");
        let mut places = binding.uses.clone();
        places.push(definition);
        places.sort_unstable();
        let renamed_name = format!("renamed_{tag}");
        let mut renamed = source.clone();
        for &(start, end) in places.iter().rev() {
            renamed.replace_range(start..end, &renamed_name);
        }
        fs::write(root.join("Sources/main.ashe"), &renamed).expect("write source");
        let before = places.iter().filter(|place| place.0 < definition.0).count();
        let shift = before * (renamed_name.len() - binding.name.len());
        let found = stdout_json(&at(&root, definition.0 + shift));
        assert_eq!(found["target"]["name"], renamed_name.as_str(), "{tag}");
        assert_eq!(ranges(&found).len(), binding.uses.len(), "{tag}");
    }
}

const HELPER: &str = r#"public fn double(_ ⟦=D:value⟧: Int) -> Int {
    return ⟦D:value⟧ + ⟦D:value⟧
}
"#;

/// Offsets are per file even though the analyzer sees one combined source, a
/// library needs no `main`, and repeated queries are byte-identical.
#[test]
fn later_modules_of_a_library_use_their_own_offsets() {
    let (helper, bindings) = annotated(HELPER);
    let other = "public fn first(_ n: Int) -> Int {\n    const kept = n\n    return kept\n}\n";
    let root = write_package("locals-library", &[("A.ashe", other), ("B.ashe", &helper)]);
    let binding = &bindings["D"];
    let definition = binding.definition.expect("a definition");
    let offset = binding.uses[0].0.to_string();
    let selector = ["--file", "Sources/B.ashe", "--offset", &offset];
    let output = references(&root, &selector);
    let found = stdout_json(&output);
    assert_eq!(found["target"]["file"], "Sources/B.ashe");
    assert_eq!(range(&found["target"]), definition);
    assert_eq!(ranges(&found), binding.uses);
    assert_eq!(found["files"].as_array().expect("files").len(), 1);
    assert_eq!(output.stdout, references(&root, &selector).stdout);
    assert_eq!(
        found["target"]["id"],
        format!("Fixture.B#function:double/parameter:value@{}", definition.0)
    );
    // An id is for one version: it names nothing once the offset moves.
    fs::write(root.join("Sources/B.ashe"), format!("\n{helper}")).expect("write source");
    let id = found["target"]["id"].as_str().expect("id");
    let stale = references(&root, &["--symbol", id]);
    assert_eq!(failure_codes(&stale), ["query.unknown_symbol"]);
}

/// Schema version 1 only gained fields.
#[test]
fn top_level_targets_keep_their_fields_and_gain_kind_and_name() {
    let (root, _, _) = fixture("locals-schema");
    let found = stdout_json(&references(
        &root,
        &["--symbol", "Fixture.main#function:origin"],
    ));
    assert_eq!(found["schemaVersion"], 1);
    for field in ["id", "file", "range", "location", "origin"] {
        assert!(!found["target"][field].is_null(), "{field}");
    }
    assert_eq!(found["target"]["kind"], "function");
    assert_eq!(found["target"]["name"], "origin");
    assert!(found.get("relatedTo").is_none());
}

fn ashe_files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("read corpus directory") {
        let path = entry.expect("corpus entry").path();
        if path.is_dir() {
            ashe_files(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "ashe")
        {
            found.push(path);
        }
    }
}

/// Completeness, checked from the text rather than from the analyzer: inside the
/// function that declares a binding, every token spelling its name is that
/// definition, a recorded use, or plainly something else (a member, a label or a
/// callee).
#[test]
fn every_token_spelling_a_binding_is_recorded() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for directory in ["benchmarks", "examples"] {
        ashe_files(&repository.join(directory), &mut files);
    }
    files.sort();
    let mut sources: Vec<(String, String)> = files
        .iter()
        .map(|file| {
            let source = fs::read_to_string(file).expect("read source");
            (file.display().to_string(), source)
        })
        .collect();
    sources.push(("the locals fixture".to_owned(), annotated(MAIN).0));

    let mut checked = 0;
    for (label, source) in &sources {
        let Ok(program) = ashe_parser::parse(source) else {
            continue;
        };
        let Ok((_, all)) = ashe_semantics::analyze_recording(source, &program, true) else {
            continue;
        };
        let recorded = all.locals;
        let tokens = ashe_lexer::lex(source).expect("a parsed file lexes");
        let text = |index: usize| {
            tokens
                .get(index)
                .map_or("", |token| &source[token.span.start..token.span.end])
        };
        for function in &program.functions {
            let inside = |start: usize| (function.span.start..function.span.end).contains(&start);
            let names: std::collections::BTreeSet<&str> = recorded
                .definitions
                .iter()
                .filter(|definition| inside(definition.span.start))
                .map(|definition| definition.name.as_str())
                .collect();
            for (index, token) in tokens.iter().enumerate() {
                let name = text(index);
                if !inside(token.span.start) || !names.contains(name) {
                    continue;
                }
                let member = index > 0 && text(index - 1) == ".";
                let label_or_callee = matches!(text(index + 1), ":" | "(");
                // A definition's span may be wider than its name (`for`, `catch`).
                let accounted = recorded.definitions.iter().any(|definition| {
                    definition.name == name
                        && definition.span.start <= token.span.start
                        && token.span.end <= definition.span.end
                }) || recorded
                    .uses
                    .iter()
                    .any(|(span, _)| span.start <= token.span.start && token.span.end <= span.end);
                checked += 1;
                assert!(
                    member || label_or_callee || accounted,
                    "{label}: `{name}` at byte {}",
                    token.span.start
                );
            }
        }
    }
    assert!(checked > 200, "{checked}");
}
