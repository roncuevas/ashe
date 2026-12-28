# Language comparative research

**Snapshot:** Ashe `1b88ca44c62417b3aee0ef969d46e9658fd84526` (2026-12-27). External repositories are pinned below. This is an architecture study, not a language-specification change.

## Executive summary

Ashe's strongest current combination is a readable, statically typed value language, explicit ownership forms, predictable checked arithmetic, and staged native compilation. It is still an early language: protocol methods, general borrowing, iterators, stable ABI, a complete standard library, mature debugging, incremental compilation, and broad concurrency are not present. The vision is plausible but not yet demonstrated as a product advantage. The largest strategic risk is promising Rust-like safety and performance while offering only a tested subset of Rust-like ownership and a toolchain that currently invokes Clang and platform linkers.

The best direction is to keep the small language core coherent: make compiler errors and ownership diagnostics unusually clear, retain explicit and testable costs, and deliver a small set of well-integrated tools before adding broad feature families. Ruby's ergonomics are mostly API consistency, low ceremony, and useful defaults; they do not require dynamic typing or garbage collection. Swift is a closer model for value-oriented API design and compiler-managed ownership ergonomics, while Rust is the strongest reference for explicit memory and FFI contracts. Do not promise “near Rust” performance until matched workloads and safety policies establish it.

## Scope and method

Compared primary language specifications and implementation documentation for Rust, Swift, Ruby, Go, Zig and Kotlin; inspected the actual Ashe crates and current roadmap; and examined Blood and Rattle source snapshots. External community reports are used to identify recurring concerns, not to rank technical quality. No new performance experiment was run. Results below distinguish implemented behavior from aspiration and from claims made by project authors.

## High-level comparison

| Dimension | Rust | Swift | Ruby | Ashe at `1b88ca4` | Meaning for Ashe |
|---|---|---|---|---|---|
| Ergonomics | Explicit ownership, expressive traits/patterns, steeper learning | Strong inference, protocols, value types, ARC and COW conventions | Very low ceremony, dynamic dispatch, GC | Static inference and readable syntax; feature set intentionally narrow | Optimize diagnostics and API composition, not syntax cleverness |
| Memory | Ownership/borrowing, no tracing GC in core | ARC; value types, COW in standard collections | Tracing GC | Deterministic owned cleanup for implemented subset; borrow checking partial by design | State guarantees per supported construct; avoid blanket safety claims |
| Errors | `Result` plus panic | `throws` plus optionals | Exceptions | `Result`, `throws`/`try` and traps are distinguished | Preserve the distinction; do not turn safety traps into recoverable errors |
| Concurrency | Futures ecosystem and async runtimes; ownership types constrain transfer | async/await, actors, structured concurrency, evolving isolation rules | Threads/fibers with runtime and GVL tradeoffs | async/await/taskgroups implemented in bounded slices; IO provider path is separate | Keep executor authority and isolate provider contracts |
| Build/runtime | Native AOT; Cargo/rustc; compile-time monomorphization | Native toolchains and platform frameworks | Interpreter/JIT implementation dependent | AOT textual LLVM IR + system Clang; CLI/package tooling exists | Reuse LLVM now; no evidence yet for another backend/JIT |
| Ecosystem | Broad systems and server libraries | Apple platforms, growing server use | Mature web and scripting ecosystem | Small bundled source stdlib and experimental bridges | Distribution and library quality are larger gaps than syntax |
| Tooling | Cargo, rustfmt, Clippy, rust-analyzer | Xcode/LLDB, SwiftPM, SourceKit-LSP | Bundler, Rake, IDE ecosystem varies | check/build/run/test, diagnostics JSON, symbols query; LSP/formatter not yet complete | Treat developer loop as a first-class roadmap deliverable |

## Representative design trade-offs

### Memory and types

