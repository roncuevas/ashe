use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use ashe_parser::{FrontendError, parse};
use ashe_semantics::analyze;

fn main() -> ExitCode {
    run(env::args_os().skip(1))
}

fn run(arguments: impl IntoIterator<Item = OsString>) -> ExitCode {
    let mut arguments = arguments.into_iter();
    let Some(command) = arguments.next() else {
        usage();
        return ExitCode::from(2);
    };

    if command == OsStr::new("--help") || command == OsStr::new("-h") {
        usage();
        return ExitCode::SUCCESS;
    }

    if command != OsStr::new("check") {
        usage();
        return ExitCode::from(2);
    }

    let Some(path) = arguments.next() else {
        usage();
        return ExitCode::from(2);
    };
    if arguments.next().is_some() {
        usage();
        return ExitCode::from(2);
    }

    check_file(Path::new(&path))
}

fn check_file(path: &Path) -> ExitCode {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("{}: error reading source: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let program = match parse(&source) {
        Ok(program) => program,
        Err(FrontendError::Lexical(errors)) => {
            for error in errors {
                eprintln!(
                    "{}:{}:{}: lexical error: {:?}",
                    path.display(),
                    error.line,
                    error.column,
                    error.kind
                );
            }
            return ExitCode::FAILURE;
        }
        Err(FrontendError::Syntax(error)) => {
            eprintln!("{}:{error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    match analyze(&source, &program) {
        Ok(_) => {
            println!("Checked {}", path.display());
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for error in errors {
                eprintln!("{}:{error}", path.display());
            }
            ExitCode::FAILURE
        }
    }
}

fn usage() {
    println!("Usage: ashe check <source-file>");
    println!("       ashe --help");
}
