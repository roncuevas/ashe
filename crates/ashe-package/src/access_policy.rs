//! Immutable, protocol-neutral read authorization decisions for tooling.
//!
//! This module only evaluates a caller-supplied effective path, file class, and
//! operation. It does not access the filesystem, resolve symlinks, or enforce a
//! sandbox. Restrictive callers must canonicalize roots and effective paths and
//! authorize before performing any filesystem operation.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// A class of filesystem input that a request may need to inspect.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FileClass {
    /// A package manifest used to resolve package identity and dependencies.
    Manifest,
    /// An Ashe source file.
    Source,
    /// Package metadata such as a lockfile.
    Metadata,
    /// A generated module or descriptor consumed by a query.
    GeneratedModule,
    /// An input from a future tooling integration.
    ExternalInput,
}

/// A filesystem operation that can disclose data or affect discovery.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FileOperation {
    /// Read file contents.
    ReadContent,
    /// Enumerate entries in a directory.
    EnumerateDirectory,
    /// Query file metadata or type.
    QueryMetadata,
    /// Resolve a symbolic link.
    ResolveSymlink,
    /// Check whether an entry exists.
    CheckExistence,
    /// Discover package, source, or generated entries.
    DiscoverEntry,
}

/// One explicitly allowed combination of input class and operation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AccessGrant {
    class: FileClass,
    operation: FileOperation,
}

impl AccessGrant {
    /// Creates a grant for one file class and one operation.
    pub const fn new(class: FileClass, operation: FileOperation) -> Self {
        Self { class, operation }
    }
}

/// An immutable policy snapshot for one request.
///
/// `permissive` preserves the historical CLI access behavior. A restrictive
/// policy allows only paths under its roots and explicit class/operation grants.
/// Roots and paths passed to this module must already be canonicalized by the
/// caller; this type checks lexical path shape and component containment only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessPolicy {
    roots: Option<BTreeSet<PathBuf>>,
    grants: Option<BTreeSet<AccessGrant>>,
}

/// A malformed root was supplied while constructing a restrictive policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidPolicyRoot;

impl fmt::Display for InvalidPolicyRoot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid authorization root")
    }
}

impl std::error::Error for InvalidPolicyRoot {}

/// The result of a policy decision. Denials intentionally carry no path data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessDecision {
    /// The request explicitly permits this operation.
    Allowed,
    /// The request does not permit this operation.
    Denied,
}

impl fmt::Display for AccessDecision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allowed => formatter.write_str("access allowed"),
            Self::Denied => formatter.write_str("access denied by request policy"),
        }
    }
}

impl AccessPolicy {
    /// Creates the compatibility policy used by current CLI flows.
    pub fn permissive() -> Self {
        Self {
            roots: None,
            grants: None,
        }
    }

    /// Whether this snapshot allows all paths, classes, and operations.
    pub fn is_permissive(&self) -> bool {
        self.roots.is_none() && self.grants.is_none()
    }

    /// Creates a restrictive policy from canonical roots and explicit grants.
    ///
    /// An empty root or grant list is valid and denies all operations. The
    /// supplied roots must be absolute and contain no parent-navigation
    /// components.
    pub fn restrictive(
        roots: impl IntoIterator<Item = PathBuf>,
        grants: impl IntoIterator<Item = AccessGrant>,
    ) -> Result<Self, InvalidPolicyRoot> {
        let canonical_roots = checked_roots(roots)?;

        Ok(Self {
            roots: Some(canonical_roots),
            grants: Some(grants.into_iter().collect()),
        })
    }

    /// Restricts this policy by another policy; it can never add a grant.
    ///
    /// This supports intersecting server/user limits with request-provided
    /// roots. The result is a new immutable snapshot; neither input changes.
    pub fn constrained_by(&self, restriction: &Self) -> Self {
        Self {
            roots: intersect_roots(self.roots.as_ref(), restriction.roots.as_ref()),
            grants: intersect_grants(self.grants.as_ref(), restriction.grants.as_ref()),
        }
    }