Rust's core advantage is that ownership, borrowing, and lifetimes are enforced statically and participate in the type/API contract. The cost is cognitive load and diagnostics that can demand substantial domain knowledge. Swift reduces surface lifetime syntax through ARC and value semantics, but ARC introduces retain/release costs, cycles for reference graphs, and concurrency rules around shared mutable state. Ruby trades static guarantees for dynamic flexibility and a mature object model, with runtime allocation and GC behavior. Go and Kotlin make ordinary application code approachable with GC-managed values; their performance and memory predictability differ from systems-language goals. Zig makes allocation and control explicit, which improves predictability at the cost of repeated responsibility at call sites.

Ashe already has `copy`, `own`, `borrow`, and `borrow mutable` forms, but its accepted borrow places and async lifetime analysis are limited. This distinction must be visible in user documentation: a syntax form existing is not evidence of general borrow safety. Value-copy semantics and CoW for `Array` are current provisional behavior; CoW is an implementation strategy, not a universal property to apply to every future type.

**Recommendation — KEEP/ADAPT:** preserve the ownership model and finite stage gates; study Swift's library-facing value ergonomics and Rust's explicit unsafe/FFI boundary; prioritize readable diagnostics for moves, partial initialization, and unsupported borrows. Do not introduce implicit copies to make ownership code compile.

### Errors and control flow

Ashe's explicit `Result`/`throws`/`try` model is more predictable than using exceptions for all failures and more ergonomic than requiring manual `Result` plumbing. Preserve separate semantics for traps, recoverable errors, and cancellation. Rust demonstrates the value of typed results and exhaustive matching; Swift demonstrates concise propagation; Ruby shows the productivity value of exceptions for application flows but not a good fit for deterministic low-level cleanup guarantees.

### Concurrency

Rust exposes multiple runtime choices rather than one language-mandated executor. Swift provides language-level concurrency abstractions but its isolation/sendability model has required significant evolution. Go's goroutines and channels offer easy orchestration but rely on a GC runtime and scheduler. Kotlin's structured coroutine APIs are library/runtime based and fit JVM cancellation conventions. Ashe has a narrow structured taskgroup contract and an IO bridge; the contract in `docs/EXECUTOR_AND_MEMORY_CONTRACTS.md` draws the right boundary between executor authority, scheduler behavior, IO operations, and external providers. This is an architecture direction, not proof that a non-Tokio provider can already substitute successfully.

### Same operation, different surface cost

Ashe's following examples use syntax present in the current parser, but `throws`/typed-error behavior remains limited by existing implementation. Other examples are conventional illustrations and are not proposed Ashe syntax.

```ashe
enum LookupError { case missing(Int) }

fn findUser(id: Int) throws LookupError -> String {
    if id == 7 { return "Ada" }
    throw LookupError.missing(id)
}

fn main() {
    do {
        print(try findUser(7))
    } catch error {
        print(error)
    }
}
```

This uses currently implemented declaration/throws/catch forms (the same structure appears in `examples/v0.2/core_language.ashe`). It does not claim typed catch bindings or a generic string-to-integer parser.

Approximate equivalents:

```rust
fn parse_count(text: &str) -> Result<i64, ParseIntError> { text.parse() }
```

```swift
func parseCount(_ text: String) throws -> Int { try Int(text) ?? 0 }
```

```ruby
def parse_count(text) = Integer(text)
```

The API and error behavior differ; these snippets do not claim equal semantics or benchmark equivalence. Ashe's example is the only one above presented as using its current syntax.

## Design-area comparison

