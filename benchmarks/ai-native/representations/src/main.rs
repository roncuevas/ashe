//! `print FILE`, `compact FILE`, `check FILE FILE`, `view FILE`,
//! `apply FILE REQUEST`, `encode FILE`, `decode FILE`, `check-agent FILE` or
//! `check-source FILE`, to stdout. Nothing is written to a file.

use std::io::{Read, Write};
use std::process::ExitCode;

use ashe_representations::{
    Diagnostic, MAX_REQUEST, Outcome, Selection, Steps, apply, check, check_agent, check_source,
    compact, decode, encode, print, view,
};

const USAGE: &str = "usage: print FILE | compact FILE | check ORIGINAL CONVERTED
       view FILE [--declaration NAME | --node ID --digest DIGEST]
       apply FILE REQUEST.json|-
       encode FILE | decode FILE
       check-agent FILE [--no-emit] | check-source FILE [--no-emit]";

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

fn diagnose(path: &str, result: Result<(), Vec<Diagnostic>>) -> Result<String, String> {
    result.map(|()| String::new()).map_err(|errors| {
        let lines: Vec<String> = errors.iter().map(|e| format!("{path}:{e}")).collect();
        lines.join("\n")
    })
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
        ["encode", path] => encode(&read(path)?).map_err(|e| format!("{path}: {e}"))?,
        ["decode", path] => {
            let agent = read(path)?;
            let decoded = decode(&agent).map_err(|e| format!("{path}:{e}"))?;
            // Accepted, and said (D15).
            if encode(&decoded.source).is_ok_and(|canonical| canonical != agent) {
                eprintln!("{path}: not the canonical text");
            }
            print(&decoded.source).map_err(|e| format!("{path}: {e}"))?
        }
        ["check-agent", path] => diagnose(path, check_agent(&read(path)?, Steps::All))?,
        ["check-agent", path, "--no-emit"] => {
            diagnose(path, check_agent(&read(path)?, Steps::Check))?
        }
        ["check-source", path] => diagnose(path, check_source(&read(path)?, Steps::All))?,
        ["check-source", path, "--no-emit"] => {
            diagnose(path, check_source(&read(path)?, Steps::Check))?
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
