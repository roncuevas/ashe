use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::access_policy::{AccessGrant, AccessPolicy, FileClass, FileOperation};
use crate::graph::{DependencyEdge, resolve_graph_with_policy, take_manifest_reads};
use crate::{resolve_graph, update_lockfile};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ashe-package-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).expect("create temporary package root");
        Self(path)
    }

    fn package(&self, relative: &str, name: &str, version: &str, dependencies: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(&path).expect("create package directory");
        let manifest = format!("package \"{name}\" {{ version \"{version}\" {dependencies} }}");
        fs::write(path.join("Package.ashe"), manifest).expect("write package manifest");
        path
    }

    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn resolves_transitive_local_dependencies_and_renders_stable_lockfile() {
    let directory = Directory::new();
    directory.package("math", "Math", "1.0.0", "");
    directory.package(
        "shared",
        "Shared",
        "2.0.0",
        "dependencies { package \"Math\" path \"../math\" }",
    );
    directory.package(
        ".",
        "Demo",
        "0.1.0",
        "dependencies { package \"Shared\" path \"./shared\" }",
    );

    let graph = resolve_graph(directory.root()).expect("resolve local dependency graph");
    let repeated = resolve_graph(directory.root()).expect("repeat graph resolution");
    assert_eq!(graph, repeated);
    assert_eq!(graph.packages.len(), 3);
    assert_eq!(
        graph
            .packages
            .iter()
            .find(|package| package.manifest.name == "Demo")
            .unwrap()
            .manifest
            .dependencies[0]
            .name,
        "Shared"
    );
    assert_eq!(graph.direct_dependencies["Demo"], ["Shared"]);
    assert_eq!(graph.direct_dependencies["Shared"], ["Math"]);
    assert_eq!(
        graph.lock_contents,
        "ashe-lock 1\npackage \"Demo\" version \"0.1.0\"\npackage \"Math\" version \"1.0.0\"\npackage \"Shared\" version \"2.0.0\"\ndependency \"Demo\" -> \"Shared\" path \"shared\"\ndependency \"Shared\" -> \"Math\" path \"../math\"\n"
    );

    fs::write(
        directory.root().join("Sources.ashe"),
        "changed source contents",
    )
    .unwrap();
    assert_eq!(
        graph.lock_contents,
        resolve_graph(directory.root()).unwrap().lock_contents
    );
}

#[test]
fn graph_edge_collection_preserves_sorted_output() {
    let directory = Directory::new();
    directory.package("dep-a", "A", "1", "");
    directory.package("dep-b", "B", "1", "");
    directory.package(
        ".",
        "Root",
        "1",
        "dependencies { package \"B\" path \"dep-b\" package \"A\" path \"dep-a\" }",
    );

    let graph = resolve_graph(directory.root()).expect("resolve graph");
    assert_eq!(graph.edges.len(), 2);
    assert_eq!(
        graph
            .edges
            .iter()
            .map(|edge| edge.to.as_str())
            .collect::<Vec<_>>(),
        ["A", "B"]
    );
    assert_eq!(graph.direct_dependencies["Root"], ["A", "B"]);
}

#[test]
fn graph_without_dependencies_has_no_edges() {
    let directory = Directory::new();
    directory.package(".", "Root", "1", "");

    let graph = resolve_graph(directory.root()).expect("resolve package without dependencies");

    assert!(graph.edges.is_empty());
    assert_eq!(graph.packages.len(), 1);
}

