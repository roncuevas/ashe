# Roadmap

This is a proposed order of work, not a delivery schedule. Keep each milestone small, tested, and supported by a written language rule. The current compiler can build and run an initial native subset on macOS; passing `ashe check` alone does not guarantee the backend supports every accepted construct.

## Current implementation

- Cargo workspace in Rust Edition 2024 with AST, lexer, parser, semantics, CLI, typed IR, and LLVM text-emitter crates.
- Lexer/parser and semantic checker support a tested slice of functions, including inferred single-expression bodies and generic returns, primitive values (including Unicode scalar character literals), optional types and interpolation, control flow, type checking, and the v0.1 `fn main()` entry-point shape.
- `ashe check <file>`, `ashe build <file> [-o output]`, and `ashe run <file>` are implemented. Build emits LLVM IR and calls `clang`; no LLVM binding dependency is used.
- The documented `main`/`print` sample runs natively on macOS, including interpolation, multiline strings, optional binding/coalescing, and UTF-8 output for `Char` values. Constant `Int` overflow is diagnosed at compile time; runtime overflow and invalid `Float64`-to-`Int` conversion are checked and propagate or are caught with typed errors. Interpolated strings work as values and in direct `print` calls.
- Dynamic strings use immutable reference-counted descriptors, retain at owned-value copy boundaries, and release when local owners end; static literals are not freed. Integration coverage exercises aliases, function returns, optional and array nesting, and repeated loop temporaries. The reference count is non-atomic, and cleanup for every temporary expression is not complete.
- Integer division truncates toward zero and uses catchable `DivisionError` for zero divisors and unrepresentable quotients; constant zero division is diagnosed at compile time. `Float64` division uses IEEE 754.
- A provisional `Array<T>` subset is parsed, type-checked, lowered, and run natively: homogeneous and typed empty literals, `.count`, bounds-checked indexing with `BoundsError` propagation/catching, replacement, and `append` through a mutable local root. Shared writes detach storage. Append tracks hidden capacity, grows geometrically, copies and retains nested values when storage is shared, and transfers existing values when growing a unique buffer. Typed IR classifies borrowed/owned expressions and records drops for normal exits, returns, loop control, active local owners on each throwing operation, and old values replaced by bindings or aggregate-member assignment; LLVM recursively retains/releases arrays nested in tuples, structs, optionals, and enum payloads. Return values are evaluated before local drops, owned values discarded as expression statements or `_` pattern entries are released, owned array temporaries are released after `.count` extraction or formatting for `print`/interpolation, owned array-containing call arguments are released after calls and on errors while later arguments are evaluated, and owned struct/tuple/subscript bases are dropped after retaining array-backed fields or elements. Copy-on-write cloning retains nested array-backed elements and drops replaced elements. Array iteration evaluates its source once, retains a snapshot for the loop, and lends immutable elements to the body; loop exits, returns, and propagated errors release the snapshot. Temporary expression ownership remains incomplete for other values consumed within larger expressions, with process tracking as a safety net. Iteration over other collection types remains deferred; see [`MEMORY_MODEL.md`](MEMORY_MODEL.md).
- The first v0.2 tuple slice is implemented: structural positional tuple types, zero-based element access, function arguments and returns, optionals, array elements, formatted printing, provisional member mutation through `var` roots, and nested tuple destructuring.
- Nominal enums with positional associated values, immutable switch bindings, recursive tuple destructuring within tuple payloads, and a provisional final wildcard branch parse, type-check, lower, and run natively. Recursive inline layouts are diagnosed; payload ownership and general pattern matching remain open.
- A provisional first v0.2 struct slice parses, checks, lowers, and runs nominal value types with explicitly typed fields, complete named initialization, field access/mutation through `var` roots, and function arguments/returns. Custom initializers, equality, whole-struct printing, and copy rules for reference-backed fields remain deferred; details are in [`SEMANTICS.md`](SEMANTICS.md).
- A provisional generic-function slice infers unconstrained type parameters from call arguments, transitively expands generic-to-generic calls, and monomorphizes distinct concrete instantiations. Same-type recursion reuses an instance, finite type changes that reach an existing instance are allowed, and recursive structural growth is rejected to prevent unbounded specialization. Protocol constraints, explicit type arguments, and generic structs remain deferred.
- `build` and `run` emit source-level DWARF line metadata for functions and statements. Variable/type debug entries are not emitted; the compile unit uses provisional language code `0x8000` from DWARF's user-defined range because LLVM 22 rejects the textual `DW_LANG_lo_user` name.
- Comparisons `==`, `!=`, `<`, `<=`, `>`, and `>=` are parsed and lowered; native tests cover integer, floating-point, Boolean, character, and string equality plus mutable comparison-driven loops.
- Boolean operators `!`, `&&`, and `||` require `Bool`; `&&` and `||` short-circuit, and `??`/`or` nil coalescing binds below logical OR.
- Functions with declared return values are checked for fallthrough; exhaustive `if`, `if let`, and `do/catch` return paths compile to native code, while loops are not assumed to run.
- Integer `for` range loops support half-open `..<` and inclusive `...` bounds with scoped immutable iteration variables. A provisional array loop supports immutable borrowed elements from a retained snapshot. A provisional do-while loop tests its Bool condition after at least one body execution. Iteration over other collection types remains deferred. Unlabeled `break` and `continue` are implemented provisionally for the innermost loop.
- The current worktree passes formatting, all 186 workspace tests, Clippy with warnings denied, and `git diff --check` on macOS Apple Silicon. A temporary array copy-on-write program also passed native AddressSanitizer and LeakSanitizer with leak detection enabled. Fedora 44 aarch64 in Docker and Fedora 44 x86_64 under Docker emulation pass formatting, all 186 workspace tests, and Clippy with warnings denied on the current string-lifecycle slice. Both used Rust/Cargo 1.100.1 and Clang 22.1.8; hosted CI and native Fedora hardware remain unverified. Earlier deterministic-build and debug-symbol checks passed on macOS and Fedora before this increment. The current struct-mutation sample compiled through `ashe build` and Clang to ELF relocatable objects for `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`; those cross-target objects were not linked or executed on Fedora.

