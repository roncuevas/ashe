//! Loads Ashe package graphs and standalone module trees into a resolved program.
//!
//! The loader performs file I/O and, according to [`LockPolicy`], writes or
//! verifies `Package.lock`. It returns structured [`LoadError`] values and never
//! prints; the CLI maps those errors to its diagnostic output. It depends only on
//! the frontend, module, and package crates, so it never links LLVM or IR.

mod error;
mod project;
mod read;
mod sources;
mod std_modules;

pub use error::LoadError;
pub use project::{
    GeneratedModules, LoadedProject, LockPolicy, load_project, load_project_sources, package_name,
    project_root,
};
pub use read::{SourceReadError, decode_source, read_source};
pub use sources::load_for_source;