#[test]
fn dense_shared_dependency_edges_match_legacy_order_and_identity() {
    const WIDTH: usize = 16;
    let directory = Directory::new();

    for leaf in 0..WIDTH {
        directory.package(
            &format!("packages/leaf{leaf}"),
            &format!("Leaf{leaf}"),
            "1",
            "",
        );
    }
    for top in 0..WIDTH {
        let dependencies = (0..WIDTH)
            .map(|leaf| format!("package \"Leaf{leaf}\" path \"../leaf{leaf}\""))
            .collect::<Vec<_>>()
            .join(" ");
        directory.package(
            &format!("packages/top{top}"),
            &format!("Top{top}"),
            "1",
            &format!("dependencies {{ {dependencies} }}"),
        );
    }
    let root_dependencies = (0..WIDTH)
        .map(|top| format!("package \"Top{top}\" path \"packages/top{top}\""))
        .collect::<Vec<_>>()
        .join(" ");
    directory.package(
        ".",
        "Root",
        "1",
        &format!("dependencies {{ {root_dependencies} }}"),
    );

    let graph = resolve_graph(directory.root()).expect("resolve dense graph with shared leaves");
    let mut expected_edges = Vec::new();
    for top in 0..WIDTH {
        expected_edges.push(DependencyEdge {
            from: "Root".into(),
            to: format!("Top{top}"),
            path: format!("packages/top{top}"),
        });
        for leaf in 0..WIDTH {
            expected_edges.push(DependencyEdge {
                from: format!("Top{top}"),
                to: format!("Leaf{leaf}"),
                path: format!("../leaf{leaf}"),
            });
        }
    }
    let legacy_edges = expected_edges
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();

    assert_eq!(graph.edges.len(), WIDTH + WIDTH * WIDTH);
    assert_eq!(graph.edges, legacy_edges);
    let mut expected_tops = (0..WIDTH)
        .map(|top| format!("Top{top}"))
        .collect::<Vec<_>>();
    let mut expected_leaves = (0..WIDTH)
        .map(|leaf| format!("Leaf{leaf}"))
        .collect::<Vec<_>>();
    expected_tops.sort_unstable();
    expected_leaves.sort_unstable();
    assert_eq!(graph.direct_dependencies["Root"], expected_tops);
    for top in 0..WIDTH {
        assert_eq!(
            graph.direct_dependencies[&format!("Top{top}")],
            expected_leaves
        );
    }
}

#[test]
fn deep_acyclic_graph_keeps_every_edge_in_legacy_order() {
    const DEPTH: usize = 24;
    let directory = Directory::new();
    for index in 0..DEPTH {
        let dependencies = if index + 1 < DEPTH {
            format!(
                "dependencies {{ package \"Chain{}\" path \"../p{}\" }}",
                index + 1,
                index + 1
            )
        } else {
            String::new()
        };
        directory.package(
            &format!("chain/p{index}"),
            &format!("Chain{index}"),
            "1",
            &dependencies,
        );
    }
    directory.package(
        ".",
        "Root",
        "1",
        "dependencies { package \"Chain0\" path \"chain/p0\" }",
    );

    let graph = resolve_graph(directory.root()).expect("resolve deep acyclic graph");
    let mut expected_edges = vec![DependencyEdge {
        from: "Root".into(),
        to: "Chain0".into(),
        path: "chain/p0".into(),
    }];
    for index in 0..DEPTH - 1 {
        expected_edges.push(DependencyEdge {
            from: format!("Chain{index}"),
            to: format!("Chain{}", index + 1),
            path: format!("../p{}", index + 1),
        });
    }
    let legacy_edges = expected_edges
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();

    assert_eq!(graph.edges.len(), DEPTH);
    assert_eq!(graph.edges, legacy_edges);
}

fn manifest_policy(roots: &[&Path]) -> AccessPolicy {
    let roots = roots
        .iter()
        .map(|root| root.canonicalize().expect("canonical authorization root"));
    let grants = [
        FileOperation::ResolveSymlink,
        FileOperation::CheckExistence,
        FileOperation::QueryMetadata,
        FileOperation::ReadContent,
    ]
    .into_iter()
    .map(|operation| AccessGrant::new(FileClass::Manifest, operation));
    AccessPolicy::restrictive(roots, grants).expect("valid restrictive policy")
}

