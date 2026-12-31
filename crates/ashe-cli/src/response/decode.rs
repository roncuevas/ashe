//! Test-only reader of the text format, version 1: it rebuilds the JSON
//! document, which is how the tests show that nothing is lost. The unit tests
//! and the integration tests share it; the compiler ships no reader.

use serde_json::{Map, Value, json};

struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn line(&mut self) -> Option<Line<'a>> {
        if self.0.is_empty() {
            return None;
        }
        let (line, rest) = self.0.split_once('\n').expect("every line ends");
        self.0 = rest;
        Some(Line(line))
    }

    /// `bytes` of source, followed by one line break.
    fn block(&mut self, bytes: usize) -> String {
        let (block, rest) = self.0.split_at(bytes);
        self.0 = rest.strip_prefix('\n').expect("a block ends its line");
        block.to_owned()
    }
}

struct Line<'a>(&'a str);

impl<'a> Line<'a> {
    fn word(&mut self) -> Value {
        if self.0.starts_with('"') {
            let mut stream = serde_json::Deserializer::from_str(self.0).into_iter::<String>();
            let text = stream.next().expect("a string").expect("a JSON string");
            self.0 = self.0[stream.byte_offset()..].trim_start_matches(' ');
            return text.into();
        }
        let (word, rest) = self.0.split_once(' ').unwrap_or((self.0, ""));
        assert!(!word.is_empty(), "an empty field");
        self.0 = rest;
        if word == "-" {
            Value::Null
        } else {
            word.into()
        }
    }

    fn text(&mut self) -> String {
        self.word().as_str().expect("a word").to_owned()
    }

    fn number(&mut self) -> Value {
        self.text().parse::<u64>().expect("a number").into()
    }

    fn flag(&mut self) -> Value {
        self.text().parse::<bool>().expect("true or false").into()
    }

    /// The last field of the line, which may hold spaces.
    fn tail(mut self) -> Value {
        if self.0.starts_with('"') {
            let value = self.word();
            assert!(self.0.is_empty());
            return value;
        }
        if self.0 == "-" {
            Value::Null
        } else {
            self.0.into()
        }
    }

    fn rest_is(&self, start: &str) -> bool {
        self.0.starts_with(start)
    }
}

fn span(line: &mut Line) -> Value {
    let start = line.number();
    json!({ "start": start, "end": line.number() })
}

/// The `F<n>` table: paths by number, and the digests of those that have one.
#[derive(Default)]
struct Files(Vec<(String, Option<Value>)>);

impl Files {
    fn read(&mut self, mut line: Line) {
        assert_eq!(line.text(), format!("F{}", self.0.len()));
        let digest = line.word();
        let path = line.tail().as_str().expect("a path").to_owned();
        self.0
            .push((path, Some(digest).filter(|digest| !digest.is_null())));
    }

    fn path(&self, line: &mut Line) -> String {
        let index: usize = line.text()[1..].parse().expect("a file number");
        self.0[index].0.clone()
    }

    fn value(&self) -> Value {
        self.0
            .iter()
            .filter_map(|(file, digest)| Some(json!({ "file": file, "sha256": digest.clone()? })))
            .collect::<Vec<_>>()
            .into()
    }
}

fn namespace(kind: &str) -> &'static str {
    match kind {
        "function" | "foreign_function" => "value",
        "struct" | "enum" | "typealias" => "type",
        "protocol" => "protocol",
        other => panic!("unknown kind {other}"),
    }
}

pub fn decode(text: &str) -> Value {
    let mut reader = Reader(text);
    let mut first = reader.line().expect("a first line");
    assert_eq!(first.text(), "ashe-text");
    assert_eq!(first.text(), "1");
    let command = first.text();
    let mut document = Map::new();
    document.insert("schemaVersion".into(), first.number());
    document.insert("command".into(), command.clone().into());
    document.insert("success".into(), true.into());
    if reader.0.starts_with("response ") {
        let mut line = reader.line().unwrap();
        line.text();
        let unit = line.text();
        let limit = line.number();
        document.insert(
            "responseBudget".into(),
            json!({ "unit": unit, "limit": limit }),
        );
        document.insert("truncated".into(), line.flag());
        document.insert("omittedCount".into(), line.number());
    }
    match command.as_str() {
        "symbols" => symbols(&mut reader, &mut document),
        "context" => context(&mut reader, &mut document),
        "references" => references(&mut reader, &mut document),
        "types" => types(&mut reader, &mut document),
        other => panic!("unknown command {other}"),
    }
    assert!(reader.0.is_empty(), "text left over: {}", reader.0);
    Value::Object(document)
}

