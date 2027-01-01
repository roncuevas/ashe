//! One load and one analysis of a package, asked as many times as needed
//! (AI-3 delivery 3a).
//!
//! Files are read by [`Snapshot::load`] only. Every answer, digest and fragment
//! comes from the text read then, so they agree with each other even if a file
//! changes later. A snapshot keeps nothing on disk and is never updated.
//!
//! It is not a sandbox: it reads whatever the loader reads for the package.

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::AtomicUsize;

use ashe_ast::Span;
use ashe_loader::{
    GeneratedModules, LoadedProject, LockPolicy, PolicyGeneratedModules, load_project_sources,
    load_project_sources_with_names, load_project_sources_with_policy,
};
use ashe_modules::{ModuleSource, Reference, ResolvedModules, SourceFile};
use ashe_package::AccessPolicy;
use ashe_semantics::{Analysis, Recorded, analyze, analyze_library, analyze_recording};

use crate::collect::package_declarations;
use crate::references::file_digest;
use crate::{QueryError, SymbolRecord};

/// What a snapshot records beyond the semantic gate. Each costs memory or time,
/// so a caller asks only for what it will query. Declarations, fragments and
/// digests are always available.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Facts {
    /// Expression types, for [`Snapshot::types`].
    pub types: bool,
    /// Uses of top-level declarations, for [`Snapshot::references`].
    pub references: bool,
    /// Uses of parameters, locals and members too. Includes `references`.
    pub bindings: bool,
}

impl Facts {
    /// Everything, for a caller that does not know its questions beforehand.
    pub const ALL: Self = Self {
        types: true,
        references: true,
        bindings: true,
    };

    /// Whether what this recorded answers what `asked` needs.
    pub(crate) fn covers(self, asked: Self) -> bool {
        (!asked.types || self.types)
            && (!asked.references || self.references || self.bindings)
            && (!asked.bindings || self.bindings)
    }
}

/// A package that loaded, resolved and passed analysis.
pub struct Snapshot {
    pub(crate) project: LoadedProject,
    pub(crate) facts: Facts,
    /// Empty unless references were recorded.
    pub(crate) references: Vec<Reference>,
    /// Empty unless bindings were recorded.
    pub(crate) recorded: Recorded,
    /// `Some` when types were recorded.
    pub(crate) analysis: Option<Analysis>,
    /// Maps the analyzer's spans back to modules. Empty when nothing was
    /// recorded.
    pub(crate) files: Vec<SourceFile>,
    module_order: OnceLock<Vec<usize>>,
    pub(crate) type_query_count: AtomicUsize,
    pub(crate) type_span_order: OnceLock<Vec<Span>>,
}

impl Snapshot {
    /// Loads the package rooted at `root` as `check` discovers it, with the
    /// lockfile ignored, and analyzes it once. It fails closed: any loading,
    /// resolution or analysis error is returned and there is no snapshot.
    ///
    /// `generated` supplies the root package's generated modules; the loader
    /// calls it for that package only.
    pub fn load(
        root: &Path,
        generated: GeneratedModules<'_>,
        facts: Facts,
    ) -> Result<Self, QueryError> {
        if !places_names(facts) {
            return Self::analyze(read(root, generated)?, facts);
        }
        let policy = AccessPolicy::permissive();
        let generated = |root: &Path, name: &str, _: &AccessPolicy| generated(root, name);
        Self::load_with_policy(root, &generated, facts, &policy)
    }

    /// Loads and analyzes one request under an immutable access policy.
    ///
    /// The loader applies this same policy before resolving manifests, reading
    /// sources, and calling the generated-module provider. A denial returns no
    /// snapshot or partial semantic result. A new request must call this method
    /// again with its current policy; this snapshot remains the result of the
    /// request that created it.
    pub fn load_with_policy(
        root: &Path,
        generated: PolicyGeneratedModules<'_>,
        facts: Facts,
        policy: &AccessPolicy,
    ) -> Result<Self, QueryError> {
        let load = if places_names(facts) {
            load_project_sources_with_names
        } else {
            load_project_sources_with_policy
        };
        let project =
            load(root, LockPolicy::Ignore, generated, policy).map_err(QueryError::Load)?;
        Self::analyze(project, facts)
    }

    /// Resolves and analyzes sources already read.
    fn analyze(project: LoadedProject, facts: Facts) -> Result<Self, QueryError> {
        let (resolved, references) = if facts.references || facts.bindings {
            project.clone().resolve_recording()
        } else {
            project
                .clone()
                .resolve()
                .map(|resolved| (resolved, Vec::new()))
        }
        .map_err(QueryError::Load)?;
        let (analysis, recorded, resolved) = check(resolved, facts.bindings)?;
        // Released before the bundled program, as these queries always did.
        let analysis = facts.types.then_some(analysis);
        Ok(Self {
            project,
            facts,
            references,
            recorded,
            analysis,
            files: if facts == Facts::default() {
                Vec::new()
            } else {
                resolved.files
            },
            module_order: OnceLock::new(),
            type_query_count: AtomicUsize::new(0),
            type_span_order: OnceLock::new(),
        })
    }

    /// The top-level declarations of the root package, sorted by
    /// `(package, module, file, range.start)`.
    pub fn symbols(&self) -> Vec<SymbolRecord> {
        package_declarations(self.project.modules(), self.project.root_name())
    }

