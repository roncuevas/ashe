//! The compact text format, version 1: one record per line, carrying every
//! value of the JSON document. The rules are in
//! `docs/AI_NATIVE_AI5_1_DESIGN.md`, section 3.

use std::fmt::Write as _;

use serde_json::Value;

const VERSION: u32 = 1;

/// The text form of a whole query document.
pub(crate) fn from_json(document: &Value) -> String {
    let list = |key: &str| document[key].as_array().map_or(&[][..], Vec::as_slice);
    match document["command"].as_str() {
        Some("symbols") => symbols(document, list("symbols")),
        Some("context") => context(document, list("items"), list("omitted")),
        Some("references") => references(document),
        Some("types") => types(document),
        other => unreachable!("no text form for the command {other:?}"),
    }
}

fn start(head: &Value) -> String {
    let mut out = format!(
        "ashe-text {VERSION} {} {}\n",
        word(&head["command"]),
        head["schemaVersion"]
    );
    if let Some(budget) = head.get("responseBudget") {
        writeln!(
            out,
            "response {} {} {} {}",
            word(&budget["unit"]),
            budget["limit"],
            head["truncated"],
            head["omittedCount"]
        )
        .unwrap();
    }
    out
}

fn must_quote(text: &str) -> bool {
    text.is_empty() || text == "-" || text.starts_with('"') || text.chars().any(char::is_control)
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a string serializes")
}

/// A field that others follow: bare unless it could be split or misread.
fn word(value: &Value) -> String {
    match value.as_str() {
        None => "-".to_owned(),
        Some(text)
            if must_quote(text)
                || text
                    .chars()
                    .any(|c| c.is_whitespace() || c == '"' || c == '\\') =>
        {
            quoted(text)
        }
        Some(text) => text.to_owned(),
    }
}

/// The last field of a line, which may hold spaces.
fn tail(value: &Value) -> String {
    match value.as_str() {
        None => "-".to_owned(),
        Some(text) if must_quote(text) => quoted(text),
        Some(text) => text.to_owned(),
    }
}

/// Paths named once, then referred to by a number local to the response.
struct Files<'a>(Vec<(&'a str, Option<&'a Value>)>);

impl<'a> Files<'a> {
    fn new(head: &'a Value, places: impl Iterator<Item = &'a Value>) -> Self {
        let mut files = Files(Vec::new());
        for entry in head["files"].as_array().into_iter().flatten() {
            let path = entry["file"].as_str().expect("a file entry has a path");
            files.0.push((path, Some(&entry["sha256"])));
        }
        for place in places {
            let path = place["file"].as_str().expect("a place has a file");
            if !files.0.iter().any(|(known, _)| *known == path) {
                files.0.push((path, None));
            }
        }
        files
    }

    /// One line per path; `-` for one the response gives no digest.
    fn write(&self, out: &mut String) {
        for (index, (path, digest)) in self.0.iter().enumerate() {
            let digest = digest.map_or_else(|| "-".to_owned(), word);
            writeln!(out, "F{index} {digest} {}", tail(&Value::from(*path))).unwrap();
        }
    }

    fn of(&self, place: &Value) -> String {
        let path = place["file"].as_str().expect("a place has a file");
        let index = self.0.iter().position(|(known, _)| *known == path);
        format!("F{}", index.expect("every place's file is in the table"))
    }
}

/// `symbols`: package, module and file once per run; `id` and `namespace` follow
/// from them and from `kind` and `name`, which is how the JSON defines them.
pub(crate) fn symbols(head: &Value, records: &[Value]) -> String {
    let mut out = start(head);
    let mut group = None;
    for record in records {
        // Left out because they follow from the other fields.
        debug_assert_eq!(
            record["id"].as_str().expect("an id"),
            format!(
                "{}.{}#{}:{}",
                record["package"].as_str().expect("a package"),
                record["module"].as_str().expect("a module"),
                record["kind"].as_str().expect("a kind"),
                record["name"].as_str().expect("a name")
            )
        );
        let here = (&record["package"], &record["module"], &record["file"]);
        if group != Some(here) {
            group = Some(here);
            writeln!(out, "@ {} {} {}", word(here.0), word(here.1), tail(here.2)).unwrap();
        }
        write!(
            out,
            "{} {} {} ",
            word(&record["kind"]),
            word(&record["name"]),
            word(&record["visibility"])
        )
        .unwrap();
        if record["kind"] == "foreign_function" {
            write!(
                out,
                "{} {} ",
                word(&record["abi"]),
                word(&record["library"])
            )
            .unwrap();
        }
        writeln!(
            out,
            "{} {} {} {} {}",
            record["range"]["start"],
            record["range"]["end"],
            record["location"]["line"],
            record["location"]["column"],
            tail(&record["signature"])
        )
        .unwrap();
    }
    out
}

