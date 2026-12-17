# Ashe project status

This document distinguishes confirmed decisions from proposals and unanswered questions.

## v0.1 closure status — 2026-12-16

The v0.1 feature scope is frozen and its validation stage is **GO**. Gate results, finite acceptance evidence, and bounded limitations are in [`releases/v0.1.0-report.md`](releases/v0.1.0-report.md) and [`releases/v0.1.0-checklist.md`](releases/v0.1.0-checklist.md). The native Fedora 45 baseline is in [`performance.md`](performance.md). Historical per-regression notes below are context, not current blockers. This GO does not tag or publish a release.

The ownership architecture has been audited across lowering, typed IR, temporary scopes, drop glue, error cleanup, and LLVM emission. Ordinary generated programs no longer contain the process-wide allocation registry or exit sweep; allocation tracking is enabled only for sanitizer tests. A centralized temporary verifier requires each tracked owned temporary to be dropped or transferred, and reports a source-located codegen error otherwise. The finite v0.1 coverage and its limits are documented in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md). No leak is currently demonstrated in the supported paths. General borrowing, lifetimes, atomic sharing, and cycles remain future work; v0.3 has begun a bounded whole-binding move slice below.

macOS ARM64 passed all 263 workspace tests, formatting, Clippy with warnings denied, 13 benchmark harness tests, archive/license verification, fresh offline CLI install/check/run, and `git diff --check` on the recorded source tree. The full Fedora 44 aarch64 container script also passed after the final module extraction, including archive/license verification, ASan/UBSan, sample execution, and fresh offline CLI install/check/run. Fedora 45 native checks and benchmark reports are recorded with tool versions and source identity in the release report and performance baseline. No demonstrated defect blocks the frozen v0.1 scope.

## v0.3 closure status — 2026-12-16

