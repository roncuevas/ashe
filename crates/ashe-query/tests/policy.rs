use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ashe_ast::Span;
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
    assert_eq!(
        snapshot.text(FILE, Span { start: 0, end: 6 }),
        Some("struct")
    );
    assert!(snapshot.digest(FILE).is_some());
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

    let server_narrow = policy(&package.0, true);
    let client_roots = [package.0.clone(), dependency.canonicalize().unwrap()];
    let effective_narrow = server_narrow
        .restricted_to_roots(client_roots.clone())
        .expect("canonical request roots");
    let result =
        Snapshot::load_with_policy(&package.0, &no_generated, Facts::ALL, &effective_narrow);
    assert!(matches!(
        result,
        Err(QueryError::Load(LoadError::AccessDenied))
    ));
    let server = policy_roots([package.0.as_path(), dependency.as_path()], true);
    let broad_client = server
        .restricted_to_roots(client_roots)
        .expect("canonical request roots");
    let snapshot = must(Snapshot::load_with_policy(
        &package.0,
        &no_generated,
        Facts::ALL,
        &broad_client,
    ));
    assert!(!snapshot.symbols().is_empty());

    let reduced_client = server
        .restricted_to_roots([package.0.clone()])
        .expect("canonical reduced request roots");
    assert!(matches!(
        Snapshot::load_with_policy(&package.0, &no_generated, Facts::ALL, &reduced_client),
        Err(QueryError::Load(LoadError::AccessDenied))
    ));
    assert!(
        !snapshot.symbols().is_empty(),
        "active request stays stable"
    );
    let _ = fs::remove_dir_all(dependency);
}

#[test]
fn client_roots_cannot_expand_server_authority() {
    let package = Package::new("client-expansion");
    let parent = package.0.parent().expect("package parent").to_path_buf();
    let server = policy(&package.0, true);
    let client_scope = server
        .restricted_to_roots([parent.clone(), package.0.clone()])
        .expect("canonical client roots");

    let result = must(Snapshot::load_with_policy(
        &package.0,
        &no_generated,
        Facts::ALL,
        &client_scope,
    ));
    assert!(
        result
            .symbols()
            .iter()
            .any(|symbol| symbol.id.name == "Shape")
    );
    assert_eq!(
        client_scope.decide(
            FileClass::Source,
            FileOperation::ReadContent,
            &parent.join("private").join("secret.ashe")
        ),
        ashe_package::AccessDecision::Denied
    );
    assert_eq!(
        client_scope.decide(
            FileClass::GeneratedModule,
            FileOperation::ReadContent,
            &package.0.join("generated.ashe")
        ),
        ashe_package::AccessDecision::Denied
    );
}

#[test]
fn concurrent_client_requests_keep_root_scopes_independent() {
    let package = Package::new("parallel");
    let root = package.0.clone();
    let server = policy(&root, true);
    let permitted = server
        .restricted_to_roots([root.clone()])
        .expect("canonical permitted scope");
    let denied = server
        .restricted_to_roots(std::iter::empty())
        .expect("empty scope denies access");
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
