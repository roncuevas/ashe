//! Loads Ashe package graphs and standalone module trees into a resolved program.
//!
//! The loader performs file I/O and, according to [`LockPolicy`], writes or
//! verifies `Package.lock`. It returns structured [`LoadError`] values and never
//! prints; the CLI maps those errors to its diagnostic output. It depends only on
//! the frontend, module, and package crates, so it never links LLVM or IR.

mod access;
mod error;
mod graph_sources;
mod project;
mod read;
mod sources;
mod std_modules;

pub use error::LoadError;
pub use project::{
    GeneratedModules, LoadedProject, LockPolicy, PolicyGeneratedModules, load_project,
    load_project_sources, load_project_sources_with_names, load_project_sources_with_policy,
    load_project_with_policy, package_name, package_name_with_policy, project_root,
    project_root_with_policy,
};
pub use read::{SourceReadError, decode_source, read_source};
pub use sources::{load_for_source, load_for_source_with_policy};