#[test]
fn denied_root_manifest_is_not_read_and_diagnostic_is_sanitized() {
    let directory = Directory::new();
    let allowed = directory.package("allowed", "Allowed", "1", "");
    let denied = directory.package("private-name", "Private", "1", "");
    let policy = manifest_policy(&[&allowed]);
    let denied_manifest = denied.join("Package.ashe");

    take_manifest_reads();
    let error = resolve_graph_with_policy(&denied, &policy).unwrap_err();

    assert!(take_manifest_reads().is_empty(), "denied content was read");
    assert_eq!(
        error.message,
        "package manifest access denied by request policy"
    );
    assert!(
        !error
            .manifest_path
            .to_string_lossy()
            .contains("private-name")
    );
    assert!(
        !error
            .message
            .contains(&denied_manifest.display().to_string())
    );
}

#[test]
fn denied_transitive_manifest_is_not_read_and_parent_does_not_authorize_child() {
    let directory = Directory::new();
    let app = directory.package(
        "workspace/app",
        "App",
        "1",
        "dependencies { package \"Private\" path \"../private\" }",
    );
    let private = directory.package("workspace/private", "Private", "1", "");
    let policy = manifest_policy(&[&app]);
    let canonical_app = app.canonicalize().unwrap();

    take_manifest_reads();
    let error = resolve_graph_with_policy(&canonical_app, &policy).unwrap_err();
    let reads = take_manifest_reads();

    assert_eq!(reads, vec![canonical_app.join("Package.ashe")]);
    assert_eq!(
        error.message,
        "package manifest access denied by request policy"
    );
    assert!(error.manifest_path.starts_with(&canonical_app));
    assert!(!error.manifest_path.starts_with(&private));
    assert!(!error.message.contains(&private.display().to_string()));
}

#[test]
fn permissive_cli_policy_keeps_external_local_dependencies() {
    let directory = Directory::new();
    let app = directory.package(
        "workspace/app",
        "App",
        "1",
        "dependencies { package \"Shared\" path \"../shared\" }",
    );
    directory.package("workspace/shared", "Shared", "2", "");

    let graph = resolve_graph(&app).expect("external local dependency remains supported");

    assert_eq!(graph.packages.len(), 2);
    assert_eq!(graph.direct_dependencies["App"], ["Shared"]);
    assert_eq!(graph.edges[0].path, "../shared");
}

#[test]
fn restrictive_policy_uses_path_components_not_similar_prefixes() {
    let directory = Directory::new();
    let allowed = directory.package("workspace/allowed", "Allowed", "1", "");
    let prefix_neighbor = directory.package("workspace/allowed-secret", "Secret", "1", "");
    let policy = manifest_policy(&[&allowed]);
    let canonical_neighbor = prefix_neighbor.canonicalize().unwrap();

    take_manifest_reads();
    let error = resolve_graph_with_policy(&canonical_neighbor, &policy).unwrap_err();

    assert!(take_manifest_reads().is_empty());
    assert_eq!(
        error.message,
        "package manifest access denied by request policy"
    );
}

#[test]
fn restrictive_policy_without_read_grant_never_calls_manifest_reader() {
    let directory = Directory::new();
    let package = directory.package("workspace/app", "App", "1", "");
    let canonical_package = package.canonicalize().unwrap();
    let policy = AccessPolicy::restrictive(
        [canonical_package.clone()],
        [
            AccessGrant::new(FileClass::Manifest, FileOperation::ResolveSymlink),
            AccessGrant::new(FileClass::Manifest, FileOperation::CheckExistence),
            AccessGrant::new(FileClass::Manifest, FileOperation::QueryMetadata),
        ],
    )
    .unwrap();

    take_manifest_reads();
    let error = resolve_graph_with_policy(&canonical_package, &policy).unwrap_err();

    assert!(take_manifest_reads().is_empty());
    assert_eq!(
        error.message,
        "package manifest access denied by request policy"
    );
}