    /// Narrows this policy to canonical roots without changing its grants.
    ///
    /// This lets a request-specific scope restrict server authority without
    /// copying or reconstructing the server's file-class and operation grants.
    /// Roots must already be canonical and absolute; this method validates
    /// their lexical form only. Unrestricted grants remain unrestricted inside
    /// the resulting roots, so server adapters must supply explicit grants.
    pub fn restricted_to_roots(
        &self,
        roots: impl IntoIterator<Item = PathBuf>,
    ) -> Result<Self, InvalidPolicyRoot> {
        let restriction = checked_roots(roots)?;

        Ok(Self {
            roots: intersect_roots(self.roots.as_ref(), Some(&restriction)),
            grants: self.grants.clone(),
        })
    }

    /// Decides access to an already resolved effective path.
    ///
    /// Restrictive policies reject relative paths and paths with parent
    /// navigation components.
    /// The path must identify the effective destination, not merely its logical
    /// spelling. This method does not verify canonicalization or filesystem
    /// object identity.
    pub fn decide(
        &self,
        class: FileClass,
        operation: FileOperation,
        effective_path: &Path,
    ) -> AccessDecision {
        if self.roots.is_none() && self.grants.is_none() {
            return AccessDecision::Allowed;
        }

        let path_is_allowed = self.roots.as_ref().is_some_and(|roots| {
            is_normalized_absolute(effective_path)
                && roots.iter().any(|root| effective_path.starts_with(root))
        });
        let operation_is_allowed = self
            .grants
            .as_ref()
            .is_none_or(|grants| grants.contains(&AccessGrant::new(class, operation)));

        if path_is_allowed && operation_is_allowed {
            AccessDecision::Allowed
        } else {
            AccessDecision::Denied
        }
    }
}

fn is_normalized_absolute(path: &Path) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
}

fn checked_roots(
    roots: impl IntoIterator<Item = PathBuf>,
) -> Result<BTreeSet<PathBuf>, InvalidPolicyRoot> {
    let mut checked = BTreeSet::new();
    for root in roots {
        if !is_normalized_absolute(&root) {
            return Err(InvalidPolicyRoot);
        }
        checked.insert(root);
    }
    Ok(checked)
}

fn intersect_roots(
    left: Option<&BTreeSet<PathBuf>>,
    right: Option<&BTreeSet<PathBuf>>,
) -> Option<BTreeSet<PathBuf>> {
    match (left, right) {
        (None, None) => None,
        (Some(roots), None) | (None, Some(roots)) => Some(roots.clone()),
        (Some(left), Some(right)) => Some(
            left.iter()
                .flat_map(|left_root| {
                    right.iter().filter_map(move |right_root| {
                        if left_root.starts_with(right_root) {
                            Some(left_root.clone())
                        } else if right_root.starts_with(left_root) {
                            Some(right_root.clone())
                        } else {
                            None
                        }
                    })
                })
                .collect(),
        ),
    }
}

