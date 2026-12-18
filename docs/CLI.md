# Ashe CLI

The current compiler commands are:

```sh
ashe check <source-file>
ashe build <source-file> [-o <output-file>] [--release]
ashe build <source-file> --library [-o <output-file>] [--release]
ashe run <source-file> [--release]
ashe check [<package-root>] [--locked]
ashe build [<package-root>] [-o <output-file>] [--release] [--locked]
ashe run [<package-root>] [--release] [--locked]
ashe init
ashe test [--locked]
ashe check <source-file> --diagnostics json
ashe --version
```

The package forms are implemented incrementally in v0.5. `build`, `run`, `check`, and `test` read `Package.ashe` and resolve directly and transitively declared local packages before compiling. Commands that build or run refresh `Package.lock`; `--locked` requires an exact match and never rewrites it. `check` is read-only unless `--locked` is provided. Package builds write `.ashe/build/ashe`; add `.ashe/` to version-control ignores. `ashe init` creates a minimal project without overwriting files.

`check` runs lexing, parsing, semantic analysis, Ashe IR lowering, and LLVM IR emission. It does not invoke native tools, so it catches unsupported backend constructs without requiring `clang`. `build` uses the same source-to-LLVM pipeline, then invokes `clang` to create a native executable. A successful check confirms Ashe can emit LLVM IR; it does not guarantee that the installed native toolchain can compile or link it. By default, the output path is the source path without its extension. `-o` selects a different path. Compilation uses a unique staging directory beside the requested output, keeps the final executable basename during linking, and promotes the completed artifact after success. On macOS, the linker strips that unique directory from its debug map so repeated builds of the same source and output path produce byte-identical executables and DWARF bundles.

`run` builds into a temporary executable, runs it, and removes it. It returns the program's exit status. Generated programs return status 1 if writing to `stdout` fails; this behavior is provisional and has no diagnostic yet. `build` and `run` require a compatible `clang` on `PATH`; macOS also requires `dsymutil` on `PATH`. `check` does not require installed LLVM or Clang tools; LLVM IR is emitted by Ashe's own text backend.

`--version` (or `-V`) prints the CLI name and Cargo package version, for example `ashe 0.1.0`.

`build` and `run` use the Debug profile by default (`clang -O0 -g`). Pass `--release` to request `clang -O2 -g`; the option is not valid for `check`. Generated DWARF metadata maps functions and statements to Ashe source lines. On macOS, `build` promotes the `.dSYM` bundle together with the executable; `run` removes its temporary bundle. Variable locations, type descriptions, and optimized variable tracking are not emitted, so source-level stepping is limited. The compile unit uses DWARF's user-defined language range (`0x8000`) because LLVM 22 does not accept its textual `DW_LANG_lo_user` spelling; this code is provisional and not a standardized Ashe identifier.

The native backend is an early subset. Ordinary runtime integer arithmetic traps safely on overflow in debug and release; ordinary array reads and writes trap on invalid bounds. Checked `Int` methods return specialized `Result` values, including separate division-by-zero and quotient-overflow failures; wrapping and saturating add/subtract/multiply methods are explicit. `Array.checkedAt(index)` returns `Result<Element, BoundsError>`. `try` cannot convert arithmetic overflow or invalid bounds into recoverable errors. It also supports IEEE `Float64` division, recoverable explicit numeric conversions, interpolated strings as values or direct `print` arguments, and provisional unconstrained generic functions specialized from concrete call sites, including calls between generic functions. Protocol constraints, explicit type arguments, and generic structs are not supported; recursive generic calls that structurally grow type arguments are rejected. The provisional `Array<T>` implementation supports homogeneous literals, `.count`, checked reads with `checkedAt`, element replacement, and `append` through mutable local roots, plus `for value in values` with an immutable borrowed element and retained snapshot. Strings can be iterated by Unicode scalar. Shared array writes detach storage, and append grows hidden capacity geometrically. Local owners are released at normal exits, on recoverable `try` error routes, and when bindings or aggregate members are replaced. The finite v0.1 ownership routes are listed in [`OWNERSHIP_AUDIT.md`](OWNERSHIP_AUDIT.md); the process allocation registry is emitted only for sanitizer tests. Positional tuples support zero-based access, nested tuple destructuring including immutable tuple-payload bindings in enum switches, function arguments and returns, nesting in arrays and optionals, and formatted output. Nominal structs support explicit field types, complete named initialization, function arguments and returns, field mutation through a `var` root binding, including nested struct paths, and recursive `print`/interpolation formatting. Struct display uses `Type(field: value, ...)` in declaration order. Parameters and `const` roots are immutable. Collection methods beyond `append`, struct patterns, struct equality, custom struct initializers, tuple labels, and `Set` or `Dictionary` are not implemented. Function argument labels are parsed, checked semantically, and erased in typed IR; overload resolution remains pending as described in [`ARGUMENT_LABELS.md`](ARGUMENT_LABELS.md). Dynamic strings use retained immutable descriptors and are released when their owners end. Other unsupported operations produce a code-generation diagnostic rather than silently changing their language semantics.

## Shared-library builds

`ashe build <source> --library [-o <path>]` produces a host `.dylib` on macOS or `.so` on Linux, without requiring or synthesizing a process entry point. Only functions annotated with `@export(abi: "C", name: "...")` are exposed as public C symbols. Imported `foreign "C" from "library"` dependencies are passed to Clang as separate linker arguments. The current Stage A ABI supports only `Int`/`int64_t`, `Float64`/`double`, and `Void`/`void` on compatible 64-bit macOS and Linux targets. It does not add static archives, cross-compilation, arbitrary linker flags, or package-managed foreign dependencies. Foreign calls require an `unsafe` expression block. Traps terminate the host process; no unwind crosses the C boundary. See [`INTEROPERABILITY.md`](INTEROPERABILITY.md) for ABI and safety limits.

Append `--diagnostics json` after the source path to emit compiler failures as one JSON object on stderr. The schema, code registry, and span conventions are documented in [`DIAGNOSTICS.md`](DIAGNOSTICS.md). Successful `check` and `build` commands remain silent in this mode and are indicated by their exit status. `run` keeps the program's stdout unchanged.
# Project commands

`ashe init` creates a minimal package in the current directory and refuses to replace existing generated files. The template includes a source entry point and a smoke test.

`ashe test [--locked]` reads the package graph and discovers `Tests/**/*.ashe` in normalized path order. Each test is built and executed in a separate child process with a private temporary directory. Every test requires a `.expected` sibling for exact stdout; optional `.exit` (decimal 0–255, default 0) checks the exit status, and optional `.stderr` checks exact stderr bytes. On Unix, signal termination is represented as `128 + signal number`. Compilation failures fail the case. The command continues after case failures and exits 0 for success, 1 for failed cases, or 2 for invalid package/sidecars or harness errors. It is process isolation, not a security sandbox.
