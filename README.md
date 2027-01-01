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
- [Long-term vision](#long-term-vision)
- [Contributing](#contributing)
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

<!-- expect: Hello, Ada!\nThe answer is 42.\n -->
```ashe run
fn greet(name: String) -> String {
    return "Hello, \(name)!"
}

fn main() {
    const answer = 6 * 7
    print(greet("Ada"))
    print("The answer is \(answer).")
}
```

### Bindings, types, and functions

`const` bindings cannot be reassigned; `var` bindings can. Type inference uses an initializer, and explicit annotations document or constrain a type. The currently implemented primitive set includes `Int`, `Float64` (also spelled `Float`), `Bool`, `Char`, and `String`. Integer literals infer `Int`; fractional literals infer `Float64`. Strings support interpolation with `\(...)`.

<!-- expect: 42\nHello, Ada!\n -->
```ashe run
fn announce(person: String) -> String {
    return "Hello, \(person)!"
}

fn main() {
    var answer: Int = 40
    answer = answer + 2
    print(answer)
    print(announce("Ada"))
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

Structs are nominal value types with explicitly typed stored fields. Enums can carry positional associated values. Generic functions and protocol constraints have a bounded implementation; generic structs and protocol method requirements do not. This complete example exercises a struct, enum, exhaustive `switch`, a protocol-constrained generic function, typed errors, and an optional:

<!-- expect: id=7\nequal=true\nUser(id: 7, name: Ada)\nerror missing(99)\nAda\nGuest\n -->
```ashe run
protocol Identifiable { var id: Int { get } }

struct User: Equatable, Identifiable {
    id: Int,
    name: String,
}

enum Selection {
    case found(User)
    case empty
}

enum LookupError { case missing(Int) }

fn userID<T: Equatable & Identifiable>(user: T) -> Int {
    return user.id
}

fn findUser(id: Int) throws LookupError -> User {
    if id == 7 { return User(name: "Ada", id: 7) }
    throw LookupError.missing(id)
}

fn main() {
    const user = User(name: "Ada", id: 7)
    print("id=\(userID(user))")
    print("equal=\(user == User(id: 7, name: "Ada"))")
    const maybeName: String? = user.name
    const absentName: String? = nil
    const selection = Selection.found(user)
    switch selection {
    case .found(found): print(found)
    case .empty: print("empty")
    }
    do {
        print(try findUser(99))
    } catch error {
        print("error \(error)")
    }
    print(maybeName ?? "Guest")
    print(absentName ?? "Guest")
}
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

<!-- expect: ready\n21\n42\n3\n -->
```ashe run
struct Box { value: Int, }

fn inspect(text: borrow String) { print(text) }
fn consume(box: own Box) -> Int { return box.value }
fn double(value: copy Int) -> Int { return value * 2 }
fn increment(counter: borrow mutable Counter) {
    counter.value = counter.value + 1
}
struct Counter { value: Int, }

fn main() {
    const label = "ready"
    inspect(label)
    const box = Box(value: 21)
    print(consume(box))
    print(double(21))
    var counter = Counter(value: 1)
    increment(counter)
    increment(counter)
    print(counter.value)
}
```

`own` transfers a whole binding into the callee; a later use of the moved binding is rejected. `borrow mutable` permits mutation through an exclusive borrow of an eligible whole local binding. `copy` is accepted only for structurally `Copyable` values. Lifetimes are inferred/checked only within the implemented finite subset; source-level lifetime annotations and field/index borrow places are not implemented.

The checker rejects supported cases such as use-after-move, mutation through an immutable binding, overlapping mutable borrows, and copies of non-`Copyable` values. The audited guarantees are bounded to the cases listed in [`MEMORY_MODEL.md`](docs/MEMORY_MODEL.md) and [`OWNERSHIP_AUDIT.md`](docs/OWNERSHIP_AUDIT.md). General lifetime syntax/analysis and field or indexed borrow places are not complete. `unsafe` and FFI are explicit boundaries, not ways to claim safety for an unchecked foreign contract.

## Errors and concurrency

Recoverable errors use typed `throws`/`try` propagation and `do`/`catch`. Ordinary integer arithmetic traps on overflow, division by zero, or the signed division overflow case in both Debug and Release; `try` does not make ordinary arithmetic recoverable. Checked arithmetic returns `Result`, while wrapping and saturating operations are explicit. Ordinary array subscripting likewise traps on invalid bounds; `checkedAt` returns a `Result`.

The implemented asynchronous subset has `async fn`, explicit `await`, `taskgroup` (with `concurrent` as an alias), and `async const` child tasks. Async calls do not spawn by themselves. A task group joins on normal exit; early exit, external cancellation, or an escaping child error requests cooperative cancellation and joins remaining children. Borrowed async parameters are conservatively rejected because safe borrow lifetimes across suspension are not yet proven.

<!-- expect: 13\njoined\n -->
```ashe run
async fn square(value: copy Int) -> Int {
    return value * value
}

fn main() {
    taskgroup {
        async const first = square(2)
        async const second = square(3)
        const a = await first
        const b = await second
        print(a + b)
    }
    print("joined")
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

There is no direct `import some_crate` syntax. The verified v0.8-B path is a versioned bridge recipe that pins a Cargo crate, describes one bounded operation, generates an isolated Cargo sidecar plus typed Ashe wrapper, compiles it, and then resolves `import JSON` as generated module source. In this tested recipe, the `[operation]` section is the binding description. It is not the separate `AsheRustBindings.toml` overlay used by the v0.8-C2 discovery prototype.

`AsheBridge.toml` at the Ashe package root:

<!-- ashe-doc-example: serde-recipe -->
```toml
format = "ashe-bridge"
version = 1
module = "JSON"
max_payload_bytes = 16777216

[dependency]
crate = "serde_json"
version = "=1.0.157"
default_features = false
features = ["std"]

[operation]
recipe = "serde_json.value_compact.v1"
function = "normalize"
argument = "document"
argument_type = "String"
ownership = "borrow"
result_type = "String"
throws = "JsonError"

[errors]
invalid_argument = "invalidArgument"
invalid_utf8 = "invalidUtf8"
length_out_of_range = "lengthOutOfRange"
invalid_json = "invalidJson"
adapter_failure = "adapterFailure"
```

The exact Cargo input is locked to `serde_json = "=1.0.157"`, with defaults disabled and only `std` enabled. The generated sidecar's dependency entry is:

<!-- ashe-doc-example: serde-cargo-dependency -->
```toml
serde_json = { version = "=1.0.157", default-features = false, features = ["std"] }
```

`ashe bridge build` generates `Generated/AsheRust/JSON/<recipe-hash>/Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `Sources/JSON.ashe`, and internal `Sources/JSON.asheffi` metadata; it compiles the sidecar against the pinned dependency. The generated wrapper exposes a borrowed `String` input, `String` result, and typed `JsonError`. `.asheffi` is compiler integration metadata, not an import language.

A minimal consumer package:

<!-- ashe-doc-example: serde-package -->
```ashe package
package "JsonBridge" {
    version "0.1.0"
}
```

`Sources/main.ashe`:

<!-- ashe-doc-example: serde-consumer -->
```ashe package
import JSON

fn main() {
    do {
        print(try normalize("{ \"b\": 2, \"a\": [1, 2] }"))
        print(try normalize("{ bad json"))
    } catch error {
        print("error \(error)")
    }
}
```

Run the bridge and package:

<!-- ashe-doc-example: serde-commands -->
```sh
ashe bridge plan AsheBridge.toml
ashe bridge build AsheBridge.toml
ashe run .
```

Expected output:

```text
{"a":[1,2],"b":2}
error JsonError.invalidJson
```

This operation parses `String → serde_json::Value` and emits compact JSON text. It is a recipe-specific adapter, not general Rust API import. `discover`/`plan --bindings`/`generate --bindings` are separate v0.8-C discovery and wrapper-generation paths and require their own v2 discovery recipe and bindings overlay. Rust `rlib` files are not a general foreign ABI; supported types, ownership and errors must be described by a bounded adapter contract. See [`INTEROPERABILITY.md`](docs/INTEROPERABILITY.md), [`V0.8_B_GENERATOR.md`](docs/V0.8_B_GENERATOR.md), [`V0.8_C_RUST_API_DISCOVERY.md`](docs/V0.8_C_RUST_API_DISCOVERY.md), and [`V0.8_C2_WRAPPER_GENERATION.md`](docs/V0.8_C2_WRAPPER_GENERATION.md).

### Swift, iOS, Kotlin, and Android

A bounded macOS ARM64 test builds an Ashe shared library and Clang module, then compiles a Swift consumer. This scalar C ABI path is experimental, not a stable Swift ABI; the snippet below is exercised by the platform-gated `ffi` integration test.

<!-- ashe-doc-example: swift-exports -->
```ashe library
@export(abi: "C", name: "ashe_add") public fn add(lhs: Int, rhs: Int) -> Int {
    return lhs + rhs
}

@export(abi: "C", name: "ashe_scale") fn scale(value: Float64) -> Float64 {
    return value * 2.0
}

@export(abi: "C", name: "ashe_flush") fn flush() {}

fn internal_helper() -> Int { return 99 }
```

<!-- ashe-doc-example: swift-consumer -->
```swift
import AsheMath
print(ashe_add(20, 22))
print(ashe_scale(1.25))
ashe_flush()
```

The test generates `AsheMath.h` and `module.modulemap`, links `libashe_swift_fixture`, and expects `42` and `2.5` on stdout. iOS packaging, strings, callbacks and Kotlin/Android JNI are future work.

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

Current v0.9 work includes private provider integration and bounded HTTP experiments. IO3-B1 has a tested private Reqwest HTTP/1 GET bridge (`ashe_io_tokio_http_get` / `ashe_io_tokio_http_take_result`) and local integration tests for concurrent requests, status handling, limits, and cancellation. Those are internal C-facing symbols; they are not a public Ashe HTTP API. No verified user-facing Ashe HTTP call is shown here. Public Bytes/HTTP APIs, timers, networking contracts, provider portability, and a complete async I/O surface are not all finalized. Cancellation and errors must cross provider boundaries according to Ashe's own rules; an adapter must not silently redefine them. Consult the [provider contract](docs/V0.9_IO0_PROVIDER_CONTRACT.md), the [IO3-B1 report](docs/releases/v0.9-IO3-B1-report.md), the [HTTP API design gate](docs/IO3_HTTP_DESIGN_GATE.md), and the [`IO3` Bytes/HTTP proposal](docs/IO3_B2_BYTES_HTTP_API_DESIGN.md) for current status and open decisions.

## AI-Native design

Ashe is intended to support tools and agents through compiler-owned semantic information, not only through text that happens to be readable by a model. Ashe will have a second, complete representation designed for agents, complementary to the human one; see [ADR-005](docs/AI_NATIVE_ROADMAP.md#adr-005-a-second-agent-oriented-representation-is-required). The human `.ashe` source remains the official representation and the only one implemented. The second one's grammar, format and mechanisms depend on experimental evidence: nothing is selected or implemented.

The current compiler accepts human Ashe source and produces a shared semantic/type analysis for lowering. Structured JSON queries (`symbols`, `references`, `types`, and `context`) and structured diagnostics are implemented. The loader resolves sources and module graphs independently of query clients. The target architecture leaves room for replaceable frontends and external editor/agent clients, but these are architectural directions, not all shipped capabilities.

**Current implementation:**

```text
Human Ashe source → lexer → parser / AST → semantic analysis → typed IR → LLVM IR → Clang
                                            └─ query facts → CLI JSON tools
Loader / package graph ───────────────────────┘
```

**Target; the agent representation's form is pending evidence:**

```text
Human source ────── human frontend ─┐
                                    ├─ source/node correspondence ─┐
Agent representation (unselected) ──┘                              ▼
                                                     shared semantic model
                                                   (names, types, ownership,
                                                    diagnostics, module graph)
                                                             │
                                                      typed/lowered IR
                                                             │
                                                replaceable native backends

External tools and agents ── semantic queries / validated edits ──┘
```

That the agent representation will exist is decided; which grammar and format it takes is not, and implementing one needs its own authorization. Both representations share one semantic authority, language model and backend, and the agent tooling stays optional, modular and offline, with no required AI dependency: the compiler works without it. Structured queries, node handles, structured edits, minification and semantic views complement the second representation and do not replace it. Token correspondence and semantic equivalence are separate from textual reversibility: layout-changing conversion can preserve token sequence and meaning while changing whitespace/comments placement; byte-identical output is promised only for a canonical form's own round trip. See the [AI-5.2 design](docs/AI_NATIVE_AI5_2_DESIGN.md#6-equivalence).

```bash
ashe symbols --format json-min --max-response 4096 .
ashe references --format text . --file Sources/main.ashe --offset 0
ashe types --format text . --file Sources/main.ashe --offset 0
ashe context --format json . --file Sources/main.ashe --offset 0 --budget 4096
ashe check main.ashe --diagnostics json
```

The first four commands assume a package root and use placeholders where a selected symbol or byte offset is needed. [`CLI.md`](docs/CLI.md) contains JSON examples and query semantics. The aim is to let a tool ask for relevant declarations, types, references, and dependency context instead of sending an entire repository into every task. Semantic edits should be traceable to source spans and validated by the compiler. Semantic equivalence means a conversion preserves the program's tokens and meaning; textual reversibility means it restores the exact original bytes. Layout-changing conversions may satisfy the first without satisfying the second. External interfaces such as MCP/LSP exposure and the agent representation's frontend are future capabilities, not current product features. `ashe fmt` exists but does not yet reflow layout.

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
| AI-Native | JSON semantic queries and structured diagnostics exist. The agent representation is required and not yet designed or implemented; external editor/agent interfaces remain under design. |
| v0.9 | Several integrated slices have bounded GO decisions, but the stage has no global technical GO. |

Technical GO records completion of a bounded engineering gate; it does not declare a public release, stable ABI, production readiness, or completion of the full roadmap. [`STATUS.md`](docs/STATUS.md) and [`ROADMAP.md`](docs/ROADMAP.md) are authoritative and may evolve independently from this overview.

## Long-term vision

The long-term goal is a readable, statically typed native language with Ruby-like approachability, Swift-like clarity, and Rust-inspired ownership, compiled to native code without a tracing garbage collector. The intended memory model makes ownership, borrowing, mutation, and deterministic cleanup understandable in everyday code while preserving explicit boundaries for unsafe and foreign operations.

Ashe's concurrency model is structured around async/await and task groups, with cooperative cancellation and typed error propagation. The project aims for an Ashe-owned runtime contract that can schedule work and coordinate I/O while connecting through replaceable providers. Tokio is one possible provider adapter; it is not the language runtime or the only possible provider. Package manifests and lockfiles already cover local dependencies; a broader dependency ecosystem and registry remain future work.

Interoperability should let Ashe reuse established C and Rust libraries through reviewed wrappers and generated adapters, then grow Swift integration for Apple platforms and Kotlin integration for Android as ABI, ownership, packaging, and toolchain contracts are proven. AI-Native tooling should expose precise semantic queries and diagnostics to external tools, reduce unnecessary repository context, and validate proposed changes against the same compiler model. A second, agent-oriented representation is a committed goal; its form is still under evaluation.

## Contributing

Ashe is a public repository licensed for Ashe-authored code and documentation under MIT OR Apache-2.0. The project is experimental and actively developed. Before opening a change, read [`AGENTS.md`](AGENTS.md), [`STATUS.md`](docs/STATUS.md), the relevant design document, and the applicable release gates. Keep confirmed behavior distinct from proposals, include focused tests for behavior changes, and report exact toolchains and validation commands. See [`docs/ENGINEERING_GUIDELINES.md`](docs/ENGINEERING_GUIDELINES.md) and [`docs/LICENSES.md`](docs/LICENSES.md) for contributor and licensing details.

## Documentation map

- [Language overview](docs/LANGUAGE_OVERVIEW.md), [syntax](docs/SYNTAX.md), [semantics](docs/SEMANTICS.md), and [v0.1 scope](docs/V0.1_SCOPE.md)
- [Memory model](docs/MEMORY_MODEL.md), [concurrency](docs/CONCURRENCY.md), and [runtime design](docs/V0.4_RUNTIME_DESIGN.md)
- [Packages and modules](docs/PACKAGES_AND_MODULES.md), [interoperability](docs/INTEROPERABILITY.md), and [provider contract](docs/V0.9_IO0_PROVIDER_CONTRACT.md)
- [AI-Native design](docs/AI_NATIVE_DESIGN.md), [agent optimization](docs/AGENT_OPTIMIZATION.md), [diagnostics](docs/DIAGNOSTICS.md), and [CLI](docs/CLI.md)
- [Compiler architecture](docs/COMPILER_ARCHITECTURE.md), [platforms](docs/PLATFORMS.md), [benchmarks](benchmarks/README.md), and [license details](docs/LICENSES.md)

## License

Ashe-authored code and documentation are available under MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE), and [`docs/LICENSES.md`](docs/LICENSES.md). Third-party dependencies, benchmark assets, and generated materials retain their own terms.