#[cfg(unix)]
#[test]
fn restrictive_policy_allows_internal_manifest_symlink_and_preserves_identity() {
    use std::os::unix::fs::symlink;

    let directory = Directory::new();
    let package = directory.package("workspace/app", "App", "1", "");
    let target_directory = package.join("manifests");
    fs::create_dir_all(&target_directory).unwrap();
    fs::rename(
        package.join("Package.ashe"),
        target_directory.join("real.ashe"),
    )
    .unwrap();
    symlink("manifests/real.ashe", package.join("Package.ashe")).unwrap();
    let policy = manifest_policy(&[&package]);
    let canonical_package = package.canonicalize().unwrap();

    let graph = resolve_graph_with_policy(&canonical_package, &policy).unwrap();

    assert_eq!(graph.root_name, "App");
    assert_eq!(graph.packages[0].manifest.name, "App");
    assert_eq!(graph.packages[0].root, package.canonicalize().unwrap());
}

#[cfg(unix)]
#[test]
fn restrictive_policy_rejects_manifest_symlink_outside_its_package_even_if_authorized() {
    use std::os::unix::fs::symlink;

    let directory = Directory::new();
    let package = directory.package("workspace/app", "App", "1", "");
    let other = directory.package("workspace/shared", "Shared", "1", "");
    fs::remove_file(package.join("Package.ashe")).unwrap();
    symlink(other.join("Package.ashe"), package.join("Package.ashe")).unwrap();
    let policy = manifest_policy(&[&package, &other]);
    let canonical_package = package.canonicalize().unwrap();

    take_manifest_reads();
    let error = resolve_graph_with_policy(&canonical_package, &policy).unwrap_err();

    assert!(take_manifest_reads().is_empty(), "linked target was read");
    assert_eq!(
        error.message,
        "package manifest access denied by request policy"
    );
    assert!(!error.manifest_path.starts_with(&other));
    assert!(!error.message.contains(&other.display().to_string()));
}

#[test]
fn intersected_roots_do_not_let_a_request_authorize_a_transitive_manifest() {
    let directory = Directory::new();
    let app = directory.package(
        "workspace/app",
        "App",
        "1",
        "dependencies { package \"Shared\" path \"../shared\" }",
    );
    let shared = directory.package("workspace/shared", "Shared", "2", "");
    let server = manifest_policy(&[&app]);
    let request = manifest_policy(&[&app, &shared]);
    let effective = server.constrained_by(&request);
    let canonical_app = app.canonicalize().unwrap();

    take_manifest_reads();
    let error = resolve_graph_with_policy(&canonical_app, &effective).unwrap_err();
    let reads = take_manifest_reads();

    assert_eq!(reads, vec![canonical_app.join("Package.ashe")]);
    assert_eq!(
        error.message,
        "package manifest access denied by request policy"
    );
    assert!(!error.manifest_path.starts_with(&shared));
}

#[cfg(unix)]
#[test]
fn restrictive_policy_allows_a_chain_of_internal_manifest_symlinks() {
    use std::os::unix::fs::symlink;

    let directory = Directory::new();
    let package = directory.package("workspace/app", "App", "1", "");
    let target_directory = package.join("manifests");
    fs::create_dir_all(&target_directory).unwrap();
    fs::rename(
        package.join("Package.ashe"),
        target_directory.join("real.ashe"),
    )
    .unwrap();
    symlink("real.ashe", target_directory.join("alias.ashe")).unwrap();
    symlink("manifests/alias.ashe", package.join("Package.ashe")).unwrap();
    let policy = manifest_policy(&[&package]);
    let canonical_package = package.canonicalize().unwrap();

    let graph = resolve_graph_with_policy(&canonical_package, &policy).unwrap();

    assert_eq!(graph.root_name, "App");
    assert_eq!(graph.packages[0].root, package.canonicalize().unwrap());
}