The v0.3 memory-safety technical stage is **GO** on integrated commit `48862b6`. Main-only Fedora CI run [49935548429](https://github.com/roncuevas/Ashe/actions/runs/49935548429) and frontend lexer/parser fuzz run [49935548590](https://github.com/roncuevas/Ashe/actions/runs/49935548590) passed; native Fedora 45 functional validation was user-reported as passing, and macOS ARM64 tests, Clippy, formatting, and ownership sanitizers are recorded in the report. The supported subset includes whole-binding `own` moves, call-scoped shared/mutable borrows on whole bindings, structural `Copyable`, and tested CoW/drop routes. Mutable field/index places, partial field/index moves, classes/cycles, concurrent reference counts, public FFI ownership, and general lifetime parameters remain outside v0.3. The technical GO does not publish a tag or release. See [`releases/v0.3.0-report.md`](releases/v0.3.0-report.md) and [`releases/v0.3.0-checklist.md`](releases/v0.3.0-checklist.md). v0.1 remains closed and is not reopened.

## Language decisions and implementation evidence

**Arithmetic and array-safety design confirmed — 2026-12-15:** ordinary integer arithmetic and ordinary array subscripting trap on overflow or invalid bounds in Debug and Release, without `try`/`throws`. Checked operations return `Result<T, E>` with `success`/`failure`. Integer APIs are `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`; checked division distinguishes division by zero from quotient overflow. Wrapping and saturating variants cover addition, subtraction, and multiplication. `Array.checkedAt(index)` returns `Result<Element, BoundsError>`. Equivalent integer rules apply as other integer types are implemented. LLVM may remove checks only when safety is proven. **Implementation status:** `Int` checked/wrapping/saturating operations, specialized checked `Result` values, `checkedAt`, and ordinary array traps are implemented; `try` cannot make arithmetic or invalid indexing recoverable. The current macOS ARM64 workspace suite passes 262 tests. Fedora 44 aarch64 and x86_64 Docker pass `scripts/test-fedora.sh` with Rust/Cargo 1.100.1 and Clang 22.1.8; x86_64 runs under emulation on an ARM64 host. Native Fedora hardware remains separately user-reported. Other integer types remain future work. Optional binding is `if const`; `if let` is rejected.

**Argument-label design confirmed — 2026-12-15:** existing `name: Type` declarations remain unlabeled by default; `external internal: Type` adds an independent call-site label and `_ internal: Type` explicitly omits one. Labels may be mixed with the currently implemented generic inference and protocol constraints, are validated statically with source-located diagnostics, and are erased before typed IR. A native CLI regression executes labeled calls to a generic function constrained by `Equatable` and a user protocol. Parameter ownership modes and Swift/Kotlin binding generation remain future work. Overload identity uses base name, arity, ordered labels, and parameter types; return type, internal names, ownership modes, and generic constraints do not distinguish overloads. Function overloading remains unimplemented, so repeated function names are rejected. The current 262-test macOS ARM64 suite and full Fedora 44 aarch64 and x86_64 Docker scripts validate parsing, diagnostics, generic calls, protocol-constrained specialization, IR erasure, and native output; x86_64 runs under emulation on an ARM64 host. See [`ARGUMENT_LABELS.md`](ARGUMENT_LABELS.md).

Generated programs flush and check `stdout` after `main()`; a write or flush error provisionally returns process status 1 without a diagnostic or typed I/O error.

`ashe check` now shares the compiler pipeline through LLVM IR emission with `build` and `run`, so it reports lowering and backend-subset errors instead of accepting a program that cannot emit LLVM. It still does not invoke Clang or another native tool. The CLI integration suite validates four representative benchmark fixtures through this path; the refreshed macOS ARM64 check latency and RSS samples are in [`performance.md`](performance.md) and `benchmarks/results/macos-arm64-check.json`. The current macOS ARM64 suite passes 262 workspace tests, formatting, Clippy, and all 8 benchmark harness tests. The current Fedora 44 aarch64 and x86_64 container scripts pass the full checks, including workspace tests, formatting, Clippy, packaging/license checks, ASan/UBSan, and CLI install/run verification; x86_64 runs under emulation on an ARM64 host.

The ASan/UBSan allocation probe covers an owned `Array<String>` evaluated inside a string interpolation before a later interpolation expression propagates an error. It also reads `.count` from a temporary struct field (`makeBag().values.count`) and a nested temporary array (`makeNestedTexts()[0].count`), builds and catches a user-defined enum error carrying a dynamic `String`, and appends dynamic strings to `Array<String?>`, copies the array, and replaces an element while preserving the original payload. The allocation probe reports no live allocations after both arrays drop. It also creates both successful and failed `Result<String, BoundsError>` values with `checkedAt` as the first call argument before a later argument propagates an error. The tracked allocation registry is empty before process cleanup on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation on the ARM64 host. These add tested temporary-expression paths; they do not establish complete cleanup coverage.

The sanitizer fixture now reads `.count` from an owned array produced by `??` on both the present-optional and nil-fallback branches. The ASan/UBSan allocation probe is empty on macOS ARM64 and Fedora 44 aarch64 Docker; the macOS workspace suite and full Fedora validation pass. This covers one composed access path and does not close the broader temporary-expression ownership gap.

The sanitizer fixture also passes an owned `String` extracted from `makeTextTuple().1.0` as the first argument to a call whose later argument propagates a conversion error. ASan/UBSan at `-O0` and `-O2` and the pre-cleanup allocation probe passed on the macOS ARM64 worktree when this regression was added. This is historical evidence for one tuple/call-error route; the current finite audit and release status are summarized at the top of this document.

The sanitizer fixture also checks that iterating a temporary `Array<String>` from `makeTexts()` releases the loop snapshot when the body propagates a conversion error to an outer `catch`. The ASan/UBSan allocation probe was empty on macOS ARM64 and Fedora 44 aarch64 Docker. The full Fedora 44 container script passed on that fixture. This is preview collection-iteration coverage outside frozen v0.1 scope; see the finite matrix and current platform report above.

A second owned-array iteration probe catches an error inside the loop, reads the borrowed element after the catch, then exits with `break`. The snapshot remained alive through the locally handled error and all dynamic array/string allocations were released at loop exit on macOS ARM64 and Fedora 44 aarch64 Docker under ASan/UBSan. This is historical preview coverage for a nested catch/loop exit path.

**macOS validation snapshot (2026-12-16, commit `d917a5f`):** macOS 27.2.1 ARM64 with Rust/Cargo 1.99.1 and Clang 22.1.8 passed `cargo test -p ashe-cli --test sanitizers` (the integration fixture builds and executes ASan/UBSan programs at `-O0` and `-O2`, then asserts the allocation registry is empty), all 262 workspace tests across 22 suites, formatting, Clippy with warnings denied, and all 13 benchmark harness tests. This is historical platform evidence; v0.1's final decision and source identity are recorded at the top of this document and in the release report.

**Fedora 44 container validation snapshot (2026-12-16, commit `4ee789c`):** the complete `bash scripts/test-fedora.sh` passed in a Fedora 44 aarch64 container on the Apple Silicon host. It passed formatting, the 96-file source-size policy, workspace tests, Clippy, offline crate packaging/archive/license verification, all 13 benchmark harness tests, ASan/UBSan ownership coverage, native sample execution, and fresh offline CLI installation/check/run. `CARGO_TARGET_DIR=/tmp/ashe-fedora-target` kept Linux artifacts inside the container. Native Fedora 45 evidence is now recorded separately in the closure report and performance baseline.

File-level transparent type aliases are implemented provisionally: aliases can chain or refer forward and can name arrays, optionals, and tuples. They resolve through the existing type checker and retain the identity and construction syntax of their underlying nominal types. Generic alias parameters and using alias names as constructors are unsupported.

The sanitizer fixtures return both successful and failed `Result<String, BoundsError>` values from a helper, pass them with owned `String` arguments to a normally returning call, and place successful and failed `Result<Array<String>, BoundsError>` values inside a tuple whose later element propagates an error. A separate test covers these results nested in `Optional` and switched from an owned `checkedAt` temporary, with `try` propagation from both `success` and `failure` case bodies. ASan/UBSan runs with Clang `-O0` and `-O2`; the allocation registry is empty on macOS ARM64 and Fedora 44 aarch64 Docker. The current macOS suite and full Fedora 44 aarch64 and x86_64 container scripts passed their recorded checks; x86_64 runs under emulation on an ARM64 host. This entry describes selected covered paths and is historical; the complete finite ownership disposition is in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md), and the final v0.1 decision is GO.

