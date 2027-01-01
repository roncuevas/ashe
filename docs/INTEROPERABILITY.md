# Interoperability and bindings

## Goals and scope

Ashe's approved v0.6 direction makes **C and bidirectional Ashe ↔ Rust interoperability** its primary objectives. C++ and mobile integrations through Swift/XCFramework and Kotlin/JNI remain goals for later, separately validated slices. The v0.6 checklist defines the minimum release scope; this document records architecture, not a promise to support every foreign API.

LLVM is a code-generation backend, not an ABI contract. Ashe and Rust must meet through an explicit, tested C ABI with wrappers on each side. Do not expose Rust's native ABI or assume that compiling both languages through LLVM makes their layouts compatible. The v0.6 ABI is experimental and limited to the signatures tested; it does not establish v1.0 stability.

## Minimum boundary contract

Before the first foreign call, document and test:

- Symbol naming, visibility, calling convention, target, data layout, size, and alignment for each supported type.
- Ownership per argument and return: borrowed for a stated duration, transferred, or retained by its originating side. A value is released only by the allocator/API that created it unless a compatible release function is explicitly part of the contract.
- Pointer validity, nullability, length, alignment, encoding, and mutation rules. Strings and buffers use explicit pointer-plus-length representations; opaque handles are preferred for resources with internal state.
- Error representation and conversion. Foreign errors map through explicit status/result adapters; no implicit universal error conversion is introduced.
- Panic and exception limits. Rust panics and C++ exceptions must not unwind across the C boundary; wrappers must catch/translate where supported or document termination behavior. Do not claim that every Rust panic can be recovered.
- Threading and reentrancy assumptions for each exported function.

The integrated boundary supports explicitly approved scalar types, the tested opaque-handle example, and v0.8-A's synchronous String bridge in both directions through the generated `.asheffi` hook and CLI. The CLI test imports a generated Ashe module, links a real Rust `cdylib`, and exercises success, empty/Unicode strings, typed status errors, panic containment, malformed output UTF-8/length, and exact release counts. A two-module regression confirms error mapping resolves the exact qualified `throws_type`; duplicate short function targets fail as ambiguous. Deterministic allocation injection proves cleanup at both Ashe allocation failures, and ASan/UBSan reports no leaks or double frees on those paths. Generated Ashe LLVM and a separate ASan/UBSan C consumer exercise the respective adapter sides; the Rust `cdylib` itself is not sanitizer-instrumented. Fedora 44 validation passes in AArch64 and emulated x86_64 containers; hosted Fedora CI, all three fuzz jobs, and GitGuardian pass on the final PR head. The 30-round in-process macOS ARM64 benchmark is recorded at `benchmarks/results/rust-string-adapter-macos-arm64-2026-12-18.json` and includes call latency, fixture-scoped allocation counts, and peak RSS. It does not expose Rust `String`, `Vec`, `Result`, `Option`, traits, references, closures, generics, or compiler-private layouts. The bridge transports length-delimited UTF-8 and never passes native Rust or Ashe layouts across the ABI. This GO closes v0.8-A only; v0.8-B/C and the overall v0.8 release remain unapproved.

## v0.6 stages

1. **C ABI foundation:** specify the minimum rules above, export and import a scalar function, and test C↔Ashe in both directions.
2. **Rust wrappers:** build one small Rust `cdylib` with `extern "C"` and call it from Ashe; build one Ashe library and call it from a Rust 2024 consumer. Use real linked executables/tests, not code-generation-only checks. Keep the Rust native ABI out of the boundary. Translate Rust `Result` values to fixed-width scalar status codes in the adapter, and map those codes back to Rust `Result` in the consumer; this does not define a universal Ashe error code. Catch an unwinding Rust panic inside the Rust wrapper with `catch_unwind` before returning a status. `panic=abort` remains fatal and cannot be recovered.
3. **Managed values:** add at most a bounded buffer/string or opaque-handle example after ownership and error rules are approved. Test success, invalid inputs, error conversion, single release, and cleanup under ASan/UBSan where available.

## v0.7 first slice: Swift consuming an Ashe C module

