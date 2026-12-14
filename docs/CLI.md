# Ashe CLI

The current compiler commands are:

```sh
ashe check <source-file>
ashe build <source-file> [-o <output-file>] [--release]
ashe run <source-file> [--release]
ashe check <source-file> --diagnostics json
```

`check` runs lexing, parsing, and semantic analysis. `build` lowers the checked program through Ashe IR, emits LLVM IR, and invokes `clang` to create a native executable. By default, the output path is the source path without its extension. `-o` selects a different path. Compilation uses a unique staging directory beside the requested output, keeps the final executable basename during linking, and promotes the completed artifact after success. On macOS, the linker strips that unique directory from its debug map so repeated builds of the same source and output path produce byte-identical executables and DWARF bundles.

`run` builds into a temporary executable, runs it, and removes it. It returns the program's exit status. `build` and `run` require a compatible `clang` on `PATH`; macOS also requires `dsymutil` on `PATH`. Frontend-only `check` does not require LLVM.

`build` and `run` use the Debug profile by default (`clang -O0 -g`). Pass `--release` to request `clang -O2 -g`; the option is not valid for `check`. Generated DWARF metadata maps functions and statements to Ashe source lines. On macOS, `build` promotes the `.dSYM` bundle together with the executable; `run` removes its temporary bundle. Variable locations, type descriptions, and optimized variable tracking are not emitted, so source-level stepping is limited. The compile unit uses DWARF's user-defined language range (`0x8000`) because LLVM 22 does not accept its textual `DW_LANG_lo_user` spelling; this code is provisional and not a standardized Ashe identifier.

The native backend is an early subset. It supports checked integer overflow and division errors with propagation and catching, IEEE `Float64` division, explicit numeric conversions, interpolated strings as values or direct `print` arguments, and provisional unconstrained generic functions specialized from concrete call sites, including calls between generic functions. Protocol constraints, explicit type arguments, and generic structs are not supported; recursive generic calls that structurally grow type arguments are rejected. The provisional `Array<T>` implementation supports homogeneous literals, `.count`, checked subscripting, and element replacement through a mutable local root with copy-on-write and catchable `BoundsError`. Local owners are released at normal exits, on `try` error routes, and when bindings or aggregate members are replaced; tracked heap storage remains a safety net for temporary and incomplete ownership cases. Positional tuples support zero-based access, nested tuple destructuring including immutable tuple-payload bindings in enum switches, function arguments and returns, nesting in arrays and optionals, and formatted output. Nominal structs support explicit field types, complete named initialization, function arguments and returns, and field mutation through a `var` root binding, including nested struct paths. Parameters and `const` roots are immutable. Array growth, collection methods, struct patterns, struct equality and direct printing, custom struct initializers, tuple labels, and `Set` or `Dictionary` are not implemented. Generated strings and allocations left live by incomplete ownership cases are reclaimed by the process registry when `main` returns. Other unsupported operations produce a code-generation diagnostic rather than silently changing their language semantics.

Append `--diagnostics json` after the source path to emit compiler failures as one JSON object on stderr. The schema, code registry, and span conventions are documented in [`DIAGNOSTICS.md`](DIAGNOSTICS.md). Successful `check` and `build` commands remain silent in this mode and are indicated by their exit status. `run` keeps the program's stdout unchanged.