fn intersect_grants(
    left: Option<&BTreeSet<AccessGrant>>,
    right: Option<&BTreeSet<AccessGrant>>,
) -> Option<BTreeSet<AccessGrant>> {
    match (left, right) {
        (None, None) => None,
        (Some(grants), None) | (None, Some(grants)) => Some(grants.clone()),
        (Some(left), Some(right)) => Some(left.intersection(right).copied().collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::{AccessDecision as Decision, AccessGrant as Grant, AccessPolicy as Policy};
    use super::{FileClass as Class, FileOperation as Operation, InvalidPolicyRoot};
    use std::path::PathBuf;

    fn grant(class: Class, operation: Operation) -> Grant {
        Grant::new(class, operation)
    }

    fn restrictive(roots: &[PathBuf], grants: &[Grant]) -> Policy {
        Policy::restrictive(roots.iter().cloned(), grants.iter().copied())
            .expect("valid absolute roots")
    }

    fn root(name: &str) -> PathBuf {
        std::env::temp_dir().join("ashe-u1-policy-tests").join(name)
    }

    #[test]
    fn restrictive_policy_allows_only_explicit_class_operation_and_roots() {
        let app = root("app");
        let shared = root("shared");
        let policy = restrictive(
            &[app.clone(), shared.clone()],
            &[grant(Class::Source, Operation::ReadContent)],
        );

        for class in [
            Class::Manifest,
            Class::Source,
            Class::Metadata,
            Class::GeneratedModule,
            Class::ExternalInput,
        ] {
            for operation in [
                Operation::ReadContent,
                Operation::EnumerateDirectory,
                Operation::QueryMetadata,
                Operation::ResolveSymlink,
                Operation::CheckExistence,
                Operation::DiscoverEntry,
            ] {
                let expected = if class == Class::Source && operation == Operation::ReadContent {
                    Decision::Allowed
                } else {
                    Decision::Denied
                };
                assert_eq!(
                    policy.decide(class, operation, &app.join("entry")),
                    expected
                );
            }
        }
        assert_eq!(
            policy.decide(
                Class::Source,
                Operation::ReadContent,
                &shared.join("lib.ashe")
            ),
            Decision::Allowed
        );
        assert_eq!(
            policy.decide(
                Class::Source,
                Operation::ReadContent,
                &root("outside/main.ashe")
            ),
            Decision::Denied
        );
    }

    #[test]
    fn path_containment_uses_components_and_rejects_navigation() {
        let app = root("app");
        let similar_prefix = root("application").join("main.ashe");
        let policy = restrictive(
            std::slice::from_ref(&app),
            &[grant(Class::Source, Operation::ReadContent)],
        );
        let escaped = app.join("..").join("secret.ashe");
        for path in [
            similar_prefix,
            escaped,
            PathBuf::from("workspace/app/main.ashe"),
        ] {
            assert_eq!(
                policy.decide(Class::Source, Operation::ReadContent, &path),
                Decision::Denied,
                "unexpected authorization for {path:?}"
            );
        }
    }

    #[test]
    fn invalid_policy_roots_are_rejected_without_echoing_them() {
        let error = Policy::restrictive(
            [PathBuf::from("relative/root")],
            [grant(Class::Manifest, Operation::ReadContent)],
        )
        .expect_err("relative root must be rejected");
        assert_eq!(error, InvalidPolicyRoot);
        assert_eq!(error.to_string(), "invalid authorization root");
        assert!(!error.to_string().contains("relative/root"));
    }

    #[test]
    fn permissive_policy_preserves_legacy_access_decisions() {
        let policy = Policy::permissive();
        assert_eq!(
            policy.decide(
                Class::ExternalInput,
                Operation::ReadContent,
                "../outside".as_ref()
            ),
            Decision::Allowed
        );
    }

    #[test]
    fn restrictions_intersect_roots_and_grants_without_mutating_the_request() {
        let workspace = root("workspace");
        let app = workspace.join("app");
        let private = root("private");
        let server = restrictive(
            std::slice::from_ref(&workspace),
            &[
                grant(Class::Source, Operation::ReadContent),
                grant(Class::Manifest, Operation::ReadContent),
            ],
        );
        let request = restrictive(
            &[app.clone(), private.clone()],
            &[grant(Class::Source, Operation::ReadContent)],
        );
        let effective = server.constrained_by(&request);

        assert_eq!(
            effective.decide(
                Class::Source,
                Operation::ReadContent,
                &app.join("main.ashe")
            ),
            Decision::Allowed
        );
        assert_eq!(
            effective.decide(
                Class::Source,
                Operation::ReadContent,
                &private.join("main.ashe")
            ),
            Decision::Denied
        );
        assert_eq!(
            effective.decide(
                Class::Manifest,
                Operation::ReadContent,
                &app.join("Package.ashe")
            ),
            Decision::Denied
        );
        assert_eq!(
            server.decide(
                Class::Manifest,
                Operation::ReadContent,
                &app.join("Package.ashe")
            ),
            Decision::Allowed
        );
        assert_eq!(
            request.decide(
                Class::Source,
                Operation::ReadContent,
                &private.join("main.ashe")
            ),
            Decision::Allowed
        );
    }

    #[test]
    fn root_scope_narrows_server_roots_without_changing_grants() {
        let workspace = root("workspace");
        let app = workspace.join("app");
        let outside = root("outside");
        let server = restrictive(
            std::slice::from_ref(&workspace),
            &[
                grant(Class::Manifest, Operation::ReadContent),
                grant(Class::Source, Operation::ReadContent),
            ],
        );
        let scoped = server
            .restricted_to_roots([app.clone(), outside.clone()])
            .expect("absolute request roots");

        assert_eq!(
            scoped.decide(
                Class::Source,
                Operation::ReadContent,
                &app.join("main.ashe")
            ),
            Decision::Allowed
        );
        assert_eq!(
            scoped.decide(
                Class::Manifest,
                Operation::ReadContent,
                &app.join("Package.ashe")
            ),
            Decision::Allowed
        );
        assert_eq!(
            scoped.decide(
                Class::GeneratedModule,
                Operation::ReadContent,
                &app.join("generated.ashe")
            ),
            Decision::Denied
        );
        assert_eq!(
            scoped.decide(
                Class::Source,
                Operation::ReadContent,
                &outside.join("secret.ashe")
            ),
            Decision::Denied
        );
        assert_eq!(
            server.decide(
                Class::Source,
                Operation::ReadContent,
                &outside.join("secret.ashe")
            ),
            Decision::Denied
        );
    }

    #[test]
    fn empty_or_invalid_request_roots_do_not_grant_access_or_echo_paths() {
        let server = restrictive(
            &[root("workspace")],
            &[grant(Class::Source, Operation::ReadContent)],
        );
        let empty = server
            .restricted_to_roots(std::iter::empty())
            .expect("empty request scope is valid and denies access");
        assert_eq!(
            empty.decide(
                Class::Source,
                Operation::ReadContent,
                &root("workspace").join("main.ashe")
            ),
            Decision::Denied
        );

        let invalid_root = PathBuf::from("relative/private");
        let error = server
            .restricted_to_roots([invalid_root.clone()])
            .expect_err("relative request root must be rejected");
        assert_eq!(error.to_string(), "invalid authorization root");
        assert!(
            !error
                .to_string()
                .contains(&invalid_root.display().to_string())
        );
    }

    #[test]
    fn root_scope_preserves_unrestricted_grants_inside_the_roots() {
        let workspace = root("unrestricted-workspace");
        let scoped = Policy::permissive()
            .restricted_to_roots([workspace.clone()])
            .expect("absolute request root");

        for class in [
            Class::Manifest,
            Class::Source,
            Class::Metadata,
            Class::GeneratedModule,
            Class::ExternalInput,
        ] {
            for operation in [
                Operation::ReadContent,
                Operation::EnumerateDirectory,
                Operation::QueryMetadata,
                Operation::ResolveSymlink,
                Operation::CheckExistence,
                Operation::DiscoverEntry,
            ] {
                assert_eq!(
                    scoped.decide(class, operation, &workspace.join("input")),
                    Decision::Allowed
                );
            }
        }
        assert_eq!(
            scoped.decide(
                Class::Source,
                Operation::ReadContent,
                &root("outside").join("input")
            ),
            Decision::Denied
        );
    }

    #[test]
    fn denials_and_policy_errors_do_not_include_target_paths() {
        let denied_path = PathBuf::from("/Users/alice/private/credential.txt");
        let policy = restrictive(
            &[root("workspace")],
            &[grant(Class::Metadata, Operation::QueryMetadata)],
        );
        let denial = policy.decide(Class::Source, Operation::ReadContent, &denied_path);
        assert_eq!(denial, Decision::Denied);
        assert_eq!(denial.to_string(), "access denied by request policy");
        assert!(!denial.to_string().contains(denied_path.to_str().unwrap()));
    }
}