Fresh Fedora 44 aarch64 validation at commit `f6d6916` and x86_64 validation at `2cdd036` reran `bash scripts/test-fedora.sh` with `CARGO_TARGET_DIR` isolated inside each container. Formatting, the full workspace suite, Clippy, archive/license checks, all 8 benchmark tests, ASan/UBSan, sample execution, and fresh offline CLI install/check/run passed on both with Rust/Cargo 1.100.1 and Clang 22.1.8. The x86_64 container ran under emulation on an ARM64 host. The user additionally reports all Fedora checks passing on native Fedora Linux 45 Workstation Edition x86_64; the tested commit and detailed tool versions were not provided. This evidence does not resolve incomplete temporary-expression cleanup.

The `releases_caught_error_when_catch_body_propagates_another_error` regression verifies cleanup of the inner catch's dynamic error descriptor when a second conversion error propagates to an outer catch. Its allocation probe passes on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker; x86_64 is emulated on ARM64. The complete workspace and Fedora scripts pass with this case. This is one error-scope path, not complete ownership proof.

A second catch regression formats the caught conversion error into a recovery `String` and returns it from the handler. The output remains `recovered: conversion error`, and ASan/UBSan reports no tracked allocations after cleanup on macOS ARM64 and Fedora 44 aarch64 and x86_64 Docker (x86_64 under emulation). The macOS workspace suite passes 262 tests; both Fedora full validation scripts pass. This covers one catch-return route only and does not remove the temporary-expression ownership blocker.

The sanitizer suite also transfers an array from `maybeTextArray(false) ?? makeTexts()` into an outer array literal, then propagates an error from the next element. The allocation registry is empty before process cleanup on macOS ARM64 and Fedora 44 aarch64/x86_64 Docker (x86_64 under emulation). Formatting, all 262 macOS workspace tests, Clippy, and both complete Fedora validation scripts pass. This verifies one coalescing/aggregate error path only; general temporary-expression cleanup remains incomplete.

User-defined error enums can now be declared in `throws` signatures, raised with `throw`, propagated with `try`, and handled in `do/catch`. The catch binding contains the rendered error text; typed catch patterns remain open. The internal error ABI transfers string descriptors through propagation, and typed IR releases dynamic caught descriptors at scope exit or on early exits. Built-in error text is wrapped in the same descriptor form.

The native compilation path supports `ashe check`, `ashe build`, and `ashe run` through the AST, semantic analysis, typed Ashe IR, LLVM text, and `clang`. `build` and `run` default to Clang `-O0 -g` and accept `--release` for `-O2 -g`. Source-level DWARF line entries map functions and statements to Ashe files; variable/type entries are not emitted. The compile unit uses the provisional DWARF user-defined language code `0x8000`, because LLVM 22 rejects the textual `DW_LANG_lo_user` spelling. macOS builds compile and link through stable object basenames and strip their unique staging path from linker debug maps; repeated builds of the same source and output path produce byte-identical executables and dSYM bundle contents with matching UUIDs. The pre-redesign worktree snapshot passed formatting, all 242 workspace tests, Clippy with warnings denied, and `git diff --check` on macOS ARM64 with Rust/Cargo 1.99.1; the same full check set passed on a preceding fixture with CI-pinned Rust/Cargo 1.100.1 installed in an isolated rustup home under /private/tmp. The pre-redesign worktree snapshot passed the full `scripts/test-fedora.sh` workflow in Fedora 44 aarch64 and x86_64 Docker with Rust/Cargo 1.100.1 and Clang 22.1.8; it covers all 242 workspace tests, formatting, Clippy, 8 Python benchmark tests, packaging/license checks, sanitizer coverage, sample execution, and a fresh offline CLI install. The x86_64 container runs under emulation on an ARM64 Docker host. The sanitizer fixture discards dynamic `String`, `Array<String>`, tuple, struct, enum, and optional results in a 16-iteration loop; the allocation probe confirms they are released before process cleanup. Invalid source and truncated UTF-8 files produce a stable `source.invalid_utf8` diagnostic with a byte range and source location for `check`, `build`, and `run`. Linux-only hosted CI run 49594865626 passed the Fedora 44 validation script on commit ab73a45; the separate fuzz run 49594864170 passed both Linux targets. The Fedora 45 native validation and performance evidence are now captured for commit `7e71afc` in the release report. A struct-mutation sample compiled to ELF relocatable objects for x86_64 and aarch64, but those objects were not linked or executed. Dynamic strings use reference-counted immutable descriptors, and static string literals are not freed; string references remain non-atomic. Retain operations abort before signed overflow at `i64::MAX`. Owned dynamic-string operands are released after comparisons and when a later operand throws. String interpolation values evaluate expressions before opening a formatting stream, keeping earlier owned values on the error-cleanup path until later expressions succeed. Caught errors now transfer and release their owned string descriptors through the same drop glue as dynamic strings. `asprintf` buffers are freed by their caller after wrapping. Tuple destructuring extracts discarded fields and releases owned values recursively. The bounded ownership routes and known limitations are summarized in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md); that finite audit is closed for v0.1. Error-route tests cover cleanup of an owned string argument when a later call argument throws, cleanup of an earlier array payload when a later enum payload throws, cleanup of owned enum `case` bindings when a body expression throws, and release of caught user-defined error descriptors; replacement tests cover mutable bindings and struct fields. Typed-IR coverage verifies loop-local drops before `break` and `continue`, and caught error bindings before early control-flow exits. JSON diagnostics use a versioned schema and stable codes. The backend remains an early subset. See `docs/ROADMAP.md` for the proposed, non-binding version sequence.