## Proposed release sequence

These version labels are planning only. They do not commit dates, guarantees, or a stable feature set.

### v0.1 — Compiler Foundation
- Complete and specify a small executable subset: entry point, core types, functions, bindings, and diagnostics.
- Define a backend-independent Ashe IR and lower the supported frontend subset into it.
- Generate and run native executables on macOS and Fedora, including the minimal `print` runtime.
- Implement and test half-open and inclusive integer-range `for` loops as the initial iteration form.
- Add end-to-end positive and negative compiler tests and CI for both platforms.

### v0.2 — Core Language
- Grow the useful value model with structs, enums, tuples, collections, and pattern matching.
- Implement the provisional `Array<T>` value-copy direction with owned storage, uniqueness checks before mutation, and deterministic release; keep `Set` and `Dictionary` copy semantics open until their storage is designed.
- The initial struct slice, including field mutation guarded by `var` roots, is implemented provisionally. Extend it with custom initializers and reference-backed copy rules only after those semantics are specified.
- Member mutation, nested tuple destructuring, associated-enum payloads with tuple destructuring, and initial enum wildcard patterns are implemented provisionally. Extend enum ownership, payload printing/equality, and general matching after those rules are specified.
- Provisional do-while, unlabeled `break`, and `continue` extend loop control; the condition runs after the first body pass, and transfers target the innermost loop. Labels remain deferred.
- Extend generic checking with protocol constraints and generic-to-generic instantiation only after their type-resolution rules are specified.
- Finalize property, initializer, subscript, conversion, and operator rules before implementing them.
- Resolve the release placement of optionals and collections: current design decisions include v0.1 optional syntax, while this proposed sequence groups broader support in v0.2.

### v0.3 — Memory Safety
- Specify and implement ownership, borrowing, lifetimes, deterministic destruction, and `Copyable` behavior.
- Decide shared class/reference ownership and cycle handling; do not assume a garbage collector or universal Copy-on-Write.
- Test dangling-reference prevention and safe foreign-memory boundaries.

### v0.4 — Runtime
- Add error propagation and handling, then asynchronous tasks, actors, threads, and parallel execution as independently specified slices.
- Separate the minimal runtime needed by v0.1 executables from this later concurrency/runtime milestone.

### v0.5 — Ecosystem
- Build standard library modules and package resolution around actual language/runtime needs.
- Add `ashe test`, formatter, linter, documentation generation, and package publishing incrementally.
- Treat queues, networking, filesystem, time, processes, and security as library modules, not compiler features.

### v0.6 — Interoperability
- Establish and test a C ABI first, then add C/C++ integration, Swift/XCFramework, and Kotlin/JNI adapters.
- Define error, async, and ownership mapping at each boundary.

### v1.0 — Stable Language
- Publish a complete specification, compatibility policy, stable ABI policy, migration guidance, and production-ready tooling.

## Cross-cutting engineering work

- Run the current worktree on Fedora 44 x86_64 hosted CI and verify on native Fedora hardware when available; local container checks cover aarch64 and emulated x86_64 on macOS.
- Derive target triple and data layout from the requested target before adding cross-compilation.
- The CLI selects Debug (`-O0 -g`) by default or Release (`-O2 -g`) with `--release`. Statement-level source line tables and repeated-build artifact checks are implemented; macOS uses a unique staging directory plus `ld -reproducible` and `-oso_prefix` to retain stable object basenames and dSYM UUIDs. Run current-worktree hosted CI before claiming mature platform support; variable/type debug entries remain future work.
- Defer incremental compilation, LTO, cross-compilation, debugger, macros, and advanced optimization until the basic native pipeline is reliable.
- Expand the initial stable-code JSON diagnostics, then develop deterministic formatting and context-generation tooling as tested features rather than assuming these capabilities from the AI-native design principles. The pinned tokenizer benchmark now validates two small single-file tasks, including collections, checked access, errors, and optional fallback, and records per-file counts across three pinned tokenizers. This remains an early checkpoint; add representative HTTP/JSON, generics, ownership, async, modules, and multi-file tasks before drawing broad language-design conclusions from token counts.
- Continue auditing ownership of temporary expressions and error exits; dynamic strings now have reference-counted release, while the process allocation registry remains a safety net for incomplete cases.