The approved first v0.7 adapter is a native macOS ARM64 Swift executable importing a Clang module generated from Ashe's validated typed IR. `ashe build --library --emit-c-module <directory>` emits `<basename>.h` and `module.modulemap`; the output directory basename is the module identifier. The generated declarations must match the explicit `@export(abi: "C", ...)` allowlist and are sorted deterministically. The initial mappings are `Int` to `int64_t`, `Float64` to `double`, and `Void` to `void`. Unsupported signatures, invalid identifiers, duplicate symbols, and conflicting output paths fail before replacing user files. This remains an experimental C ABI, not a stable Swift ABI.

The gate requires compiling, linking, and running a real Swift consumer against the Ashe shared library, plus positive/negative CLI tests and the existing Fedora C ABI and hosted fuzz checks. This slice excludes Swift callbacks into Ashe, strings, pointers, managed ownership, XCFramework, iOS, Kotlin, and C++. Later Swift interop needs separate gates for those contracts rather than inferring them from C module import.

## v0.8 planning: UTF-8 bridge and Rust sidecar

The approved v0.8 plan has three separately gated slices: A (synchronous UTF-8/String boundary, integrated and technically closed through PR #19), B (bounded Cargo-generated `serde_json` adapter, integrated and technically closed through PR #22 at `f93778c`), and C (Rust API-discovery feasibility, design proposal only). Slice B's recipe, generated files, Cargo flow, and limitations are in [`V0.8_B_GENERATOR.md`](V0.8_B_GENERATOR.md) and [`releases/v0.8.0-B-report.md`](releases/v0.8.0-B-report.md). The v0.8-A contract in [`V0.8_A_DATA_BOUNDARY.md`](V0.8_A_DATA_BOUNDARY.md) preserves its fixed-width pointer/length ABI, call-scoped input borrowing, producer-owned output release, `release(NULL, 0)` no-op, and adapter-defined error statuses. This does not change existing scalar ABI signatures or imply new public raw-pointer syntax.

The approved wire ABI uses `const uint8_t *` plus fixed-width `uint64_t` length for borrowed input, status plus output pointer/length for returned data, and a release function owned by the allocator side. Inputs are call-scoped and cannot be retained; returned bytes are copied into the receiving runtime's storage and freed by the producing side. String boundaries validate UTF-8; arbitrary bytes do not. Generated wrappers map statuses into explicit adapter-specific typed errors. The current Ashe string descriptor and Rust `String`/`Vec` remain private. A Rust producer transfers owned buffers as `Box<[u8]>` (typically after `Vec::into_boxed_slice`) so the exact slice length is sufficient to reconstruct and deallocate the allocation; capacity is never guessed from length. Output-slot pointers must be valid, aligned, writable, live for the call, and pairwise disjoint from each other and the input byte region. Only null output slots are recoverable invalid-argument inputs; invalid addresses and overlap are caller precondition violations. Direct raw foreign calls remain unsafe.

The `serde_json` prototype demonstrates a real Ashe-to-generated-adapter call, generated glue separate from upstream source, pinned JSON semantics, typed parse errors, and bounded memory/ownership checks. It uses only one recipe, a synchronous String ABI, and a Rust `cdylib` whose internals are not ASan/UBSan-instrumented; this does not imply support for arbitrary crates. The v0.8-C research proposal is [`V0.8_C_RUST_API_DISCOVERY.md`](V0.8_C_RUST_API_DISCOVERY.md); it does not authorize implementation. Tokio/Reqwest/Axum, Swift/Kotlin expansion, and AI Semantic/Compact/Context tooling remain outside v0.8; see the [v0.8 checklist](releases/v0.8.0-checklist.md).

### Stage A contract: scalar C ABI

The approved initial spelling is:

```ashe
foreign "C" from "mathfixture" {
    fn fixture_add(left: Int, right: Int) -> Int
    fn fixture_notify(value: Int)
}

@export(abi: "C", name: "ashe_add")
fn add(left: Int, right: Int) -> Int {
    return left + right
}

fn main() {
    const result = unsafe { fixture_add(20, 22) }
    unsafe { fixture_notify(result) }
}
```

The example is normative for the implemented Stage A direction; the following rules define its current limits.

- A top-level `foreign "C" from "library" { ... }` block contains function declarations only. A foreign function is private to its source module (the default visibility; `public foreign` is rejected). Another module reaches it only through a `public` wrapper. Its C symbol is its declared name. Imported functions have no body, and each declared function name resolves to that exact C symbol. The library value is a logical library name, not a path or linker flag; the CLI passes it to Clang as a separate `-l<name>` argument, never through a shell. Clang resolves that name through its configured library search paths; Stage A adds no search-path flags. Missing libraries and symbols are link errors with the source declaration identified.
- Imported function calls require an explicit `unsafe { ... }` block. For Stage A this is an expression block: it evaluates its statements in order and yields its final expression value; an empty block has type `Unit`. It marks only the FFI trust boundary; it does not disable type checking, ownership, borrowing, cleanup, or other safety checks. It does not change existing `borrow`, `own`, or `copy` rules. A value that holds a future cannot be copied, so it moves out of the block that yields it; see [`CONCURRENCY.md`](CONCURRENCY.md). Later pointer operations may add unsafe obligations but require a separate design.
- `@export(abi: "C", name: "...")` applies to a top-level synchronous function with a body. The external symbol is exactly the supplied portable C identifier and is not Ashe-mangled. It must begin with an ASCII letter, continue with ASCII letters, digits, or `_`, and must not be a C keyword through C23. Identifiers beginning with `_` are rejected because the C standard reserves that external namespace at file scope. Duplicate export names are rejected during semantic analysis. `public` visibility alone does not export a linker symbol; `@export` is the explicit export request and is independent of module visibility.
- Stage A accepts `Int` and `Float64` parameters and results. Omit a function's return annotation to declare a no-result function; the C ABI type is then `void`. Parameters and scalar results are passed by value. On the supported 64-bit macOS ARM64 and Fedora/Linux targets, `Int` maps to C `int64_t` and `Float64` to C `double`. Reject any target where these width/alignment assumptions do not hold. Do not map C `long` by name; test against fixed-width C types. `Bool`, `Char`, strings, pointers, structs, enums, optionals, arrays, closures, variadics, generics, `async`, and `throws` are unsupported in this slice. A scalar status code remains an ordinary scalar; `Result`/`throws` never cross the ABI.
- `@repr(C)` is retained for a later record slice. It will be valid only on explicitly supported struct declarations whose fields all have defined C ABI layouts for the selected target. It does not apply to ordinary Ashe layout implicitly and does not make strings, references, or ownership-managed fields ABI-safe. Stage A rejects FFI signatures requiring records.

### Shared-library build behavior

`ashe build <source> --library [-o <path>]` builds a host shared library: `.dylib` via Clang's macOS dynamic-library mode and `.so` via Linux shared-library mode. It does not require or synthesize a process entry point and does not emit a C `main`; an Ashe function named `main`, if present, is just an ordinary internal function unless separately exported. The output contains the runtime support needed by the compiled Ashe functions, with compiler helpers kept internal/hidden; only `@export` names form the public C surface. Stage A has no global initialization or constructor hook. Linking uses the normal system C runtime plus explicitly declared `foreign` libraries; no separate runtime installation is required. Static archives and cross-compilation are deferred.

No C/C++ exception, Rust panic, or Ashe `throws` error may unwind across a C ABI call. A C caller must not use `longjmp` to leave an active Ashe call; this is unsupported caller behavior, not a condition the compiler can generally enforce. Stage A verifies that generated Ashe paths contain no language-level unwind mechanism. Rust panic and C++ exception containment belong to the later wrapper stages. Ashe traps (including arithmetic overflow and invalid array access in a called body) remain fatal process-level traps; they do not become C status results and are not recoverable across the ABI. Platform-specific signal/exit details are recorded rather than normalized.

Every completed stage requires positive and negative tests, symbol and layout checks, error behavior, and macOS ARM64 and Fedora/Linux validation for the declared target triples. Stage A tests `unsafe` result/empty-block behavior and rejects imported calls outside `unsafe`; it also proves that `unsafe` preserves ordinary type, ownership, and cleanup checks. ABI tests assert C widths and alignment, round-trip negative and extreme `Int` values, and check representative `Float64` values. Symbol-table tests require annotated exports and exclude unannotated functions and runtime helpers. A child-process test confirms that a trap in an exported function terminates the host process. Record compiler/linker versions and distinguish native hardware from containers or emulation. Measure boundary-call overhead against a native call as a baseline; do not promise zero overhead.

Stage B's fixture uses direct `rustc --edition=2024` commands instead of Cargo because it has no dependencies or package-resolution behavior to test. The Rust consumer and `cdylib` both compile-time assert the size and alignment of `i64`/`f64`; the test executes scalar calls in both directions, maps status codes to/from Rust `Result`, and verifies that a caught panic returns normally without unwinding through the C ABI. The numeric codes in the fixture are test conventions only, not reserved language-level errors.

### Stage C contract: opaque Rust-owned buffer handle

The first managed-value example deliberately keeps pointers and Rust layouts out of Ashe. A Rust `cdylib` creates a UTF-8 byte buffer and returns a positive `Int`/`int64_t` token. `length`, `byte`, and `release` are explicit scalar C ABI functions. The token is opaque by contract: callers do not do arithmetic on it, dereference it, deallocate the token or buffer directly, or pass it to another library. They release it only by calling the creating library's matching `release` function. `Int` is copyable, so this is a low-level `unsafe` protocol rather than type-enforced ownership; Ashe does not prevent forged tokens, aliases, or a forgotten release. The Rust registry checks every operation, monotonically increasing handles are not reused, and a released handle returns an error status even after later resources are created. This avoids stale-handle ABA without introducing a new Ashe type or pointer syntax.

The creating Rust library owns the `Vec<u8>` and its allocator. The buffer remains valid between successful creation and its single successful `release`; individual byte reads return copied scalar values and do not retain the buffer. The contents are UTF-8 bytes, the reported length is in bytes, and embedded NUL is allowed. Negative or out-of-range byte indexes and invalid, released, or unknown handles return the fixture's documented failure status. Lock poisoning and handle exhaustion have separate fixture statuses. These status values are local to the wrapper example, not language-wide error codes. Out of memory remains fatal under Rust's default allocator behavior.

No pointer crosses this opaque-handle boundary, so pointer nullability and alignment checks are not applicable. The Rust functions serialize registry access with a standard-library mutex. An Ashe consumer validates UTF-8 byte reads, invalid indexes, invalid handles, release, double release, and stale aliases. A C consumer repeats create/read/release and failure checks under Clang ASan/UBSan. The Rust `cdylib` is built with the pinned stable toolchain rather than sanitizer instrumentation; sanitizer evidence covers the C boundary caller and intercepted allocator behavior, not every Rust memory access.

## Automatic import objective and feasibility

The long-term user-facing goal is to import and use compatible APIs from existing Rust, C, C++, Swift, and Kotlin libraries without editing those dependencies or asking users to write routine wrappers. Ashe should generate separate adapters and bindings for the APIs it can describe safely. This is an architectural objective, **not yet a release requirement or a promise that arbitrary APIs can be imported**. Unsupported APIs must produce a diagnostic naming the blocker and the metadata or external adapter needed.

The current v0.6 scope remains the explicit, tested C ABI and bidirectional Ashe ↔ Rust wrapper slice in [`releases/v0.6.0-checklist.md`](releases/v0.6.0-checklist.md). Automatic import is later work gated by feasibility prototypes and must not expand that checklist.

| Ecosystem and artifact | Feasible automatic path | Hard limits to preserve |
| --- | --- | --- |
| C headers/source | Use Clang's parser and compilation database to read declarations and generate Ashe bindings or C shims for a bounded, ABI-compatible subset. | Correct include paths, defines, target flags, and compiler options are essential. C signatures do not reliably state ownership, nullability, error behavior, or string encoding; ambiguous pointer APIs cannot become safe automatically. |
| Rust source crate | Cargo can resolve/build the original crate and a separate generated adapter crate can call its public API, then expose a C ABI to Ashe. This is plausible for a subset with inspectable signatures and supported concrete types. | Cargo metadata describes packages and targets, not a stable schema of every API signature. Rust's native ABI and compiler metadata are not a general stable FFI. `rustdoc` JSON/API introspection is not currently a stable universal binding contract; macros, cfgs, generics, traits, lifetimes, async and build scripts make whole-crate import difficult. `cbindgen` emits headers for APIs designed to be C-compatible; it does not wrap arbitrary crate APIs. |
| Rust prebuilt binary | Consume an explicitly published C ABI artifact with matching header or machine-readable ABI metadata, target, and link requirements. | `.rlib` and Rust compiler metadata are for Rust toolchain consumption, not a stable foreign ABI. A stripped `.a`/`.so` alone does not reveal Rust types, ownership, errors, or source API. No metadata means no automatic safe binding. |
| C++ source/binary | Use Clang AST information and exact compile flags to generate wrappers for selected declarations; require matching toolchain/ABI metadata for binaries. | Templates, overloads, standard-library types, exceptions, compiler and runtime ABI differences prevent a universal mapping. `extern "C"` wrappers are necessary for a stable narrow boundary but do not make arbitrary C++ class layouts portable. |
| Swift source/module/binary | Use the Swift compiler and module interface where available to generate a supported C-facing shim and Ashe bindings. | Module/toolchain compatibility, resilience, generic and ownership semantics, concurrency, and platform runtime requirements constrain what can be represented. A Swift module is not automatically a C ABI. |
| Kotlin source/JVM/Native artifact | Use the official Kotlin/Gradle toolchain. For Kotlin/JVM, a generated adapter requires a JVM and JNI; for Kotlin/Native, use supported native exports or C interop metadata. | A JVM JAR is not a native library Ashe can link directly. Kotlin/JVM and Kotlin/Native are distinct targets with different runtimes, representations, and deployment constraints. |

### Generated and external adapters

- Keep generated adapter source and artifacts outside the original dependency, in an isolated build/cache location keyed by dependency identity/content, target, toolchain, features, and importer version. Never patch or rewrite a downloaded/source dependency to add bindings.
- Prefer APIs whose ABI and ownership are explicit. Generate safe Ashe wrappers only when layout, lifetime, nullability, allocator provenance, and error conversion can be established from declarations, compiler metadata, recognized annotations, or a reviewed adapter contract.
- When facts are missing, either expose a clearly marked unsafe low-level declaration (only if that surface is explicitly designed and approved) or refuse safe import with a diagnostic. Never infer ownership from a pointer type alone.
- Permit separately versioned external adapter packages for APIs the automatic importer cannot map. The adapter supplies the missing contract and generated/hand-authored shim while leaving the upstream library unchanged. Its license, trust, target compatibility, and provenance are checked independently.
- Keep Cargo, Clang, Swift, Kotlin, and linker invocations behind the package/build tooling. Reuse their dependency and compilation models rather than implementing substitute language compilers or resolvers. Build scripts and compiler plugins are executable code and require an explicit trust and reproducibility policy before automated imports can invoke them.

### Incremental feasibility path

1. Prototype C-header import from real compilation commands. Measure the compatible declaration subset, diagnostics, and ownership information available without handwritten wrappers.
2. In v0.8, prove one bounded Rust **source** crate sidecar adapter with Cargo (`serde_json`) and evaluate official API-discovery options. Do not promise crate-level import until the support boundary is reproducible across the declared macros/features/targets/toolchains; reject reliance on undocumented compiler internals or unstable schemas without an explicit pinning policy.
3. Define a package artifact contract distinguishing source dependencies from prebuilt native/JVM artifacts, including ABI metadata, target triples, hashes, toolchain/runtime requirements, and link inputs.
4. Add C++, Swift, and Kotlin importers one ecosystem at a time using their official compiler metadata and real consumer tests. Keep each importer optional and diagnose unsupported constructs.
5. Evaluate async/Tokio and broad crate catalogs separately. A Tokio/Reqwest bridge is only a v0.9 candidate; Axum remains unassigned pending a tested async and request/response boundary.

Do not claim an API is automatically imported just because its package resolves or a linker finds a symbol. The importer must understand the API surface, produce a compatible adapter, and preserve the documented safety contract.

### Upstream references to revalidate

- [Cargo package metadata and dependencies](https://doc.rust-lang.org/cargo/reference/metadata.html), [Cargo build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html), and [Rust FFI](https://doc.rust-lang.org/nomicon/ffi.html): package/build integration is available, while any generated Rust facade still needs an API-description strategy and an explicit stable boundary.
- [Rust external blocks](https://doc.rust-lang.org/reference/items/external-blocks.html) and [type layout](https://doc.rust-lang.org/reference/type-layout.html#reprc-structs): `extern "C"` and `repr(C)` cover deliberate C-compatible surfaces, not the arbitrary Rust ABI.
- [Clang LibTooling](https://clang.llvm.org/docs/LibTooling.html): compiler tooling can use a compilation database and exact compile commands when reading C/C++ declarations.
- [Swift imported C functions](https://github.com/swiftlang/swift/blob/main/stdlib/stdlib.docc/using-imported-c-functions-in-swift.md) and [calling Swift from C](https://www.swift.org/documentation/calling-swift-from-c/): C import/export paths are compiler-supported but do not imply arbitrary Swift API layout compatibility.
- [Kotlin/Native dynamic libraries](https://kotlinlang.org/docs/native-dynamic-libraries.html), [Kotlin C interop](https://kotlinlang.org/docs/native-c-interop.html), and [Java/JNI interoperability](https://kotlinlang.org/docs/java-interop.html): Kotlin/JVM and Kotlin/Native use distinct integration paths.
- [C++ language linkage](https://eel.is/c++draft/dcl.link): C linkage controls linkage properties; it does not define ownership, exception conversion, or a universal C++ object ABI.

Recheck official references and toolchain versions when a feasibility prototype is planned; documentation and compiler capabilities evolve independently of this roadmap.

## Later adapters

- **C++:** use a narrow C-compatible boundary or a deliberate C++ adapter; specify exception and ownership behavior.
- **Swift:** build consumer-tested wrappers and XCFramework packaging for named Apple targets. Argument labels can inform wrapper names but do not make the C ABI label-aware.
- **Kotlin:** use JNI adapters and tested Android `.so` targets; handle JVM type erasure and ownership in generated or handwritten wrappers.

Do not make C++, Swift, Kotlin, both mobile platforms, or arbitrary automatic binding generation mandatory for v0.6 or v0.8. The no-manual-wrapper experience is a staged objective for compatible APIs; v0.8's `serde_json` adapter is only a narrow proof. External adapters remain a supported escape hatch. Choose bounded slices and platform gates in the relevant version checklist.

## Syntax and compatibility

The approved direction retains `foreign "C"`, `@export`, and `@repr(C)` as explicit low-level ABI infrastructure. The `foreign` and `@export` grammar and Stage A semantics are specified above and implemented in the active slice. `@repr(C)` record layout, pointer/string operations, and broader FFI forms require separate designs before implementation. Existing source-level `public` visibility and module imports do not imply FFI export or foreign module import. Rust/C++/Swift/Kotlin automatic-import syntax remains future design work. Keep ABI identifiers and layout explicitly separated from source names and internal type representations.

## Related design records

- [`ROADMAP.md`](ROADMAP.md) — stage sequence and deferred proposals.
- [`V0.5_ECOSYSTEM_DESIGN.md`](V0.5_ECOSYSTEM_DESIGN.md) — current package/module contracts and mutable local dependencies.
- [`C_RUNTIME_BOUNDARY.md`](C_RUNTIME_BOUNDARY.md) — internal libc calls, not a public foreign ABI.
- [`releases/v0.6.0-checklist.md`](releases/v0.6.0-checklist.md) — finite acceptance gates for the first interoperability stage.
- [`ENGINEERING_GUIDELINES.md`](ENGINEERING_GUIDELINES.md) §2.7 — boundary safety review principles.