String interpolation used as a value evaluates embedded expressions left to right before opening its formatting stream. Previously evaluated owned values are included in cleanup if a later interpolation expression throws. Direct interpolation printing continues to emit each component in order. Nested dynamic-string tuple destructuring has an integration test that verifies the borrowed source remains usable afterward.

Array subscript reads inherit the base's ownership: reading through a borrowed base does not retain an element, while moving the result into an owned context performs the retain there. The sanitizer integration test checks that its explicitly tracked allocation list is empty before process cleanup, including appending a borrowed `String` element from one array into another and then replacing the source element while preserving the original value in the destination, replacing an array element with a borrowed element from the same array including exact self-assignment, owned fields extracted from temporary structs and nested temporary tuples, nested array temporary subscripts, owned aggregate extraction, iteration over a temporary dynamic string, successful equality for owned strings, optional strings, and string-containing structs, dynamic String coalescing on both the optional-present and nil-fallback branches, copy-on-write mutation of a shared `Array<String>` followed by a second mutation of its unique detached buffer while preserving the original copy, and cleanup of an earlier dynamic-string array element when a later element throws, cleanup of a left comparison operand when evaluating the right operand throws, recursive cleanup of an owned nested-array base when its index expression throws, and cleanup of an owned `if const` string binding when its body throws. The extended sanitizer fixture, including chained tuple member extraction, passes on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation with Clang 22.1.8; the x86_64 container ran on the ARM64 Docker host.

The latest sanitizer fixture additionally checks temporary `String` iteration when the loop body returns early, breaks, continues, or propagates a caught error; mutation of the source array while iterating its retained snapshot; and cleanup of the first owned `Struct` field when evaluation of a later field throws. These cases pass on macOS ARM64 and Fedora 44 aarch64 Docker, with no tracked allocations remaining before process cleanup. The full `scripts/test-fedora.sh` workflow also passes on Fedora 44 aarch64 Docker with Rust/Cargo 1.100.1 and Clang 22.1.8. These Docker results are separate from the user-reported Fedora Linux 45 Workstation Edition x86_64 run; its tested commit was not recorded.

The sanitizer fixture switches over a borrowed enum with dynamic `String` and `Array<String>` payloads, then formats the original enum after the case bindings leave scope. It also destructures a borrowed nested tuple of dynamic strings, drops its bindings, and formats the original tuple. Both cases pass on macOS ARM64 and verify that the retained source remains usable after payload cleanup.

The latest ownership regression runs `makeTexts().checkedAt(try failIndex())` with an owned temporary array and a throwing index. This exposed duplicate LLVM SSA names in enum drop glue for `Result<String, BoundsError>`; drop glue now includes both case and payload indexes. The sanitizer test passes on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation; both full Fedora scripts pass, with the allocation registry empty before process cleanup.

An additional sanitizer regression passes on macOS ARM64 and Fedora 44 aarch64/x86_64 Docker: a string from `??` is passed as an earlier call argument while a later argument propagates an error. The allocation probe confirms that the coalesced temporary is released. This extends tested cleanup paths but does not prove complete temporary ownership coverage.

The same probe now switches over a borrowed enum with owned string/array payloads, propagates an error inside the case, and uses the original enum afterward. It passes on macOS ARM64 and both Fedora 44 Docker architectures with no live allocations reported.

It also iterates a borrowed `Array<String>`, propagates an error from the loop body, then prints the source array. ASan/UBSan passes on macOS ARM64 and Fedora 44 aarch64/x86_64 Docker, and the allocation probe is empty.

Optional binding coverage includes an owned `Array<String>?` whose binding body propagates an error. The wrapper and nested dynamic strings are released; ASan/UBSan passes on macOS ARM64 and both Fedora 44 Docker architectures with no tracked allocations remaining.

The sanitizer fixture also constructs an owned tuple containing a `String` and `Bag` before a later tuple element throws, and constructs the same owned aggregate as an earlier call argument before the next argument throws. Both error paths pass the allocation-registry check on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation on an ARM64 host.

The same pre-redesign fixture passed the full `bash scripts/test-fedora.sh` workflow in Fedora 44 aarch64 Docker and Fedora 44 x86_64 Docker under emulation on the ARM64 host, both with Rust/Cargo 1.100.1 and Clang 22.1.8. The run covers formatting, 242 workspace tests, Clippy, crate packaging/license verification, the 8-test benchmark harness, the expanded sanitizer fixture, the native sample, and a fresh offline CLI install verified by `--version`, `check`, and `run`. These container results do not establish native Fedora hardware validation.

A further ASan/UBSan case stores a dynamically allocated `String` from optional coalescing in the first `Struct` field, then throws while evaluating the next field. Cleanup passes on macOS ARM64 and Fedora 44 aarch64 Docker, leaving no tracked allocations before process cleanup.

The sanitizer regression also covers a dynamically allocated `String` replacement when an array write fails with an out-of-bounds index and the error is caught. The allocation registry is empty afterward on macOS ARM64, Fedora 44 aarch64 Docker, and Fedora 44 x86_64 Docker under emulation.