#[test]
fn authorized_graph_preserves_identity_edges_and_declared_dependency_path() {
    let directory = Directory::new();
    let app = directory.package(
        "workspace/app",
        "App",
        "1",
        "dependencies { package \"Shared\" path \"../shared\" }",
    );
    let shared = directory.package("workspace/shared", "Shared", "2", "");
    let policy = manifest_policy(&[&app, &shared]);
    let canonical_app = app.canonicalize().unwrap();

    let graph = resolve_graph_with_policy(&canonical_app, &policy).unwrap();

    assert_eq!(graph.root_name, "App");
    assert_eq!(graph.direct_dependencies["App"], ["Shared"]);
    assert_eq!(graph.edges.len(), 1);
    assert_eq!(graph.edges[0].from, "App");
    assert_eq!(graph.edges[0].to, "Shared");
    assert_eq!(graph.edges[0].path, "../shared");
    assert!(
        graph
            .packages
            .iter()
            .any(|package| package.root == app.canonicalize().unwrap())
    );
    assert!(
        graph
            .packages
            .iter()
            .any(|package| package.root == shared.canonicalize().unwrap())
    );
}

#[test]
fn locked_mode_requires_exact_lock_and_does_not_modify_stale_contents() {
    let directory = Directory::new();
    directory.package(".", "Demo", "0.1.0", "");
    let graph = resolve_graph(directory.root()).unwrap();
    assert!(update_lockfile(directory.root(), &graph.lock_contents, true).is_err());
    update_lockfile(directory.root(), &graph.lock_contents, false).unwrap();
    update_lockfile(directory.root(), &graph.lock_contents, true).unwrap();

    let lock_path = directory.root().join("Package.lock");
    fs::write(&lock_path, "user data\n").unwrap();
    let error = update_lockfile(directory.root(), &graph.lock_contents, true)
        .expect_err("stale lock must fail in locked mode");
    assert!(error.message.contains("stale"));
    assert_eq!(fs::read_to_string(lock_path).unwrap(), "user data\n");
}

#[test]
fn rejects_absolute_missing_mismatched_and_cyclic_dependencies() {
    let absolute = Directory::new();
    absolute.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"Outside\" path \"/tmp/outside\" }",
    );
    assert!(
        resolve_graph(absolute.root())
            .unwrap_err()
            .message
            .contains("relative")
    );

    let missing = Directory::new();
    missing.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"Missing\" path \"../missing\" }",
    );
    assert!(
        resolve_graph(missing.root())
            .unwrap_err()
            .message
            .contains("does not resolve")
    );

    let mismatch = Directory::new();
    mismatch.package("other", "Actual", "1", "");
    mismatch.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"Expected\" path \"other\" }",
    );
    assert!(
        resolve_graph(mismatch.root())
            .unwrap_err()
            .message
            .contains("manifest names")
    );

    let cycle = Directory::new();
    cycle.package(
        "a",
        "A",
        "1",
        "dependencies { package \"B\" path \"../b\" }",
    );
    cycle.package(
        "b",
        "B",
        "1",
        "dependencies { package \"A\" path \"../a\" }",
    );
    cycle.package(
        ".",
        "Demo",
        "1",
        "dependencies { package \"A\" path \"a\" }",
    );
    assert!(
        resolve_graph(cycle.root())
            .unwrap_err()
            .message
            .contains("cycle")
    );
}

#[test]
fn reports_deep_cycle_path_without_truncation() {
    const DEPTH: usize = 20;
    let cycle = Directory::new();
    for index in 0..DEPTH {
        let next = (index + 1) % DEPTH;
        cycle.package(
            &format!("packages/p{index}"),
            &format!("P{index}"),
            "1",
            &format!("dependencies {{ package \"P{next}\" path \"../p{next}\" }}"),
        );
    }
    cycle.package(
        ".",
        "Root",
        "1",
        "dependencies { package \"P0\" path \"packages/p0\" }",
    );

    let error = resolve_graph(cycle.root()).expect_err("dependency cycle must be rejected");
    let mut path = (0..DEPTH)
        .map(|index| format!("P{index}"))
        .collect::<Vec<_>>();
    path.insert(0, "Root".to_owned());
    path.push("P0".to_owned());
    assert_eq!(
        error.message,
        format!("package dependency cycle: {}", path.join(" -> "))
    );
}