fn symbols(reader: &mut Reader, document: &mut Map<String, Value>) {
    let mut records = Vec::new();
    let mut group = None;
    while let Some(mut line) = reader.line() {
        if line.rest_is("@ ") {
            line.text();
            let package = line.text();
            let module = line.text();
            group = Some((package, module, line.tail()));
            continue;
        }
        let (package, module, file) = group.as_ref().expect("a group line first");
        let kind = line.text();
        let name = line.text();
        let visibility = line.word();
        let (abi, library) = if kind == "foreign_function" {
            (line.word(), line.word())
        } else {
            (Value::Null, Value::Null)
        };
        let range = span(&mut line);
        let row = line.number();
        let column = line.number();
        records.push(json!({
            "id": format!("{package}.{module}#{kind}:{name}"),
            "package": package,
            "module": module,
            "namespace": namespace(&kind),
            "kind": kind,
            "name": name,
            "visibility": visibility,
            "signature": line.tail(),
            "abi": abi,
            "library": library,
            "file": file,
            "range": range,
            "location": { "line": row, "column": column },
        }));
    }
    document.insert("symbols".into(), records.into());
}

fn context(reader: &mut Reader, document: &mut Map<String, Value>) {
    let mut line = reader.line().expect("the target");
    assert_eq!(line.text(), "target");
    document.insert("target".into(), line.tail());
    let mut line = reader.line().expect("the budget");
    assert_eq!(line.text(), "budget");
    let unit = line.text();
    let limit = line.number();
    let used = line.number();
    document.insert(
        "budget".into(),
        json!({ "unit": unit, "limit": limit, "used": used }),
    );
    document.insert("truncated".into(), line.flag());
    let mut files = Files::default();
    let (mut items, mut omitted) = (Vec::new(), Vec::new());
    while let Some(mut line) = reader.line() {
        if line.rest_is("F") {
            files.read(line);
            continue;
        }
        if line.text() == "omitted" {
            let tier = line.number();
            let bytes = line.number();
            omitted.push(json!({ "tier": tier, "bytes": bytes, "id": line.tail() }));
            continue;
        }
        let tier = line.number();
        let form = line.text();
        let file = files.path(&mut line);
        let range = span(&mut line);
        let origin = line.text();
        let visibility = line.word();
        let uses: Vec<Value> = match line.word().as_str() {
            None => Vec::new(),
            Some(list) => list
                .split(',')
                .map(|one| {
                    let (start, end) = one.split_once('-').expect("a span");
                    json!({ "start": start.parse::<u64>().unwrap(), "end": end.parse::<u64>().unwrap() })
                })
                .collect(),
        };
        let bytes: usize = line.text().parse().expect("a length");
        let id = line.tail();
        items.push(json!({
            "tier": tier, "form": form, "file": file, "range": range, "origin": origin,
            "visibility": visibility, "uses": uses, "id": id, "text": reader.block(bytes),
        }));
    }
    document.insert("items".into(), items.into());
    document.insert("omitted".into(), omitted.into());
    document.insert("files".into(), files.value());
}

fn place(line: &mut Line, files: &Files) -> Map<String, Value> {
    let origin = line.text();
    let file = files.path(line);
    let range = span(line);
    let row = line.number();
    let column = line.number();
    let value = json!({
        "origin": origin, "file": file, "range": range,
        "location": { "line": row, "column": column },
    });
    value.as_object().unwrap().clone()
}

fn references(reader: &mut Reader, document: &mut Map<String, Value>) {
    let mut files = Files::default();
    let declaration = |mut line: Line, files: &Files| {
        let kind = line.text();
        let name = line.text();
        let mut value = place(&mut line, files);
        value.insert("kind".into(), kind.into());
        value.insert("name".into(), name.into());
        value.insert("id".into(), line.tail());
        value
    };
    let mut uses = Vec::new();
    while let Some(mut line) = reader.line() {
        if line.rest_is("F") {
            files.read(line);
            continue;
        }
        match line.text().as_str() {
            "target" => {
                document.insert("target".into(), declaration(line, &files).into());
            }
            "relatedTo" => {
                let count: usize = line.text().parse().expect("a count");
                let related = (0..count)
                    .map(|_| {
                        let mut line = reader.line().expect("a related line");
                        let relation = line.text();
                        let mut value = declaration(line, &files);
                        value.insert("relation".into(), relation.into());
                        Value::Object(value)
                    })
                    .collect::<Vec<_>>();
                document.insert("relatedTo".into(), related.into());
            }
            "use" => uses.push(Value::Object(place(&mut line, &files))),
            other => panic!("unknown line {other}"),
        }
    }
    document.insert("references".into(), uses.into());
    document.insert("files".into(), files.value());
}

fn types(reader: &mut Reader, document: &mut Map<String, Value>) {
    let mut line = reader.line().expect("the total");
    assert_eq!(line.text(), "total");
    document.insert("total".into(), line.number());
    document.insert("truncated".into(), line.flag());
    let mut files = Files::default();
    let mut entries = Vec::new();
    while let Some(mut line) = reader.line() {
        if line.rest_is("F") {
            files.read(line);
            continue;
        }
        let range = span(&mut line);
        let row = line.number();
        let column = line.number();
        let count: usize = line.text().parse().expect("a count");
        let symbols: Vec<String> = (0..count).map(|_| line.text()).collect();
        entries.push(json!({
            "range": range, "location": { "line": row, "column": column },
            "symbols": symbols, "type": line.tail(),
        }));
    }
    document.insert("types".into(), entries.into());
    document.insert("files".into(), files.value());
}