| Area | Rust | Swift | Ruby | Ashe direction and current boundary |
|---|---|---|---|---|
| Inference and declarations | local inference, explicit item signatures in common practice | broad local inference, declaration-oriented APIs | dynamic values and runtime dispatch | static types with inference; functions/structs/enums and a subset of generic functions exist |
| Algebraic data / patterns | enums and exhaustive `match` | enums and `switch` with pattern matching | classes/modules and case equality; no algebraic type guarantee | enums and exhaustive `switch` exist; broader nested/literal/range patterns are deferred |
| Protocols / interfaces | traits, associated types, coherence | protocols, associated types, extensions | duck typing and mixins | static marker/property protocol subset; methods, associated types, extensions and dynamic values are incomplete |
| Generics | monomorphization and trait bounds, complex type system | generic specialization and protocol constraints | usually runtime/dynamic generics | generic functions monomorphize; generic nominal types and broader protocol APIs remain CORE work |
| Nullability | `Option<T>` | `Optional<T>` and optional chaining | `nil` dynamic convention | explicit optional types and `if const`/coalescing in supported forms |
| Errors | typed `Result`, `?`, panic | typed `throws`, `try`, optional errors | exceptions are idiomatic | explicit `Result`, typed `throws`, `try`; catch binding and runtime representation remain bounded |
| Meta-programming | macros, proc macros, const evaluation | macros and compiler synthesis | reflection/metaprogramming | compile-time evaluation/macros are not current features; keep source generation external/bounded unless need proven |
| Interop | C ABI and Rust-specific ecosystem | Apple SDKs and C/ObjC/Swift | C extensions and FFI gems | scalar C and bounded wrappers; LLVM does not confer ABI compatibility |
| Distribution | Cargo and native dependencies | SwiftPM/Xcode/platform frameworks | Ruby runtime/gems | local packages, locked local dependency graph; no remote registry and no stable ABI |
| Debugging | rust-gdb/lldb and DWARF | LLDB/Xcode integration | source-level runtime tooling | line metadata only for supported emitted paths; variable/type metadata and dynamic validation still limited |

## Compilation and execution strategies

| Strategy | Reference examples | Current Ashe status | Recommendation |
|---|---|---|---|
| AOT native | Rust, Swift, Go (native output), Zig | IMPLEMENTED through textual LLVM IR and Clang | KEEP as primary route; portable toolchains and correct debug output remain gates |
| JIT | JVM, CLR, Ruby implementations vary | absent | DEFER; no workload showing cold-start/edit advantage worth a runtime and semantic tier |
| Interpreter | Ruby/Python and test interpreters | no production interpreter | DEFER; an interpreter could help differential tests but adds maintenance; use small reference models in test harnesses first |
| Tiered compilation | JVM/HotSpot | absent | REJECT for current scale; complexity without long-running deployment evidence |
| Incremental compilation | rustc, Blood query/store, IDE compilers | Cargo incrementally builds compiler crates, not Ashe programs | EXPERIMENT only after a real project/edit trace and clean-build equivalence tests |
| Parallel/distributed builds | Bazel and build systems | not a language compiler feature | DEFER; no project-scale evidence yet |
| Monomorphization/static dispatch | Rust, Swift in many generic paths | generic functions monomorphize | KEEP; measure code growth before broader specialization |
| Dynamic dispatch/type erasure | Rust trait objects, Swift existential values, JVM interfaces | limited/not generally implemented | DEFER until protocols and ownership behavior are specified; don't pre-build vtables |

LLVM and Clang are currently implementation choices. Keeping IR/backend modular is useful, but does not mean that Cranelift/MLIR/JIT should be added now. A second execution route must share the same semantic and ownership guarantees and pass the same behavioral conformance suite.

## Interoperability and agent productivity

Current C and Rust interop is not arbitrary library import; Swift has one bounded consumer path; Kotlin/Android is a long-term goal. Future decisions that are difficult to reverse include ownership transfer, allocator pairing, error mapping, callback lifetime, stable ABI policy, async cancellation and target distribution. Those contracts should be written before broadening FFI, but exact struct layout and ABI should remain unfrozen until the stable-language gate.

For agent support, semantic navigation and diagnostics likely have greater immediate payoff than a second grammar: agents can ask for symbols/references/context, receive compiler errors with spans and machine-readable codes, run a focused test, and verify changes. `ashe-query` provides a first, narrow semantic-navigation slice (`symbols` and top-level references). The current AI tokenizer baseline demonstrates that source-character count and token count vary by tokenizer; it does not show that Ashe agents finish tasks more accurately or cheaply. AI-native syntax remains **PLANNED/UNPROVEN**.

