//! Declarative local package manifests and deterministic lockfiles.

pub mod access_policy;
mod graph;
mod manifest;

pub use graph::{
    DependencyEdge, PackageError, PackageGraph, ResolvedPackage, resolve_graph, update_lockfile,
};
pub use manifest::{Dependency, Manifest, ManifestError, parse_manifest};

#[cfg(test)]
mod tests;
