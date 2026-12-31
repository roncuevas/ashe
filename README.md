# Ashe

<p align="center">
  <img src="assets/ashe-readme-banner.png" alt="Ashe — a compiled language for clear, safe, native software" width="960">
</p>

**Ashe is an experimental, open-source compiled language exploring clear syntax, explicit memory ownership, native performance, structured concurrency, and gradual interoperability.** Its syntax is readable and Swift-inspired; its design draws on Ruby's approachability and Rust's ownership ideas without trying to reproduce any one language. Ashe compiles through textual LLVM IR and system Clang.

> **Status:** Ashe is under active development. Several roadmap stages have bounded technical GO decisions; those decisions do not mean that a stable release, production readiness, or stable ABI exists. v0.9 is in progress and has no global technical GO. [`STATUS.md`](docs/STATUS.md) and [`ROADMAP.md`](docs/ROADMAP.md) are the current status sources.

## Contents

- [Why Ashe](#why-ashe)
- [A small tour of the language](#a-small-tour-of-the-language)
- [Memory and ownership](#memory-and-ownership)
- [Errors and concurrency](#errors-and-concurrency)
- [Packages and modules](#packages-and-modules)
- [Interoperability](#interoperability)
- [Runtime and I/O direction](#runtime-and-io-direction)
- [AI-Native design](#ai-native-design)
- [Compiler architecture](#compiler-architecture)
- [Performance](#performance)
- [Getting started](#getting-started)
- [Project status and roadmap](#project-status-and-roadmap)
- [Documentation map](#documentation-map)

## Why Ashe

Ashe explores how familiar, expressive syntax can coexist with compiler-checked ownership and native code generation. The goal is to make systems-oriented programming easier to read and compose while keeping important costs, mutation, errors, and foreign boundaries visible.

- **Approachable expression:** Ruby's emphasis on direct, readable code informs the project's ergonomics; Swift-inspired declarations, labels, and optionals shape the syntax.
- **Static guarantees:** types and supported ownership operations are checked before code generation. The design borrows ideas from Rust's ownership model, with a deliberately incremental implementation.
- **Native execution:** the current backend emits LLVM IR and invokes Clang. No tracing garbage collector is part of the memory-model direction; this does not imply that every allocation is stack-based or that every memory-safety property is already implemented.
- **Structured concurrency:** async work is designed around explicit suspension and task-group lifetimes, with cooperative cancellation and error propagation.
- **Interoperability over reinvention:** bounded C, Rust-wrapper, and Swift-consumer paths demonstrate ways to use existing ecosystems. General foreign-package imports remain future work.
- **AI-Native foundations:** machine-readable symbols, references, types, context, and diagnostics are part of the compiler tooling direction, alongside a human-readable source language.
- **Modular architecture:** compiler stages and foreign integration boundaries are kept separate so that frontends, tools, and runtime providers can evolve without becoming one coupled subsystem.

These are design goals and current engineering directions, not claims that Ashe is faster, safer, or more capable than another language. See the [vision](docs/VISION.md) and [engineering guidelines](docs/ENGINEERING_GUIDELINES.md).

## A small tour of the language

The following program is a complete, executable README example. Its expected output is checked by the CLI integration tests.

<!-- expect: Hello, Ashe!\n0.1\n -->
```ashe run
fn main() {
    const language = "Ashe"
    const version: Float64 = 0.1

    print("Hello, \(language)!")
    print(version)
}
```

### Bindings, types, and functions

`const` bindings cannot be reassigned; `var` bindings can. Type inference uses an initializer, and explicit annotations document or constrain a type. The currently implemented primitive set includes `Int`, `Float64` (also spelled `Float`), `Bool`, `Char`, and `String`. Integer literals infer `Int`; fractional literals infer `Float64`. Strings support interpolation with `\(...)`.

<!-- expect: 42\nHello, Ada!\n -->
```ashe run
fn greet(person: String) -> String {
    return "Hello, \(person)!"
}

fn main() {
    var answer: Int = 40
    answer = answer + 2
    const message = greet("Ada")
    print(answer)
    print(message)
}
```

Function parameters are unlabeled by default, preserving positional calls. A declaration can choose an external label and an independent local name; labels are checked at compile time and erased before typed-IR lowering. Overload resolution is not implemented.

```ashe fragment
fn move(from source: String, to destination: String) { /* ... */ }

// Call-site labels are part of the checked source API.
move(from: "draft.txt", to: "archive.txt")
```

### Control flow, values, and collections

The implemented control-flow subset includes `if`/`else`, `while`, integer ranges, and `switch` over supported enum values. A `switch` must cover all cases; wildcard patterns are available. `for-in` iteration is currently limited to arrays and Unicode scalar values in strings. User-defined methods, general protocol dispatch, closures, and several other constructs remain incomplete.

<!-- expect: two\n -->
```ashe run
fn main() {
    const values = [1, 2, 3]
    for value in values {
        if value == 2 {
            print("two")
        }
    }
}
```

Structs are nominal value types with explicitly typed stored fields. Enums can carry positional associated values. Generic functions and protocol constraints have a bounded implementation; generic structs and protocol method requirements do not.

```ashe fragment
struct Point {
    x: Int
    y: Int
}

enum Lookup {
    case found(Int)
    case missing
}

fn describe<T: Equatable>(_ value: T) -> T { return value }
```

Arrays support homogeneous literals, integer subscripting, `.count`, `append`, and copy-on-write value behavior in the implemented slice. `Set` and `Dictionary` behavior is not yet a supported language promise. Optionals use `T?`, `nil`, lazy nil coalescing (`??` or `otherwise`), and `if const` binding:

```ashe fragment
fn display(_ candidate: String?) -> String {
    if const name = candidate {
        return name
    } else {
        return "Guest"
    }
}
```

Diagnostic examples are checked for the stated compiler diagnostic rather than executed:

```ashe diagnostic semantic.unknown_name
fn main() {
    print(notDeclared)
}
```

Visibility defaults to private. `private`, `package`, and `public` control access within a module, package, and external package API respectively.

## Memory and ownership

Ashe's direction is deterministic ownership without a tracing garbage collector. The compiler tracks supported moves, copies, borrows, and cleanup paths; this is an incremental model, not a claim that arbitrary lifetimes or every aliasing case are already proven safe. Stack versus heap placement follows the value and generated representation: dynamic strings, arrays, and other managed values can own heap storage, which is released through generated retain/release and cleanup operations.

The current function-parameter forms are:

| Form | Meaning in the implemented subset |
| --- | --- |
| `value: T` or `value: borrow T` | Read through an immutable borrow; plain parameters default to this form. |
| `value: borrow mutable T` | Mutate an eligible whole mutable local binding through an exclusive borrow. |
| `value: own T` | Transfer ownership into the callee; whole-binding moves are checked. |
| `value: copy T` | Copy only when the value satisfies structural `Copyable`; managed values may still need retain/release. |

```ashe fragment
fn inspect(text: borrow String) { print(text) }
fn consume(text: own String) { print(text) }
fn increment(value: borrow mutable Int) { value = value + 1 }

fn useValue() {
    var count = 1
    increment(count)
    const label = "ready"
    inspect(label)
    consume(label) // a later use of label is rejected after the move
}
```

The checker rejects supported cases such as use-after-move, mutation through an immutable binding, overlapping mutable borrows, and copies of non-`Copyable` values. The audited guarantees are bounded to the cases listed in [`MEMORY_MODEL.md`](docs/MEMORY_MODEL.md) and [`OWNERSHIP_AUDIT.md`](docs/OWNERSHIP_AUDIT.md). General lifetime syntax/analysis and field or indexed borrow places are not complete. `unsafe` and FFI are explicit boundaries, not ways to claim safety for an unchecked foreign contract.

## Errors and concurrency

Recoverable errors use typed `throws`/`try` propagation and `do`/`catch`. Ordinary integer arithmetic traps on overflow, division by zero, or the signed division overflow case in both Debug and Release; `try` does not make ordinary arithmetic recoverable. Checked arithmetic returns `Result`, while wrapping and saturating operations are explicit. Ordinary array subscripting likewise traps on invalid bounds; `checkedAt` returns a `Result`.

The implemented asynchronous subset has `async fn`, explicit `await`, `taskgroup` (with `concurrent` as an alias), and `async const` child tasks. Async calls do not spawn by themselves. A task group joins on normal exit; early exit, external cancellation, or an escaping child error requests cooperative cancellation and joins remaining children. Borrowed async parameters are conservatively rejected because safe borrow lifetimes across suspension are not yet proven.

<!-- expect: 42\n -->
```ashe run
async fn value() -> Int { return 42 }

fn main() {
    taskgroup {
        async const answer = value()
        print(await answer)
    }
}
```

The example demonstrates the supported task-group subset, not an application-level I/O runtime. Actor isolation and reentrancy, channels, timeouts, CPU-parallel loops, and a general provider-backed async I/O API remain later or open design work. The provider contract is being developed separately from Ashe's concurrency semantics; Tokio is one integration option, not the definition of the language runtime. See [`CONCURRENCY.md`](docs/CONCURRENCY.md), [`V0.4_RUNTIME_DESIGN.md`](docs/V0.4_RUNTIME_DESIGN.md), and [`V0.9_IO0_PROVIDER_CONTRACT.md`](docs/V0.9_IO0_PROVIDER_CONTRACT.md).

```ashe future
// Conceptual only: actors and this call form are not implemented.
actor Counter {
    // future isolated state and methods
}
```

## Packages and modules

A package uses `Package.ashe`, optional generated `Package.lock`, `Sources/`, and `Tests/`. The current manifest supports local path dependencies. There is no remote package registry, dependency download command, version-range resolver, or foreign package import syntax.

```text
App/
├── Package.ashe
├── Package.lock          # generated by package resolution
├── Sources/
│   └── main.ashe
├── Tests/
└── deps/
    └── Shared/
        ├── Package.ashe
        └── Sources/
            └── Math.ashe
```

The next complete example is compiled and run as a temporary package by the README integration test. `import Shared.Math` resolves the public declaration in the local dependency.

```ashe package App/Package.ashe
package "App" {
    version "0.1.0"
    dependencies {
        package "Shared" path "deps/Shared"
    }
}
```

```ashe package App/deps/Shared/Package.ashe
package "Shared" { version "0.1.0" }
```

```ashe package App/deps/Shared/Sources/Math.ashe
public fn twice(value: Int) -> Int { return value * 2 }
```

```ashe package App/Sources/main.ashe
import Shared.Math

fn main() {
    print(twice(21))
}
```

`ashe run` resolves the graph and writes a deterministic lockfile; `--locked` requires the existing lock to match. `ashe init` creates a project without overwriting files, and `ashe test` runs package tests. The bundled standard modules are `Std.Math`, `Std.Text`, and `Std.Collections`. The longer-term ecosystem may support foreign dependencies and generated adapters, but their manifest and registry contracts are still open. Details: [`PACKAGES_AND_MODULES.md`](docs/PACKAGES_AND_MODULES.md).

## Interoperability

Ashe aims to reuse existing libraries through explicit, checked boundaries and generated adapters where the foreign API contract can be established. A C symbol alone does not describe ownership, errors, or safe pointer use, so supported subsets stay narrow.

### C imports and exports

The current public C ABI is experimental and scalar-only: `Int` maps to `int64_t`, `Float64` to `double`, and a function without a return annotation maps to `void`. Foreign calls require an `unsafe` block. Library discovery and deployment remain platform-specific.

```ashe fragment
foreign "C" from "math" {
    fn c_add(_ lhs: Int, _ rhs: Int) -> Int
}

@export(abi: "C", name: "ashe_answer")
fn answer() -> Int { return 42 }

fn useC() -> Int {
    return unsafe { c_add(20, 22) }
}
```

### Rust libraries through adapters

There are no direct `import some_crate` semantics. The present bridge workflow discovers a bounded Rust API surface, plans and generates bindings from an explicit binding description, then builds a private adapter and Ashe-facing wrapper. CLI entry points are `ashe bridge discover`, `ashe bridge plan`, `ashe bridge generate`, and `ashe bridge build`. The tested `serde_json` path converts an Ashe string to a JSON value and returns compact JSON text; it is not a general Rust crate importer or arbitrary API binding generator.

```bash
ashe bridge discover AsheBridge.toml
ashe bridge plan AsheBridge.toml --bindings AsheRustBindings.toml
ashe bridge generate AsheBridge.toml --bindings AsheRustBindings.toml
ashe bridge build AsheBridge.toml
```

Discovery starts from a versioned `AsheBridge.toml` recipe naming the Cargo target/toolchain and features. A binding description can narrow the API for planning and generation; the generated sidecar and Ashe wrapper live outside the dependency source. The bounded `serde_json` flow uses `String → JSON value → compact String`. Rust `rlib` files are not a general foreign ABI. A broad wrapper must state supported types and lifetimes; it cannot infer safety merely from a Rust signature. See [`INTEROPERABILITY.md`](docs/INTEROPERABILITY.md), [`V0.8_C_RUST_API_DISCOVERY.md`](docs/V0.8_C_RUST_API_DISCOVERY.md), [`V0.8_C2_WRAPPER_GENERATION.md`](docs/V0.8_C2_WRAPPER_GENERATION.md), and [`docs/releases/v0.8.0-B-report.md`](docs/releases/v0.8.0-B-report.md).

### Swift, iOS, Kotlin, and Android

A bounded macOS Swift consumer path generates a Clang module for supported Ashe exports. This is not stable ABI compatibility. Swift integration for iOS packaging is future work; Kotlin/JVM and Android JNI are future interoperability goals, not implemented targets. The project intends to integrate with those ecosystems progressively rather than promise that arbitrary APIs can be imported unchanged.

## Runtime and I/O direction

Ashe separates language semantics, runtime execution, and I/O providers. The language owns async/await, task-group, cancellation, and error rules. Its runtime side supplies the execution contract. Provider adapters can connect supported operations to external systems without making one provider the language architecture.

```text
Ashe source
    │ async / await / taskgroup semantics
    ▼
Compiler + typed async IR ───────► Ashe runtime contract
                                         │
                       ┌─────────────────┴─────────────────┐
                       ▼                                   ▼
                standalone provider                 external adapter
                                                           │
                                                  Tokio / other runtime
```

Current v0.9 work includes private provider integration and bounded HTTP experiments. Public Bytes/HTTP APIs, timers, networking contracts, provider portability, and a complete async I/O surface are not all finalized. Cancellation and errors must cross provider boundaries according to Ashe's own rules; an adapter must not silently redefine them. Consult the [provider contract](docs/V0.9_IO0_PROVIDER_CONTRACT.md), the [HTTP API design gate](docs/IO3_HTTP_DESIGN_GATE.md), and the [`IO3` Bytes/HTTP proposal](docs/IO3_B2_BYTES_HTTP_API_DESIGN.md) for current status and open decisions.

## AI-Native design

Ashe is intended to support tools and agents through compiler-owned semantic information, not only through text that happens to be readable by a model. The human source remains the implemented representation. A second agent-oriented source representation is a design requirement, but its syntax and frontend are not implemented or finalized.

The current direction keeps one authoritative semantic model and explores replaceable frontends that map their nodes to source locations and shared compiler facts. The CLI exposes structured JSON queries including `symbols`, `references`, `types`, and `context`; diagnostics also have structured output. Symbols and references carry stable query identities within a package analysis, and package context includes module/dependency information. A loader resolves source files and module graphs independently of query clients, so editor, agent, or MCP tools can live outside the compiler process.

```bash
ashe symbols --format json .
ashe references --format json . --symbol '<symbol-id>'
ashe types --format json . --file Sources/main.ashe --offset 0
ashe context --format json . --file Sources/main.ashe --offset 0 --budget 4096
ashe check main.ashe --diagnostics json
```

The first four commands assume a package root and use placeholders where a selected symbol or byte offset is needed. [`CLI.md`](docs/CLI.md) contains JSON examples and query semantics. The aim is to let a tool ask for relevant declarations, types, references, and dependency context instead of sending an entire repository into every task. Semantic edits should be traceable to source spans, validated by the compiler, and reversible in both semantic and textual form. External interfaces such as MCP/LSP exposure and a second frontend are future capabilities, not current product features. `ashe fmt` exists but does not yet reflow layout.

## Compiler architecture

The current compiler keeps frontend, semantic analysis, typed lowering, and LLVM emission in separate crates. Package loading and semantic query tools are adjacent services; neither is a second language frontend.

```text
Package / source loader
        │ source files + module graph
        ▼
Lexer → Parser → AST → Semantic analysis + type checking
                              │                 │
                              └──── ownership ──┘
                                        ▼
                                  Typed IR / lowering
                                        ▼
                         textual LLVM IR → system Clang
                                        ▼
                           native executable / library
                                        │
                              runtime + FFI boundary

Independent tooling: diagnostics · symbols · references · types · context
```

This architecture keeps parsing and language rules independent of LLVM-specific Rust bindings. The backend currently emits textual LLVM IR and links with system Clang; generated LLVM is not by itself proof of ABI compatibility. The runtime, provider adapters, package loader, and query layer have distinct contracts. Read [`COMPILER_ARCHITECTURE.md`](docs/COMPILER_ARCHITECTURE.md) for the detailed pipeline and [`C_RUNTIME_BOUNDARY.md`](docs/C_RUNTIME_BOUNDARY.md) for the internal C runtime boundary.

## Performance

Ashe targets native performance, but optimization is evidence-driven. The project records reproducible baselines and measures compiler phases, memory, generated artifacts, and runtime separately. A benchmark result applies only to its documented workload, host, toolchain, build profile, and sample method; it does not support a general speed ranking against Rust, Swift, Zig, or another compiler.

See [`benchmarks/README.md`](benchmarks/README.md), [`docs/performance.md`](docs/performance.md), and the bounded [`post-v0.4 audit`](docs/POST_V0.4_AUDIT.md) for commands, measurements, and limits.

## Getting started

### Requirements and verified platforms

Building Ashe from source requires Rust/Cargo 1.100.1 and system Clang 22.1.8 with LLVM IR support. The repository's validation scripts install and select Rust explicitly; there is no automatic `rust-toolchain.toml` override. Native Fedora 45 evidence uses Clang 23.1.6. macOS ARM64 and the documented Linux environments have verification evidence. Linux CI is Ubuntu 24.04 x86_64 for pull requests and pushes to `main`; Fedora 44 runs on pushes to `main` and manual dispatch. No macOS hosted CI runner is configured. Consult [`PLATFORMS.md`](docs/PLATFORMS.md) before treating an OS or architecture as verified.

### Build from source

```bash
git clone https://github.com/roncuevas/Ashe.git
cd Ashe
rustup toolchain install 1.100.1 --profile minimal
cargo +1.100.1 build --locked --release
```

The CLI binary is `target/release/ashe`. To run a standalone file, save the first example as `main.ashe` and use:

```bash
target/release/ashe check main.ashe
target/release/ashe build main.ashe
target/release/ashe run main.ashe
```

Create a package with `ashe init`, place source files under `Sources/`, then run `ashe check`, `ashe build`, `ashe run`, or `ashe test` from its root. `--locked` makes package commands require a current `Package.lock`.

For contributor validation, select the same toolchain explicitly: `cargo +1.100.1 fmt --all -- --check`, `cargo +1.100.1 clippy --workspace --all-targets --locked -- -D warnings`, and `cargo +1.100.1 test --workspace --locked`. Use the bounded fuzz commands in [`fuzz/README.md`](fuzz/README.md) when changing the frontend. Structured diagnostics are available with `--diagnostics json` on supported checking/build commands; see [`CLI.md`](docs/CLI.md).

## Project status and roadmap

| Area | Current state |
| --- | --- |
| Core language | A substantial but intentionally bounded subset is implemented, including functions, types, optionals, enums, structs, arrays, checked arithmetic, and selected generic functions. Some designs remain provisional and many planned language features are absent. |
| Memory | Audited ownership and cleanup paths are implemented for documented cases; the full lifetime and borrowing vision is not complete. |
| Concurrency | Async/await and task groups work in a bounded subset. Actors, channels, timeouts, and parallel CPU constructs remain future work. |
| Packages | Local package graphs, manifests, deterministic lockfiles, tests, and bundled standard modules are implemented. No registry or remote dependency resolution exists. |
| Interoperability | Scalar C ABI, a bounded Rust adapter workflow, and a bounded macOS Swift consumer path exist. General foreign API import, iOS packaging, and Kotlin/Android support are future goals. |
| AI-Native | JSON semantic queries and structured diagnostics exist. The additional agent-oriented representation and external editor/agent interfaces remain design work. |
| v0.9 | Several integrated slices have bounded GO decisions, but the stage has no global technical GO. |

Technical GO records completion of a bounded engineering gate; it does not declare a public release, stable ABI, production readiness, or completion of the full roadmap. [`STATUS.md`](docs/STATUS.md) and [`ROADMAP.md`](docs/ROADMAP.md) are authoritative and may evolve independently from this overview.

## Documentation map

- [Language overview](docs/LANGUAGE_OVERVIEW.md), [syntax](docs/SYNTAX.md), [semantics](docs/SEMANTICS.md), and [v0.1 scope](docs/V0.1_SCOPE.md)
- [Memory model](docs/MEMORY_MODEL.md), [concurrency](docs/CONCURRENCY.md), and [runtime design](docs/V0.4_RUNTIME_DESIGN.md)
- [Packages and modules](docs/PACKAGES_AND_MODULES.md), [interoperability](docs/INTEROPERABILITY.md), and [provider contract](docs/V0.9_IO0_PROVIDER_CONTRACT.md)
- [AI-Native design](docs/AI_NATIVE_DESIGN.md), [agent optimization](docs/AGENT_OPTIMIZATION.md), [diagnostics](docs/DIAGNOSTICS.md), and [CLI](docs/CLI.md)
- [Compiler architecture](docs/COMPILER_ARCHITECTURE.md), [platforms](docs/PLATFORMS.md), [benchmarks](benchmarks/README.md), and [license details](docs/LICENSES.md)

## License

Ashe-authored code and documentation are available under MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [`docs/LICENSES.md`](docs/LICENSES.md). Third-party dependencies, benchmark assets, and generated materials retain their own terms.