Array literal, append-growth, and copy-on-write detach allocations now check payload multiplication and the 16-byte header addition with LLVM unsigned overflow intrinsics. The backend computes array element ABI layouts for its supported 64-bit targets and rejects layouts larger than `i64::MAX` before emitting allocation code, avoiding a wrapped LLVM `getelementptr` stride. Unrepresentable runtime counts and allocation failure follow the existing abort policy.

The isolated [`cargo-fuzz` harness](../fuzz/README.md) has separate lexer and parser targets. A fresh campaign on the current macOS ARM64 worktree with `cargo-fuzz` 0.13.2 and nightly Rust 1.102.0 completed 1,346,253 lexer executions and 1,115,248 parser executions in 30 seconds per target with seed `20261215`, without a crash. The parser count used the expanded local corpus generated in this session, so it is environment-specific rather than a clean-seed baseline. A Fedora 44 aarch64 Docker campaign with the same cargo-fuzz and nightly versions completed 1,298,058 lexer executions and 1,087,484 parser executions, also without a crash. Inputs are mapped from arbitrary bytes to valid UTF-8 for these `&str` APIs; this does not fuzz invalid file decoding. No hosted fuzz workflow is active or has run. Fresh `cargo-audit` 0.23.0 scans of the current `Cargo.lock` and `fuzz/Cargo.lock` pass with no findings against 1,651 RustSec advisories (7 production packages and 14 fuzz dependencies). These scans do not cover the internal C runtime, every FFI behavior, or repository-wide license compatibility.

Tuple destructuring now evaluates every field, including `_` entries. Owned discarded values pass through recursive drop glue so nested arrays, strings, structs, optionals, and enums are released.

The first v0.2 struct slice is implemented provisionally: nominal value types with typed fields, named complete initialization, field mutation through `var` roots, function arguments and returns, recursive `print`/interpolation formatting, and fieldwise equality when every field is comparable. Optional equality also works when the wrapped type is comparable and avoids reading absent payloads. Parser, semantic, CLI diagnostic, and native execution tests cover these slices. Custom initializers, protocol-based equality, and copy semantics for reference-backed fields remain open; see `docs/OPEN_QUESTIONS.md`.

Enums with comparable payload fields also support provisional `==` and `!=`; code generation compares tags first and touches only the active case's payload. Tests cover equal and unequal payloads, different cases, and payload-free cases.

The generic-function slice is implemented provisionally: bare function type parameters are inferred from arguments and monomorphized per distinct concrete type tuple. `T: Equatable` permits equality in generic bodies. Generic constraints can combine protocols with `&`; every constraint is checked against concrete calls, including when forwarded through another constrained generic function. User protocols may require get-only properties, which conforming structs satisfy with exact matching stored fields; constrained generic code can read these properties after monomorphization. Enums may conform only to empty protocols. Parser, semantic negative/positive, diagnostic, and native execution tests cover these slices. Method requirements, setters, computed properties, protocol values, dynamic dispatch, associated types, explicit type arguments, and generic structs remain unimplemented.

## Confirmed project decisions

### Identity and purpose
- The language and ecosystem are provisionally named **Ashe**.
- Ashe-authored source and documentation are dual-licensed under MIT OR Apache-2.0. Third-party materials retain their own licenses; see [`LICENSES.md`](LICENSES.md).
- Ashe is AI-native by design: prioritize human-readable code and predictable semantics while reducing the full cost of AI-assisted development. Follow [`AI_NATIVE_DESIGN.md`](AI_NATIVE_DESIGN.md) when evaluating syntax and tooling proposals; these principles do not imply unimplemented features.
- Syntax draws on Ruby's expressiveness and readability, Swift's clarity and ergonomics, and Rust's safety and performance. These are influences, not compatibility guarantees.
- CLI command: `ashe`.
- Proposed source extension: `.ashe`.
- Ashe is intended as a general-purpose language, not only a mobile shared-logic language.
- Primary additional strategic use case: shared business logic for iOS (Swift) and Android (Kotlin).
- The name is not legally or commercially cleared yet.

### Compiler and backend
- Compiler implementation language: Rust Edition 2024.
- Cargo workspace architecture.
- Own frontend: lexer, parser, AST, semantic analysis/type checker.
- Own intermediate representation is planned to keep language semantics independent from LLVM.
- LLVM is the intended optimization/code-generation backend.
- Hybrid compilation model: incremental builds during development and stronger optimization for production.
- LLVM does not itself provide Swift/Kotlin bindings; ABI, wrappers, and adapters will be needed.

