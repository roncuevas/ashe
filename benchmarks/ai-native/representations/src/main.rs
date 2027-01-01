//! `print FILE`, `compact FILE` or `check FILE FILE`, to stdout.

use std::io::Write;
use std::process::ExitCode;

use ashe_representations::{check, compact, print};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let read = |path: &str| std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
    let result = match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["print", path] => {
            read(path).and_then(|text| print(&text).map_err(|e| format!("{path}: {e}")))
        }
        ["compact", path] => {
            read(path).and_then(|text| compact(&text).map_err(|e| format!("{path}: {e}")))
        }
        ["check", original, converted] => read(original).and_then(|a| {
            let b = read(converted)?;
            check(&a, &b)
                .map(|()| String::new())
                .map_err(|e| format!("{converted}: {e}"))
        }),
        _ => Err("usage: print FILE | compact FILE | check ORIGINAL CONVERTED".into()),
    };
    match result.and_then(|text| {
        std::io::stdout()
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
