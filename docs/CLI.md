# Ashe CLI

The current compiler commands are:

```sh
ashe check <source-file>
ashe build <source-file> [-o <output-file>]
ashe run <source-file>
ashe check <source-file> --diagnostics json
```

`check` runs lexing, parsing, and semantic analysis. `build` lowers the checked program through Ashe IR, emits LLVM IR, and invokes `clang` to create a native executable. By default, the output path is the source path without its extension. `-o` selects a different path. Compilation writes a staging file beside the requested output and renames it after a successful link.

`run` builds into a temporary executable, runs it, and removes it. It returns the program's exit status. `build` and `run` require a compatible `clang` on `PATH`; frontend-only `check` does not require LLVM.

The native backend is an early subset. It supports checked integer overflow and division errors with propagation and catching, IEEE `Float64` division, explicit numeric conversions, interpolated strings as values or direct `print` arguments, a provisional read-only `Array<T>` implementation with checked subscripting and catchable `BoundsError`, and positional structural tuples with zero-based read access. Tuples can be passed to and returned from functions, nested in arrays and optionals, and formatted for `print` and interpolation. Array storage is stack-backed, so functions cannot return arrays; element mutation, tuple member mutation, labels, destructuring, and other collection types are not implemented. Generated string allocations are released when the program entry point returns, so repeated interpolation in a long-running loop retains those temporary strings until exit. Other unsupported operations produce a code-generation diagnostic rather than silently changing their language semantics.

Append `--diagnostics json` after the source path to emit compiler failures as one JSON object on stderr. The schema, code registry, and span conventions are documented in [`DIAGNOSTICS.md`](DIAGNOSTICS.md). Successful `check` and `build` commands remain silent in this mode and are indicated by their exit status. `run` keeps the program's stdout unchanged.