### Syntax and core language
- `fn` declares functions.
- `const` declares a non-reassignable binding.
- `var` declares a reassignable binding.
- Static, strong typing with type inference when possible.
- Types do not change after declaration.
- No semicolons required.
- Blocks use `{}`.
- Function return arrow: `->`.
- `return` is used in ordinary multi-statement functions.
- Single-expression functions may use `=` and infer the result type.
- Expression-bodied functions with `= expression` infer their return type, including through forward calls and generic functions. Returning functions with block bodies continue to require an explicit `-> Type`.
- Throwing functions declare one error type with `throws`; callers use `try` to propagate errors or handle them in `do/catch`. Multiple failure cases are grouped in an error enum. User-defined enum errors can be raised with `throw` and are checked against the function's declared error type.
- `print()` is the standard console output function; it renders Booleans as `true` or `false` both directly and in string interpolation.
- v0.1 uses only `fn main()` as its entry-point form, with no parameters and no return value; `@main` is out of scope.
- Numeric type family includes `Int`, `UInt`, fixed-width signed/unsigned integers, `Float32`, and `Float64`; `Float` is intended as an alias of `Float64`.
- `Int` and `UInt` are pointer-sized for the compilation target.
- Integer arithmetic is trap-on-overflow by default for ordinary runtime `+`, `-`, `*`, unary `-`, and `/`, in both debug and release. LLVM overflow intrinsics feed `llvm.trap`; constant invalid expressions remain source-located compile-time diagnostics. Integer division truncates toward zero; zero division and `Int.min / -1` trap. `try` cannot turn ordinary arithmetic into a recoverable error; checked methods return `Result`.
- Confirmed checked APIs are `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`; results use `Result<T, E>` with `success`/`failure`. Wrapping and saturating variants cover addition, subtraction, and multiplication. Checked division distinguishes division by zero from quotient overflow. Ordinary array reads/writes trap; `checkedAt(index)` returns `Result<Element, BoundsError>`. These paths are implemented for `Int` and `Array<T>`. `throws`/`try` are for recoverable explicit errors such as conversions and user-defined errors, not ordinary arithmetic or indexing. `Float64` division follows IEEE 754.
- Integer literals infer `Int`, fractional literals infer `Float64`, and implicit numeric conversions are not allowed. Explicit conversions use the destination type as a constructor, such as `Float64(value)`.
- Converting `Float64` to `Int` with `Int(value)` raises `ConversionError` if the value is fractional or out of range.
- Explicit `Float64(value)` conversion from an integer uses IEEE 754 round-to-nearest, ties-to-even.
- Primitive types include `Bool`, `Char`, and `String`.
- `Char` represents one Unicode scalar value, not a grapheme cluster.
- Character literals use single quotes and contain exactly one Unicode scalar after escape processing, e.g. `'A'` or `'\n'`. Supported escapes are `\n`, `\r`, `\t`, `\\`, and `\'`; character interpolation is not supported.
- Multiline strings use triple quotes (`"""..."""`); ordinary double-quoted strings are single-line. Interpolation uses `\(expression)` and accepts any v0.1 expression, but interpolated strings cannot be nested. Recognized escapes are `\n`, `\r`, `\t`, `\\`, and `\"`; unknown escapes are rejected.
- Strings use UTF-8 storage with an explicit byte length in the native backend, preserve U+0000, do not support integer subscripting, and iterate by Unicode scalar `Char` values. Equality compares the exact Unicode scalar sequence without automatic normalization.
- Collections selected: `Array<T>`, `Set<T>`, and `Dictionary<K, V>` are intended as value types; `var` permits mutation and `const` does not. Array copies provisionally use value semantics with copy-on-write as an internal optimization. The native array backend supports `values[index] = replacement` and `values.append(value)` through mutable local roots; reads and writes trap on invalid bounds, and `checkedAt` provides recoverable reads. Shared buffers detach on write; the hidden allocation header stores capacity, and append grows geometrically. Nested array elements are retained while cloning shared storage and transferred while moving unique storage. Typed IR emits explicit retains and drops at copy boundaries and normal lexical exits; recoverable `try` operations carry cleanup lists for active local owners. LLVM recursively retains/releases arrays nested in tuples, structs, optionals, and enum payloads, evaluates return values before dropping locals, cleans locals and active owned call arguments before error propagation/catch transfer, releases replaced bindings or aggregate members after evaluating the replacement, drops owned values discarded as expression statements or pattern entries, releases owned arrays after `.count`, printing, or interpolation, transfers array-backed fields/elements before releasing owned structs, tuples, or subscript bases, and releases owned array-containing arguments after calls. While building arrays, tuples, structs, and enum cases, it cleans earlier owned children if a later child throws; arrays evaluate all children before allocating their final buffer. It also cleans owned optional values on `??`/`otherwise` and `if const` branches, releases owned enum temporaries on wildcard switch branches, and keeps owned subscript bases alive while evaluating a possibly throwing index. The finite supported routes are documented in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md); process allocation tracking is test-only instrumentation. `Set` and `Dictionary` copy behavior is open.
- Tuples are positional value types with structural type identity, at least two elements, and zero-based access. Provisional member mutation follows the mutable root binding rule; whole-tuple rebinding follows the same `var`/`const` rule. Nested tuple destructuring is implemented provisionally with exact shape and arity; labels and broader pattern matching remain open.
- v0.1 optionals include `T?`, `nil`, `??` or `otherwise` for nil coalescing, and `if const name = value { ... }` with an optional `else` branch. Both coalescing spellings are lazy, right-associative aliases. A value of type `T` can be safely lifted to `T?` where an optional is expected; this does not permit implicit numeric conversion. The bound name is visible only in the true branch; optional chaining is deferred.
- Intended control flow includes `if`, `else`, `for`, `while`, `do while`, and `switch`; the compiler implements `if`/`else`, `while`, provisional `do while`, integer range loops, and provisional `for-in` iteration over `Array<T>` and `String` (as Unicode scalar `Char` values); iteration over other collection types remains deferred. Unlabeled `break` and `continue` are provisionally supported for the innermost loop.
- Conditions require `Bool`; there is no implicit truthiness.
- Boolean logic uses `!`, `&&`, `||`, and the reserved word alias `or` for logical OR; binary logical operators short-circuit. The separate reserved word `otherwise` aliases nil coalescing alongside `??`.
- Integer ranges use `a..<b` for a half-open range and `a...b` for an inclusive range; both endpoints are `Int`. Strided ranges are deferred.
- Nominal enums support payload-free cases and positional associated values such as `case success(String)` and `Result.success("ok")`. Exhaustive switches bind associated values immutably with `case .success(value) { ... }`; `_` may discard an individual payload and a provisional final `case _` covers remaining enum cases. `print` and interpolation recursively render payloads as `caseName(value, ...)`; payload-free cases render by name. Duplicate, unknown, missing, arity, and payload-type errors are diagnosed. There is no `default`, fallthrough, or nested enum-case, literal, or range pattern. Inline recursive layouts across structs and enums are rejected; arrays break inline layout cycles, but enum values containing heap-backed arrays can be returned. The LLVM product aggregate reserves storage for every case and may use more space than a compact union; its layout is internal and not a stable ABI. Broader payload ownership and general pattern matching remain open.
- Closures should combine Swift-like syntax with Rust/Mojo-inspired safe capture and ownership semantics.
- `extension` is part of the intended language.
- Imports use a custom module system, e.g. `import Networking.Client` and `import Foundation`.
- Import aliases are desired, e.g. `import Rust.Tokio as Tokio`.
- Visibility defaults to private. Supported visibility levels: `private`, `package`, `public`.
- A package may contain multiple independent modules and submodules.
- Project manifest should itself use Ashe syntax, not TOML/YAML/JSON.
- Dependency declaration style selected:
  `package "tokio" from Rust version "1.0"`