/// `context`: the source of an item follows its line, unescaped, and the line
/// states how many bytes it takes.
pub(crate) fn context(head: &Value, items: &[Value], omitted: &[Value]) -> String {
    let mut out = start(head);
    let files = Files::new(head, items.iter());
    let budget = &head["budget"];
    writeln!(out, "target {}", tail(&head["target"])).unwrap();
    writeln!(
        out,
        "budget {} {} {} {}",
        word(&budget["unit"]),
        budget["limit"],
        budget["used"],
        head["truncated"]
    )
    .unwrap();
    files.write(&mut out);
    for item in items {
        let source = item["text"].as_str().expect("an item has its text");
        let uses = item["uses"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|span| format!("{}-{}", span["start"], span["end"]))
            .collect::<Vec<_>>()
            .join(",");
        writeln!(
            out,
            "item {} {} {} {} {} {} {} {} {} {}",
            item["tier"],
            word(&item["form"]),
            files.of(item),
            item["range"]["start"],
            item["range"]["end"],
            word(&item["origin"]),
            word(&item["visibility"]),
            if uses.is_empty() { "-" } else { &uses },
            source.len(),
            tail(&item["id"])
        )
        .unwrap();
        out.push_str(source);
        out.push('\n');
    }
    for entry in omitted {
        writeln!(
            out,
            "omitted {} {} {}",
            entry["tier"],
            entry["bytes"],
            tail(&entry["id"])
        )
        .unwrap();
    }
    out
}

fn place(files: &Files, place: &Value) -> String {
    format!(
        "{} {} {} {} {} {}",
        word(&place["origin"]),
        files.of(place),
        place["range"]["start"],
        place["range"]["end"],
        place["location"]["line"],
        place["location"]["column"]
    )
}

fn references(document: &Value) -> String {
    let mut out = start(document);
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let files = Files::new(
        document,
        std::iter::once(&document["target"])
            .chain(list("relatedTo"))
            .chain(list("references")),
    );
    files.write(&mut out);
    let declaration = |out: &mut String, label: String, entry: &Value| {
        writeln!(
            out,
            "{label} {} {} {} {}",
            word(&entry["kind"]),
            word(&entry["name"]),
            place(&files, entry),
            tail(&entry["id"])
        )
        .unwrap();
    };
    declaration(&mut out, "target".to_owned(), &document["target"]);
    if let Some(related) = document["relatedTo"].as_array() {
        // Present and empty differs from absent.
        writeln!(out, "relatedTo {}", related.len()).unwrap();
        for entry in related {
            declaration(&mut out, word(&entry["relation"]), entry);
        }
    }
    for reference in list("references") {
        writeln!(out, "use {}", place(&files, reference)).unwrap();
    }
    out
}

fn types(document: &Value) -> String {
    let mut out = start(document);
    let files = Files::new(document, std::iter::empty());
    writeln!(out, "total {} {}", document["total"], document["truncated"]).unwrap();
    files.write(&mut out);
    for entry in document["types"].as_array().into_iter().flatten() {
        let symbols = entry["symbols"].as_array().map_or(&[][..], Vec::as_slice);
        write!(
            out,
            "{} {} {} {} {} ",
            entry["range"]["start"],
            entry["range"]["end"],
            entry["location"]["line"],
            entry["location"]["column"],
            symbols.len()
        )
        .unwrap();
        for symbol in symbols {
            write!(out, "{} ", word(symbol)).unwrap();
        }
        writeln!(out, "{}", tail(&entry["type"])).unwrap();
    }
    out
}
