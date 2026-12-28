//! The local-reference record must not change what the analyzer decides.

use std::fs;
use std::path::{Path, PathBuf};

use ashe_parser::parse;

use crate::{LocalBinding, analyze, analyze_library, analyze_recording};

/// The definition index fits the padding of a binding, so recording costs no
/// memory when it is off.
#[cfg(target_pointer_width = "64")]
#[test]
fn a_binding_did_not_grow() {
    assert_eq!(std::mem::size_of::<LocalBinding>(), 80);
}

fn sources(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("read corpus directory") {
        let path = entry.expect("corpus entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "ashe")
        {
            found.push(path);
        }
    }
}

/// Every single-file program of the repository corpora, valid or not.
#[test]
fn analysis_and_errors_are_the_same_with_and_without_recording() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for directory in ["benchmarks", "examples"] {
        sources(&root.join(directory), &mut files);
    }
    files.sort();
    let (mut accepted, mut rejected, mut uses) = (0, 0, 0);
    let (mut member_uses, mut relations) = (0, 0);
    for file in files {
        let source = fs::read_to_string(&file).expect("read source");
        let Ok(program) = parse(&source) else {
            continue;
        };
        for library in [false, true] {
            let plain = if library {
                analyze_library(&source, &program)
            } else {
                analyze(&source, &program)
            };
            match (plain, analyze_recording(&source, &program, library)) {
                (Ok(plain), Ok((recorded, references))) => {
                    assert_eq!(plain, recorded, "{}", file.display());
                    accepted += 1;
                    uses += references.locals.uses.len();
                    member_uses += references.members.uses.len();
                    relations += references.members.relations.len();
                }
                (Err(plain), Err(recorded)) => {
                    assert_eq!(plain, recorded, "{}", file.display());
                    rejected += 1;
                }
                _ => panic!("recording changed the outcome of {}", file.display()),
            }
        }
    }
    assert!(accepted > 20, "{accepted}");
    assert!(rejected > 0, "{rejected}");
    assert!(uses > 100, "{uses}");
    assert!(member_uses > 50, "{member_uses}");
    let _ = relations;
}