- Version syntax should support compatible/range-style declarations and exact declarations such as `version exact "1.0.5"`. Exact range semantics remain open.
- Lockfile name proposed: `Package.lock`.

### Types, protocols, generics
- `struct` is the preferred value type and composition is preferred over inheritance.
- Classes are limited to identity/reference semantics and mutable state; class inheritance is not desired.
- Protocols are preferred over traits, inspired by Swift.
- Protocol composition, default implementations, and protocol extensions are desired. Generic constraint composition uses provisional `&` syntax; get-only property requirements and explicit conformance are implemented for statically checked, monomorphized calls. Method requirements, setters, computed properties, and runtime dispatch are not.
- Generic implementation strategy: monomorphization for performance.
- Generic constraints use protocols, e.g. `fn process<T: Copyable>(value: T)`.
- Function type parameters are inferred from arguments and monomorphized; `Equatable` and `&`-composed empty user-declared marker constraints are implemented provisionally. Protocol requirements, explicit generic arguments, and generic structs remain open.
- `Copyable` and `Cloneable` were discussed as possible protocols; exact standard protocol definitions remain open.

### Ownership and borrowing
The user supplied and approved the following model:
- Each value has one owner.
- Moving/transferring ownership does not copy.
- Borrowing gives temporary access.
- The compiler checks reference safety and lifetimes.
- No garbage collector.
- Destruction is deterministic when the owning lifetime ends.
- `borrow T`: immutable borrow.
- `borrow mutable T`: exclusive mutable borrow.
- `own T`: ownership transfer.
- `copy T`: independent copy, if the type supports copying.
- Ordinary function parameters `param: T` mean immutable borrow by default.
- `param: borrow T` is the explicit equivalent.
- `param: borrow mutable T` is mutable borrowing.
- `param: own T` transfers ownership.
- `param: copy T` receives a copy.
- Avoid `&` and `&mut` syntax for borrowing.
- Lifetimes should be inferred where possible; explicit lifetime syntax only when necessary.
- `copy` requires the type to support copying; do not assume deep copy.
- Universal copy-on-write behavior has not been decided.

### Concurrency
The approved first v0.4 slice uses `async fn`, `await`, `taskgroup`/`task`, `concurrent`, and `async const`. Async calls do not spawn; `await` suspends without blocking the thread and is valid inside `async fn` or `taskgroup`/`concurrent`, including a group entered from synchronous `main`. LLVM emits cold frames and supports await. The bounded executable group slice starts direct `async const` children and `task` blocks with captures when declared, then joins them at normal exit; both use the same executor, and `concurrent` shares the same implementation. It supports linear groups and CPU-only async call trees, with no external wakeup source. A `return`, `throw`, `break`, or `continue` leaving a group requests cancellation on pending children, resumes them until their next `await` observes cancellation, and waits for their cleanup before leaving. Cancellation recursively reaches the Future currently awaited; synchronous code is not preempted. A `break`/`continue` targeting an inner loop keeps the group active and joins children normally. These exits are covered under ASan/UBSan but do not implement cancellation handlers or external cancellation. Typed implicit join is implemented for direct `async const` children and `task` blocks in the supported linear group subset: unmatched escaping errors must be caught locally or match the enclosing `throws E`; the join selects the earliest-created unhandled failure already produced, cancels and joins remaining children, and cleans their frames before propagation. A failure handled by `try await` is marked consumed and is not propagated again by join. Task blocks infer one escaping error type; a task with distinct escaping error types is rejected. Child declarations inside branches or loops remain unsupported. Immutable `Copyable` captures are copied; non-`Copyable` captures move only when flow analysis confirms the source is available, and later uses are rejected. Mutable captures remain rejected. A Future handle is non-`Copyable`; repeated awaits are permitted only when both its result and declared error (if any) are `Copyable`; otherwise the Future is consumed once. Unsafe borrows and shared mutable captures across tasks are rejected. Until async lifetime analysis exists, async functions reject borrowed parameters; use `own` or a valid `copy` parameter. Actors, `parallel for`, `parallel {}`, `parallelMap`, `parallel(workers: N)`, timeouts, and bounded channels remain later slices. The typed IR boundary is backend-independent. The taskgroup scheduler uses a minimal internal Future operation boundary (`is_complete`, `poll_once`, `resume`, `destroy`) over the unchanged `ptr` handle; an internal LLVM adapter maps it to `llvm.coro.*` with direct, always-inline calls. There is no external scheduler provider API or stable runtime ABI. See [`V0.4_RUNTIME_DESIGN.md`](V0.4_RUNTIME_DESIGN.md).

