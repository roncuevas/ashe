# Release gates by stage

Apply the gates that match the declared version scope. A failed gate blocks that version only when it is required below or when a demonstrated defect affects a promised feature. A missing measurement is an open gate; a hypothetical scenario with no supported route or reproducer is not. Record N/A with a reason in the release report.

## Every stage

- Deliver the features named in that stage's scope and checklist; execute documented examples and preserve accepted behavior with regression tests.
- Require formatting, warning-free Clippy, locked workspace tests, applicable integration tests, invalid-input diagnostics, and relevant bounded fuzzing when lexer/parser behavior changes.
- Fix demonstrated critical correctness, memory-safety, data-loss, or security defects in supported paths. Review unsafe code, FFI boundaries, dependencies, and license obligations that ship in this stage.
- Document implemented behavior, known limitations, and any deferred work. Do not call a proposal a guarantee.
- Reuse established infrastructure where it fits and record material custom implementations and licenses.
- When hosted CI is configured for the repository, require the applicable workflows to pass on the integrated release candidate. For main-only workflows, this means the candidate must reach `main` and the resulting run must pass; local checks do not substitute for that hosted gate. If no applicable hosted workflow exists, record CI as N/A with a reason.

## v0.1 experimental compiler foundation

- Freeze the feature scope in `V0.1_SCOPE.md`. Require a working `main` program, supported frontend-to-LLVM pipeline, diagnostics, documented arithmetic/array safety, and native execution on macOS ARM64 and Fedora Linux.
- Require the finite ownership coverage and temporary-invariant check in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md). Do not require the v0.3 borrow checker, general lifetime analysis, concurrent reference counting, or v1.0 ABI stability.
- Require `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, the sanitizer ownership fixture at `-O0` and `-O2`, benchmark harness tests, archive/license verification, and a fresh offline CLI install/check/run on macOS and Fedora. Fedora native performance evidence must be distinguished from container evidence.
- Performance gate: record the source hash, commit, host, OS, tool versions, p50/p95, peak RSS, executable size, and output correctness for `check`, `build` Debug/Release, and `run` Debug/Release. Use `scripts/measure-fedora-performance.sh` (2 warmups; 30 check/run samples and 10 build samples per fixture/profile) plus `python3 benchmarks/measure_cargo_build.py --repeats 5` for cold-target, warm no-op, and parser-invalidation builds. This first release establishes a baseline; no comparison to a nonexistent Ashe release or arbitrary regression threshold is required. Native Fedora measurements are required before closing the Fedora performance gate.
- Distribution gate: package all workspace crates offline, verify extracted archives and license metadata, install the CLI into a fresh root, and verify version/check/run output. When publishing actual release archives, generate and verify SHA-256 checksums and notices for those exact files. A Git tag is checked only at an explicitly authorized release candidate/publishing step.

## v0.2 core language

- Apply every-stage gates to the published v0.2 feature list. Add only tests for implemented aggregates, collections, generics, protocols, errors, and control-flow features in scope. Ownership proof remains bounded to its supported subset; do not imply a complete borrow checker.
- Record compilation/runtime baselines against v0.1 using matched hosts, toolchains, fixtures, and flags. Explain material regressions; do not impose a performance budget until one is approved.
- Verify the crate packages and fresh install remain usable after adding features.

## v0.3 memory safety

- Specify and test move paths, borrows, lifetimes, deterministic destruction, `Copyable`, partial initialization, and foreign-memory boundaries promised by v0.3.
- Require compiler diagnostics for invalid moves/borrows, negative tests, control-flow and drop tests, and sanitizer tests. Audit shared-reference/cycle behavior only if that feature enters the stage scope.

## v0.4–v0.9

- Gate each release against that checklist's concrete runtime, concurrency, ecosystem, package, tooling, or interoperability deliverables. Require platform and ABI tests only for targets/interfaces claimed by that version. Do not inherit v1.0 stability guarantees early.
- Gate v0.8-C in separate slices. **C1** requires the approved private scalar status ABI and typed error mapping, `catch_unwind` under verified `panic=unwind`, an unmodified Rust fixture called by a real CLI-built Ashe consumer, preservation of `foreign "C"` and the v0.8-A/B String path, and workspace/Clippy/format/sanitizer plus hosted Fedora/fuzz checks on the integrated commit. Its limited technical GO is recorded at `9230f87`. **C2 discovery** requires locked Cargo metadata with explicit target/features, pinned rustdoc JSON with format validation, exact identity/signature normalization, fail-closed automatic/metadata-required/rejected classification, deterministic positive/negative/cfg/features tests, and diagnostics. **G1 plan-only** validates the companion overlay, exact v2 references, separate pre-lock recipe identity and resolved-input fingerprints, deterministic dependency graph, path/symlink/conflict safety, and v1/v2 compatibility; it does not generate executable wrappers or modules. G1 reached limited technical GO at merge commit `8c06d760`; evidence is in [`v0.8.0-C2-G1-report.md`](releases/v0.8.0-C2-G1-report.md). **G2 generation** reached limited technical GO at integrated merge commit `4c6fca1` through PR #30 after deterministic sidecar, typed Ashe module and `.asheffi` generation for the approved scalar APIs and opt-in `&str -> String`, locked Cargo compilation, exact fingerprints/identities, path/stale-generation protection, panic/ownership checks, and internal artifact tests; the Rust `cdylib` internals are not sanitizer-instrumented. The G2 report records integrated Fedora CI and fuzz evidence. **G3** reached limited technical GO at integrated `main` merge commit `0adf9ddfa7e1e77802b5af1eb217e158a1ce4b72` (PR #31): a real Ashe CLI consumer imports the active generated module, links the sidecar, and executes admitted signatures; nested overlay selection, stale outputs, conflicts, read-only `ashe check`, and cleanup are covered. **G4** reached limited technical GO and closes the approved C2 scope at integrated merge commit `0a985d940d8d8876ba76d9d270d15ecc5153cf7a` (PR #32). The authorized head's five hosted checks passed; integrated Fedora 44 CI and all three fuzzers passed, and macOS ARM64 workspace tests passed. G4's accepted N/A measurements, actual Debug-sidecar loading, hashes, benchmark results, and sanitizer/platform limits are recorded in [`v0.8.0-C2-G4-report.md`](releases/v0.8.0-C2-G4-report.md). No limited slice GO by itself constitutes overall v0.8 acceptance or authorizes a release/tag.

## v1.0 release candidate and stable release

- Require complete reviewed specification, stable compatibility and ABI policy, migration guidance, supported target matrix, release artifacts with verified checksums/notices, security/dependency review, documented performance budgets and representative measurements, and a clean install from the release artifacts.
- Any unresolved defect affecting a promised guarantee blocks GO. Future features outside the stable scope do not.