## Capabilities and restraint

High-value capabilities already on Ashe's roadmap include methods/protocols, broader borrowing, structured concurrency, package evolution, interoperability, diagnostics, formatter/LSP, and measured incremental tooling. Adding reflection, macros, dependent types, JIT, dynamic dispatch, actors, or a large standard library simply because a reference language has them would add implementation and compatibility cost without evidence of a target user need.

The differentiated opportunity is a compiled language with legible value-oriented code, explicit ownership where it matters, concise recoverable errors, fast native deployment, and a compiler/tooling loop optimized for both people and agents. This is still a potential advantage. It becomes real only with a complete useful subset, diagnostics users can act on, reliable packages/debugging, and reproducible performance against matched alternatives.

## Recommendations and roadmap relation

1. **KEEP** the one-language, one-semantics rule and current staged native pipeline.
2. **ADAPT** Rust ownership APIs with Swift-level value ergonomics and diagnostic design; prove each relaxation with negative tests and ownership/drop evidence.
3. **PREPARE** provider-neutral contracts and conformance suites; do not claim replaceability before another implementation passes them.
4. **EXPERIMENT** only on demonstrated pain points (compile latency, debug experience, agent edit reliability), using existing harnesses.
5. **DEFER** JIT, interpreter, general macro system, dependent types, and alternate production backend.
6. **REJECT** “feature parity” as a planning strategy. The roadmap's scoped slices and no-release implication remain appropriate.

Exact stage mapping and gaps are in [`ROADMAP_GAP_ANALYSIS.md`](ROADMAP_GAP_ANALYSIS.md); benchmark priorities are in [`COMPILER_OPTIMIZATION_OPPORTUNITIES.md`](COMPILER_OPTIMIZATION_OPPORTUNITIES.md).

## Evidence and references

