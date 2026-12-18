use std::fs;
use std::path::Path;

use ashe_package::PackageError;

pub(super) fn report_error(
    package_root: &Path,
    error: &PackageError,
    command: &str,
    json_diagnostics: bool,
) {
    let canonical_root = package_root.canonicalize().ok();
    let display_path = canonical_root
        .as_ref()
        .and_then(|root| error.manifest_path.strip_prefix(root).ok())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| error.manifest_path.clone());
    let source = fs::read_to_string(&error.manifest_path).ok();
    let diagnostic = crate::diagnostics::package_error(
        &display_path,
        error.message.clone(),
        error.span,
        source.as_deref(),
    );
    if json_diagnostics {
        crate::report_json(command, vec![diagnostic]);
    } else if let Some((line, column)) = diagnostic.location {
        eprintln!(
            "{}:{line}:{column}: {}",
            diagnostic.file, diagnostic.message
        );
    } else {
        eprintln!("{}: {}", diagnostic.file, diagnostic.message);
    }
}
