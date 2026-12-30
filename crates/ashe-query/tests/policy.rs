use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ashe_loader::{LoadError, PolicyGeneratedModules};
use ashe_modules::ModuleSource;
use ashe_package::{AccessGrant, AccessPolicy, FileClass, FileOperation};
use ashe_query::{
    Facts, QueryError, ReferenceQuery, Snapshot, TypeSelection, package_references_with_policy,
    package_symbols, package_symbols_with_policy, package_types, package_types_with_policy,
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
const FILE: &str = "Sources/main.ashe";
const SOURCE: &str = "struct Shape { width: Int }\nfn main() { const shape = Shape(width: 3) }\n";

struct Package(PathBuf);

impl Package {
    fn new(label: &str) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("query-policy-{label}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Sources")).expect("sources directory");
        fs::write(
            root.join("Package.ashe"),
            "package \"Root\" { version \"0.1.0\" }\n",
        )
        .expect("manifest");
        fs::write(root.join(FILE), SOURCE).expect("source");
        Self(root.canonicalize().expect("canonical root"))
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn no_generated(
    _root: &Path,
    _package: &str,
    _policy: &AccessPolicy,
) -> Result<Vec<ModuleSource>, LoadError> {
    Ok(Vec::new())
}

fn policy(root: &Path, source_content: bool) -> AccessPolicy {
    policy_roots([root], source_content)
}

fn policy_roots<'a>(
    roots: impl IntoIterator<Item = &'a Path>,
    source_content: bool,
) -> AccessPolicy {
    let mut grants = Vec::new();
    for class in [FileClass::Manifest, FileClass::Source] {
        for operation in [
            FileOperation::ResolveSymlink,
            FileOperation::CheckExistence,
            FileOperation::QueryMetadata,
            FileOperation::EnumerateDirectory,
            FileOperation::DiscoverEntry,
        ] {
            grants.push(AccessGrant::new(class, operation));
        }
    }
    grants.push(AccessGrant::new(
        FileClass::Manifest,
        FileOperation::ReadContent,
    ));
    if source_content {
        grants.push(AccessGrant::new(
            FileClass::Source,
            FileOperation::ReadContent,
        ));
    }
    AccessPolicy::restrictive(roots.into_iter().map(Path::to_path_buf), grants)
        .expect("canonical policy roots")
}

fn selection() -> TypeSelection {
    TypeSelection::Within {
        within: None,
        limit: None,
    }
}

fn must<T>(result: Result<T, QueryError>) -> T {
    match result {
        Ok(value) => value,
        Err(_) => panic!("authorized query should succeed"),
    }
}

#[test]
fn policy_queries_match_permissive_answers_for_authorized_inputs() {
    let package = Package::new("allowed");
    let allowed = policy(&package.0, true);
    let provider = |_: &Path, _: &str, request: &AccessPolicy| {
        assert!(std::ptr::eq(request, &allowed));
        Ok(Vec::new())
    };
    let generated: PolicyGeneratedModules<'_> = &provider;
    let query = ReferenceQuery::Symbol("Root.main#struct:Shape".to_owned());

    let symbols = must(package_symbols_with_policy(&package.0, generated, &allowed));
    assert_eq!(
        symbols,
        must(package_symbols(&package.0, &|_, _| Ok(Vec::new())))
    );
    assert_eq!(
        must(package_references_with_policy(
            &package.0, generated, &query, &allowed
        )),
        must(ashe_query::package_references(
            &package.0,
            &|_, _| Ok(Vec::new()),
            &query
        ))
    );
    assert_eq!(
        must(package_types_with_policy(
            &package.0,
            generated,
            FILE,
            selection(),
            &allowed
        )),
        must(package_types(
            &package.0,
            &|_, _| Ok(Vec::new()),
            FILE,
            selection()
        ))
    );
    let snapshot = must(Snapshot::load_with_policy(
        &package.0,
        generated,
        Facts::ALL,
        &allowed,
    ));
    assert!(!snapshot.symbols().is_empty());
}

#[test]
fn a_new_restrictive_request_does_not_reuse_a_permissive_snapshot() {
    let package = Package::new("revoked");
    let permissive = must(Snapshot::load(
        &package.0,
        &|_, _| Ok(Vec::new()),
        Facts::ALL,
    ));
    let denied = package_symbols_with_policy(&package.0, &no_generated, &policy(&package.0, false));

    assert!(matches!(
        denied,
        Err(QueryError::Load(LoadError::AccessDenied))
    ));
    assert!(
        permissive
            .symbols()
            .iter()
            .any(|symbol| symbol.id.name == "Shape")
    );
}

#[test]
fn a_transitive_manifest_denial_returns_no_query_result() {
    let package = Package::new("transitive");
    let dependency = package.0.with_file_name(format!(
        "{}-dependency",
        package.0.file_name().expect("root name").to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&dependency);
    fs::create_dir_all(dependency.join("Sources")).expect("dependency sources");
    fs::write(
        dependency.join("Package.ashe"),
        "package \"Private\" { version \"0.1.0\" }\n",
    )
    .expect("dependency manifest");
    fs::write(
        dependency.join("Sources/lib.ashe"),
        "public fn hidden() {}\n",
    )
    .expect("dependency source");
    let dependency_name = dependency.file_name().unwrap().to_string_lossy();
    fs::write(
        package.0.join("Package.ashe"),
        format!(
            "package \"Root\" {{ version \"0.1.0\" dependencies {{ package \"Private\" path \"../{dependency_name}\" }} }}\n"
        ),
    )
    .expect("root dependency edge");

    let result = Snapshot::load_with_policy(
        &package.0,
        &no_generated,
        Facts::ALL,
        &policy(&package.0, true),
    );
    assert!(matches!(
        result,
        Err(QueryError::Load(LoadError::AccessDenied))
    ));
    let allowed = policy_roots([package.0.as_path(), dependency.as_path()], true);
    assert!(Snapshot::load_with_policy(&package.0, &no_generated, Facts::ALL, &allowed,).is_ok());
    let _ = fs::remove_dir_all(dependency);
}

#[test]
fn concurrent_requests_keep_their_policies_independent() {
    let package = Package::new("parallel");
    let root = package.0.clone();
    let permitted = policy(&root, true);
    let denied = policy(&root, false);
    let permitted_root = root.clone();
    let allowed = std::thread::spawn(move || {
        Snapshot::load_with_policy(&permitted_root, &no_generated, Facts::default(), &permitted)
            .is_ok()
    });
    let denied_root = root;
    let refused = std::thread::spawn(move || {
        Snapshot::load_with_policy(&denied_root, &no_generated, Facts::default(), &denied).is_err()
    });

    assert!(allowed.join().expect("allowed request thread"));
    assert!(refused.join().expect("denied request thread"));
}

#[test]
fn denial_is_path_free_and_does_not_publish_partial_facts() {
    let package = Package::new("diagnostic");
    let result = Snapshot::load_with_policy(
        &package.0,
        &no_generated,
        Facts::ALL,
        &policy(&package.0, false),
    );

    match result {
        Err(QueryError::Load(LoadError::AccessDenied)) => {}
        _ => panic!("denial must return no partial facts and no path-bearing error"),
    }
}