- Ashe source snapshot: `1b88ca44c62417b3aee0ef969d46e9658fd84526`; `docs/STATUS.md`, `docs/ROADMAP.md`, `docs/MEMORY_MODEL.md`, `docs/CONCURRENCY.md`, `docs/EXECUTOR_AND_MEMORY_CONTRACTS.md`.
- Rust Book, ownership: <https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html>; Rust Reference: <https://doc.rust-lang.org/reference/>.
- Swift language book, ARC and concurrency: <https://docs.swift.org/swift-book/documentation/the-swift-programming-language/automaticreferencecounting/> and <https://docs.swift.org/swift-book/documentation/the-swift-programming-language/concurrency/>.
- Ruby documentation: <https://docs.ruby-lang.org/en/>; Ruby GC overview: <https://docs.ruby-lang.org/en/master/GC.html>.
- Go memory model and GC guide: <https://go.dev/ref/mem> and <https://go.dev/doc/gc-guide>.
- Zig language reference: <https://ziglang.org/documentation/master/>.
- Kotlin coroutines guide: <https://kotlinlang.org/docs/coroutines-overview.html>.
- Blood source, commit `36eefb4323b48135d55cbcaa4c0c70e28dd8046a`: <https://github.com/anomalyco/blood/tree/36eefb4323b48135d55cbcaa4c0c70e28dd8046a>.
- Rattle source, commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`: <https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56>.

## Open questions

- Which concrete project profile is Ashe trying to win first: CLI/tools, systems services, mobile modules, or application backends?
- What learning-time and compile-latency targets matter on representative projects?
- Which ownership restrictions cause measured user friction, and which are necessary conservative boundaries?
- What performance evidence is sufficient before describing Ashe as “near Rust” for any domain?

## Phase 2: user evidence, architecture posture and readiness distinctions

**Ashe code baseline:** integrated `origin/main` `1b88ca44c62417b3aee0ef969d46e9658fd84526`. This section uses the evidence register in [`DEVELOPER_PAIN_POINTS.md`](DEVELOPER_PAIN_POINTS.md) to avoid duplicating sources. Survey percentages are not global rankings. Product claims about Blood/Rattle remain separately qualified in their source-specific documents.

### What the developer evidence supports

- **Rust:** employer respondents value correctness and performance, while Rust-specific reports identify slow incremental/clean builds, type-check/IDE pressure, compiler artifact disk use, debugger gaps and interop. This argues for keeping safety while improving the feedback loop; it does not prove that lowering safety constraints would increase adoption.
- **Swift:** public compiler issue/Swift Forums examples show some expression-heavy or dictionary-literal compilation-time problems. They are workload-specific, but they warn Ashe against combining unbounded overload search, inference and large literal expressions without growth limits and diagnostic attribution. Swift proposals are a source of alternatives, not shipped-feature evidence unless status is verified.
- **Ruby:** its value is still low ceremony and expressive APIs; the data gathered here does not rank Ruby features in a modern developer survey. Ashe should test whether familiar readable syntax and concise packages help real tasks while preserving static safety, instead of copying Ruby's runtime dispatch or GC.
- **Go:** official surveys report high satisfaction, simplicity/toolchain/backward-compatibility themes, deployment as valued, and practical pain around libraries/docs, team style consistency and production performance/resource diagnosis. This supports first-party workflow and ecosystem priorities, not a GC or goroutine decision for Ashe.
- **Blood:** the pinned source demonstrates query store, invalidation and deterministic service replacement in an early compiler. The direct transferable idea is testable boundaries and replayable invalidation, not the claim that its ownership is as sound as Rust.
- **Rattle:** the pinned source demonstrates proof obligations/refinement for a constrained IR/backend model. Transfer bounded contracts/translation validation; do not infer end-to-end source correctness or broad performance from formal backend artifacts.

### Architecture posture by future capability

| Capability | “Not implement yet” | “Not design yet” | “Prepare now” | “Reject” | Cost/blocker to revisit |
|---|---|---|---|---|---|
| JIT | Yes | Product/runtime mode specifics can wait | Keep semantics in typed IR; make backend behavior testable when there is a candidate | No | JIT requires in-process code memory, relocation, runtime/lifetime and debug integration. Current textual LLVM/Clang path is process-based. No measured Ashe developer-loop need. |
| MLIR | Yes | Yes, absent concrete dialect consumers | Keep AST/semantics free of LLVM types; current architecture does this | No | High framework/dependency/build and verification cost; one current typed IR and LLVM route do not justify dialects. |
| Incremental compilation | Yes | Full query engine/cache design until edit workload | Source snapshot identity, clean-analysis oracle and phase/invalidation observations; current `Span` is not a cache identity | No | Current parser/analyzer run on snapshots and Analysis maps use spans. AI-7 needs dependency tracking, invalidation, cache safety and memory budget. |
| Macros | Yes | Language hygiene/expansion syntax absent a concrete use case | Deterministic external package/tool generation; source-origin diagnostics if the future macro decision is made | No | Macro expansion reshapes parsing, scopes, hygiene, diagnostics and build security. Existing `ROADMAP.md` defers compiler macros in favor of tools/packages. |
| Persistent IDs | Yes | ID format and matching algorithm | Keep source ranges separate from semantic identity in docs/tests and version query snapshots | No | `Analysis` has public Span-keyed maps; migration reaches semantics, lowering and tools. AI-7 can first decide snapshot-local handles vs persistence. |
| Alternative backend | Yes | API/trait until a second implementation exists | Maintain typed IR and define conformance tests along with a candidate; no interface-only abstraction | No | Backend consumes IR structurally, but runtime/async behavior is LLVM-emitted and `ForeignAbi` is IR-visible. Need behavioral and Debug parity. |

A low-cost preparation is a **contract and test**, not a production plugin layer. The architecture should not freeze a future choice, but it should avoid moving language semantics into LLVM, assigning byte spans as cross-source identities, or baking provider types into public APIs. Existing source/IR/runtime contracts provide some preparation; tests proving replacement remain absent.

### Comparative architecture conclusion

For Ashe at this stage, the minimal long-term architecture is:

1. Frontend-specific syntax/token/CST/source map per representation.
2. A shared AST or normalized language input only when a second frontend exercises the need. Keep spans attached as source provenance, not semantic equality keys across representations.
3. One resolver/type/ownership analysis implementation and one typed IR contract.
4. A narrow IR validator plus conformance/differential tests; add transformation interfaces only when multiple transforms/backends use them.
5. Current LLVM/Clang backend as the single implementation, with an explicit internal IR and no stable ABI claim.
6. A separately documented executor/scheduler/IO provider contract, with no representation-specific path and no implied Tokio dependency.
7. Standard library as source modules under current packaging, with API behavior tests; no stdlib plugin ABI before multiple implementations.

This is a target conditional on real consumers, not a plan to create every listed layer now. A frontend/backend/runtime is only “substitutable” after the same conformance suite passes against two implementations. `cargo metadata` and the code show that frontend dependencies exclude LLVM, the backend depends on `ashe-ir`, and the provider-specific Rust types are concentrated in IO code; they do not prove parser, backend, runtime or stdlib substitution.

### Claims intentionally not made

- No cross-language benchmark rank is inferred from the project surveys or blogs.
- No benchmark superiority is inferred from a selected microbenchmark or community discussion.
- No Rust, Swift, Go, Ruby, Blood or Rattle feature is treated as universally valued from one issue or forum thread.
- No “implemented” status is inferred from a roadmap, a merged design, or a compile-only test. Main code plus behavior evidence is required.
- No second syntax, persistent identity scheme, backend abstraction, JIT or MLIR design is approved by this comparison.

## Phase 3: independent language findings

Code examples and evidence are in section 7 of [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

| Topic | Verdict | Finding |
|---|---|---|
| Do not claim "near Rust" performance | COMPLEMENTED | Checked integer and array loops now match Rust in five small workloads. Strings are 4 times slower. The general claim is still unsupported |
| Preserve ownership forms | COMPLEMENTED | Keep borrows call-scoped as a stated design rule, not a temporary limit |
| Typed errors are an advantage | DISAGREED in part | One exact error type per function does not compose. [SE-0413](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0413-typed-throws.md) prefers untyped errors in most Swift code |
| `LookupError` example uses current syntax | CONFIRMED | It ran and printed `Ada` |
| Ease of use comes from consistent APIs | CONFIRMED | Missing text and nested-mutation operations are the visible gap |
| Resource types | NEW FINDING | Every source type except `Future` is copyable, so `own` protects little yet |
| Unary minus | NEW FINDING | `-a * 2` means `-(a * 2)` and can trap when the true result fits |

Decisions for the owner, from most to least expensive to delay: error conversion, unary minus, resource types. Nothing here approves a syntax change.

## Phase 4: corrections and proposals

- **Resource types.** The Phase 3 statement that `own` protects little is QUESTIONED and corrected. `own` consumes any value, so using it twice is rejected. A copy made beforehand, or a forgotten `close`, is still accepted.
- **Unary minus.** Binding tighter never changes a printed result; it only changes which edge cases trap. Checked for all 8-bit pairs.
  - **Correction (2026-12-27).** This is wrong when the sign follows `*` or `/`: `12 / -2 * 3` prints `-2` today and would print `-18`. The 8-bit check covered only a leading sign. See [`A1_UNARY_PRECEDENCE_SPEC.md`](A1_UNARY_PRECEDENCE_SPEC.md#51-correction-to-earlier-research).
- **Errors.** The obstacle to conversion is that errors are passed as text. A typed error value comes first.

Comparisons, hypothetical syntax, and minimum scope are in section 16 of [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md). Nothing there is approved.
