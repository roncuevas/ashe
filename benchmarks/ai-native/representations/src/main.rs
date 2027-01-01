//! `print FILE`, `compact FILE`, `check FILE FILE`, `view FILE` or
//! `apply FILE REQUEST`, to stdout. Nothing is written to a file.

use std::io::{Read, Write};
use std::process::ExitCode;

use ashe_representations::{MAX_REQUEST, Outcome, Selection, apply, check, compact, print, view};

const USAGE: &str = "usage: print FILE | compact FILE | check ORIGINAL CONVERTED
       view FILE [--declaration NAME | --node ID --digest DIGEST]
       apply FILE REQUEST.json|-";

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

/// At most one byte more than a request may have, so a longer one is refused.
fn request(path: &str) -> Result<Vec<u8>, String> {
    let limit = MAX_REQUEST as u64 + 1;
    let mut bytes = Vec::new();
    let read = if path == "-" {
        std::io::stdin().take(limit).read_to_end(&mut bytes)
    } else {
        std::fs::File::open(path).and_then(|file| file.take(limit).read_to_end(&mut bytes))
    };
    read.map_err(|e| format!("{path}: {e}"))?;
    Ok(bytes)
}

/// The output, and whether it is a success.
fn run(arguments: &[&str]) -> Result<(String, bool), String> {
    let show = |path: &str, selection| {
        let text = read(path)?;
        view(path, &text, selection).map_err(|e| format!("{path}: {e}"))
    };
    let text = match *arguments {
        ["print", path] => print(&read(path)?).map_err(|e| format!("{path}: {e}"))?,
        ["compact", path] => compact(&read(path)?).map_err(|e| format!("{path}: {e}"))?,
        ["check", original, converted] => {
            check(&read(original)?, &read(converted)?).map_err(|e| format!("{converted}: {e}"))?;
            String::new()
        }
        ["view", path] => show(path, Selection::Whole)?,
        ["view", path, "--declaration", name] => show(path, Selection::Declaration(name))?,
        ["view", path, "--node", id, "--digest", digest] => {
            let id = id.parse().map_err(|_| format!("{id}: not a node id"))?;
            show(path, Selection::Node { id, digest })?
        }
        ["apply", path, from] => {
            let response = apply(path, &read(path)?, &request(from)?);
            let applied = matches!(response.outcome, Outcome::Applied(_));
            return Ok((response.to_json(), applied));
        }
        _ => return Err(USAGE.into()),
    };
    Ok((text, true))
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = run(&arguments).and_then(|(text, success)| {
        std::io::stdout()
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(success)
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