    /// The analyzed text of `range` in `file`, named as query results name it.
    /// `None` for a file that was not loaded or a range that is not in it.
    pub fn text(&self, file: &str, range: Span) -> Option<&str> {
        self.module(file)?.source.get(range.start..range.end)
    }

    /// The SHA-256 of the analyzed bytes of `file`, as query results carry it.
    pub fn digest(&self, file: &str) -> Option<String> {
        Some(file_digest(&self.module(file)?.source))
    }

    pub(crate) fn module(&self, file: &str) -> Option<&ModuleSource> {
        let modules = self.project.modules();
        let order = self.module_order.get_or_init(|| {
            let mut order = (0..modules.len()).collect::<Vec<_>>();
            order.sort_unstable_by(|left, right| {
                modules[*left]
                    .display_path
                    .cmp(&modules[*right].display_path)
                    .then_with(|| left.cmp(right))
            });
            order
        });
        let position = order.partition_point(|index| modules[*index].display_path.as_str() < file);
        let index = *order.get(position)?;
        (modules[index].display_path == file).then(|| &modules[index])
    }
}

/// Whether answers from these facts place names, so that the load should
/// keep where they stand.
fn places_names(facts: Facts) -> bool {
    facts.references || facts.bindings
}

/// Reads a package for any query: same discovery as `check`, lockfile ignored.
pub(crate) fn read(
    root: &Path,
    generated: GeneratedModules<'_>,
) -> Result<LoadedProject, QueryError> {
    load_project_sources(root, LockPolicy::Ignore, generated).map_err(QueryError::Load)
}

/// The semantic gate every query shares, with what it established. A package
/// with `fn main` is checked as `check` checks it. A library package is
/// queryable without one, and must use library mode: with a missing-entry error
/// in the list, `analyze` skips generic instance expansion.
///
/// The bundled program comes back so that each caller chooses what to release
/// first: peak memory depends on that order.
pub(crate) fn check(
    resolved: ResolvedModules,
    bindings: bool,
) -> Result<(Analysis, Recorded, ResolvedModules), QueryError> {
    let library = !resolved.program.functions.iter().any(|f| f.name == "main");
    let (source, program) = (&resolved.source, &resolved.program);
    let passed = if bindings {
        analyze_recording(source, program, library)
    } else if library {
        analyze_library(source, program).map(|analysis| (analysis, Recorded::default()))
    } else {
        analyze(source, program).map(|analysis| (analysis, Recorded::default()))
    };
    match passed {
        Ok((analysis, recorded)) => Ok((analysis, recorded, resolved)),
        Err(errors) => Err(QueryError::Semantic {
            errors,
            files: resolved.files,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_generated(
        _root: &Path,
        _package: &str,
    ) -> Result<Vec<ModuleSource>, ashe_loader::LoadError> {
        Ok(Vec::new())
    }

    #[test]
    fn lazy_module_index_matches_display_path_lookup() {
        let root = std::env::temp_dir().join(format!(
            "ashe-query-snapshot-module-index-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Sources")).expect("create source directory");
        std::fs::create_dir_all(root.join("deps/Z/Sources"))
            .expect("create dependency source directory");
        std::fs::write(
            root.join("Package.ashe"),
            "package \"A\" {\n    version \"0.1.0\"\n    dependencies { package \"Z\" path \"deps/Z\" }\n}\n",
        )
        .expect("write manifest");
        std::fs::write(
            root.join("deps/Z/Package.ashe"),
            "package \"Z\" {\n    version \"0.1.0\"\n}\n",
        )
        .expect("write dependency manifest");
        let root_source = "fn main() {}\n";
        let dependency_source = "public fn value() -> Int { return 3 }\n";
        std::fs::write(root.join("Sources/main.ashe"), root_source).expect("write root source");
        std::fs::write(root.join("deps/Z/Sources/main.ashe"), dependency_source)
            .expect("write dependency source");

        let snapshot = Snapshot::load(&root, &no_generated, Facts::ALL)
            .unwrap_or_else(|_| panic!("analyze package"));
        assert_eq!(
            snapshot.text(
                "Sources/main.ashe",
                Span {
                    start: 0,
                    end: root_source.len()
                }
            ),
            Some(root_source)
        );
        assert_eq!(
            snapshot.text(
                "Dependencies/Z/Sources/main.ashe",
                Span {
                    start: 0,
                    end: dependency_source.len()
                }
            ),
            Some(dependency_source)
        );
        let root_module = snapshot
            .module("Sources/main.ashe")
            .expect("root module is indexed");
        let dependency_module = snapshot
            .module("Dependencies/Z/Sources/main.ashe")
            .expect("homonymous dependency module is indexed");
        assert_ne!(root_module.id.package, dependency_module.id.package);
        assert_eq!(
            root_module.id.logical_path,
            dependency_module.id.logical_path
        );
        assert_eq!(
            snapshot.text("Sources/absent.ashe", Span { start: 0, end: 0 }),
            None
        );

        for module in snapshot.project.modules() {
            let expected = snapshot
                .project
                .modules()
                .iter()
                .find(|candidate| candidate.display_path == module.display_path)
                .expect("the module is present in the original scan");
            let actual = snapshot
                .module(&module.display_path)
                .expect("indexed lookup finds each loaded module");
            assert!(std::ptr::eq(actual, expected));
        }

        std::fs::remove_dir_all(root).expect("remove fixture");
    }
}
