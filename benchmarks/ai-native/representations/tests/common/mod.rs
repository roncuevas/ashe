//! The sources both test files read.

use std::path::{Path, PathBuf};

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                files(&path, found);
            }
        } else if name.ends_with(".ashe") {
            found.push(path);
        }
    }
}

/// The sources the parser accepts, the written cases included.
pub fn corpus() -> Vec<(String, String)> {
    let mut paths = Vec::new();
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."),
        &mut paths,
    );
    paths.sort();
    paths
        .iter()
        .filter_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            ashe_parser::parse(&text).ok()?;
            Some((path.display().to_string(), text))
        })
        .collect()
}
