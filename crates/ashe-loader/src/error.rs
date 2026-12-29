use std::io;
use std::path::PathBuf;

use ashe_modules::{ModuleError, ModuleSource};
use ashe_package::PackageError;
use ashe_parser::FrontendError;

use crate::read::SourceReadError;

/// A structured failure while loading sources. Each variant carries the data
/// the CLI needs to report it exactly as before the loader was extracted.
pub enum LoadError {
    /// A request policy denied a filesystem operation. No denied path is kept.
    AccessDenied,
    /// Package manifest, dependency graph, or lockfile failure for `root`.
    Package { root: PathBuf, error: PackageError },
    /// A directory in the module tree could not be read.
    ModuleIo { path: PathBuf, error: io::Error },
    /// A package's `Sources/` root could not be resolved inside that package.
    InvalidSourceRoot { path: PathBuf, error: io::Error },
    /// A source file could not be read as UTF-8 text.
    Source {
        path: PathBuf,
        error: SourceReadError,
    },
    /// A source file does not parse. `path` is the path used in diagnostics.
    Frontend { path: PathBuf, error: FrontendError },
    /// A source file name is not valid UTF-8 or does not end in `.ashe`.
    ModuleLayout {
        display_path: String,
        message: &'static str,
    },
    /// A generated-module provider rejected the package at `path`.
    External {
        path: PathBuf,
        code: &'static str,
        message: String,
    },
    /// Module resolution rejected the program. `sources` are the inputs, for
    /// diagnostics that need the original source text.
    Resolve {
        errors: Vec<ModuleError>,
        sources: Vec<ModuleSource>,
    },
}
