use std::collections::BTreeSet;
use std::path::PathBuf;

use ashe_modules::{ModuleId, ModuleSource};
use ashe_parser::parse;

use crate::error::LoadError;

/// Returns the bundled standard modules that the program imports.
pub(crate) fn bundled_standard_modules(
    requested: &BTreeSet<String>,
) -> Result<Vec<ModuleSource>, LoadError> {
    [
        ("Math", include_str!("../std/Math.ashe")),
        ("Text", include_str!("../std/Text.ashe")),
        ("Collections", include_str!("../std/Collections.ashe")),
    ]
    .into_iter()
    .filter(|(name, _)| requested.contains(*name))
    .map(|(name, source)| {
        let program = parse(source).map_err(|error| LoadError::Frontend {
            path: PathBuf::from(format!("Std/{name}.ashe")),
            error,
        })?;
        Ok(ModuleSource {
            id: ModuleId {
                package: "Std".to_owned(),
                logical_path: vec![name.to_owned()],
            },
            display_path: format!("Std/{name}.ashe"),
            source: source.to_owned(),
            program,
            names: None,
        })
    })
    .collect()
}