The v0.4 bounded slice passes macOS ARM64 validation, Fedora 45 aarch64 and x86_64 container scripts, tokenizer comparison for available reference toolchains, and distribution checks. Its technical stage is **NO-GO pending integration and main-only CI/fuzz workflows**; no supported-slice defect is known. See [`releases/v0.4.0-report.md`](releases/v0.4.0-report.md).

### Packages and CLI
Desired CLI commands include:
- `ashe init`
- `ashe add`
- `ashe remove`
- `ashe update`
- `ashe build`
- `ashe test`
- `ashe run`
- `ashe publish`

## Proposals, not finalized
- LLVM/Clang 22.1.8 is verified on macOS ARM64 and Fedora 44 x86_64 CI and Docker emulation. GitHub Actions run 49571489776 tested commit `4f26874`: Fedora passed, while the macOS sanitizer test failed because that runner does not support AddressSanitizer's `detect_leaks` option. The macOS sanitizer portability fix passes locally. The later Linux-only run 49594865626 passed the Fedora 44 validation script on commit ab73a45; no macOS runner is configured. The user reports all checks passing on native Fedora Linux 45 Workstation Edition x86_64; the tested commit was not identified.
- Final LLVM integration/link strategy; the prototype emits textual LLVM IR and calls `clang`, with no Rust LLVM binding dependency.
- Final crate boundaries and LLVM integration strategy.
- Exact v0.1 feature list and implementation order.
- Exact syntax for closure capture modifiers.
- Exact syntax and behavior of `extension`.
- Final comparison operand rules and how equality interacts with protocols and user-defined operators.
- Conversion range/failure rules for fixed-width integers and floating-point special values.
- Grapheme-cluster operations for strings.
- Whether WASM is a future target.
- Exact class reference management and cycle strategy.
- Catch patterns and exact placement of `throws` in function signatures.

## Current development and CI environments
### macOS
- Apple Silicon (ARM64).
- Rust 1.99.1.
- Cargo 1.99.1.
- LLVM 22.1.8.
- Clang 22.1.8.
- LLVM target observed: `arm64-apple-darwin27.0.0`.
- Homebrew LLVM path observed under `/opt/homebrew/Cellar/llvm@22/22.1.8/bin`.
- Git 2.54.0 (Apple Git).
- VS Code and IntelliJ IDEA Ultimate available; Codex will be used as the primary coding agent.
- `llvm-config` and `clang` work in the terminal.

### Fedora
- Fedora 44 x86_64 container in GitHub Actions.
- Rust 1.100.1, Cargo 1.100.1, Clang/LLVM 22.1.8, Git 2.56.1.
- Native workspace format, test, Clippy, build, and run checks passed in CI at the recorded x86_64 baseline. The `bash scripts/test-fedora.sh` workflow passes in Fedora 44 aarch64 Docker and x86_64 Docker under emulation with Rust/Cargo 1.100.1 and Clang 22.1.8; it includes formatting, Clippy, benchmark harness tests, packaging/license checks, sanitizer coverage, sample execution, and fresh offline CLI installation. Both containers ran on an ARM64 Docker host; x86_64 used emulation. Earlier checks with Rust/Cargo 1.100.0 are historical evidence. Hosted run 49571489776 passed the Fedora job on commit `4f26874`; the separate Fedora 45 native closure evidence is recorded in [`releases/v0.1.0-report.md`](releases/v0.1.0-report.md).

## Stage transition
v0.1 validation is closed and tag `v0.1.0` points to commit `c3d647e`; its notes are in [`releases/v0.1.0-notes.md`](releases/v0.1.0-notes.md). CI and frontend fuzzing passed on `main` at that commit. v0.2 technical validation is now GO on `main` commit `91f581a`: its finite checklist, deterministic acceptance sample, local gates, distribution checks, matched performance investigation, Fedora CI, and lexer/parser fuzzing passed. The v0.2 report records scope limitations; in particular, native Fedora 45 performance is not claimed, and v0.3 borrowing/lifetime guarantees remain future work. The Cargo package metadata still says `0.1.0`; preparing exact v0.2 release artifacts/checksums and tagging remain separate, explicitly authorized publication steps. Before publishing a future release, verify notices and SHA-256 checksums against the exact release files.
