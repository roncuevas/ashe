# Core Language II: architectural audit and plan (CORE-0)

Status: **design decisions approved by the owner** (recorded in [§13](#13-decisions-pending-from-the-owner)). This document changes no functional code. CORE-1 was authorized after this approval (see [§14](#14-core-1-proposal)).

Scope notes from the owner's approval:

- Decision 14 is closed: every existing operator and its semantic equivalence is kept (`??`/`otherwise`, `||`/`or`).
- The Ashe Source, Compact, Semantic, and Context architecture is deferred to a later stage. No additional lexers, compact representations, or AI-agent tooling are part of Core Language II. The language core keeps the possibility of adding them later.

Baseline: `origin/main` at `3066814` (`docs(io2.5): close frame lookup integration (#52)`).
Scope boundary: this line does not touch the concurrent runtime, wake sink, Tokio bridge, IO2.5-D, networking, Reqwest, Axum, I/O benchmarks, or other worktrees.

Goal: evolve Ashe's core so that real applications can be written without workarounds: generic nominal types, protocol methods, `Self`, `Set<T>`, `Dictionary<K, V>`, typed errors, fixed-width numerics, bytes, closures, iterators, and the surrounding ownership rules, while keeping the confirmed identity of the language.

Identity constraints (kept, not reopened here): `fn`; `const`/`var`; no `let`; `switch` with `case PATTERN:` and `default:`; no `=>`; no second `match`; no mandatory semicolons; ownership through `own`, `borrow`, `borrow mutable`, `copy`; inferred lifetimes whenever viable; mandatory safety in every profile; `??`, `otherwise`, `||` and `or` are kept until an explicit later decision.

---

## 1. Real state audit

### 1.1 Method

1. Read the governing documents (`AGENTS.md`, `ROADMAP.md`, `STATUS.md`, `OPEN_QUESTIONS.md`, `LANGUAGE_OVERVIEW.md`, `SYNTAX.md`, `SEMANTICS.md`, `MEMORY_MODEL.md`, `CONCURRENCY.md`, `INTEROPERABILITY.md`).
2. Read the frontend definitions at `origin/main`: lexer keyword table (`crates/ashe-lexer/src/lexer.rs:161-200`), AST (`crates/ashe-ast/src/lib.rs`), semantic `Type` enum (`crates/ashe-semantics/src/lib.rs:22-43`), IR `Type` enum (`crates/ashe-ir/src/lib.rs:172-191`), builtin-name tables (`crates/ashe-semantics/src/analyzer/declarations.rs:46-136`), and type resolution (`crates/ashe-semantics/src/analyzer/types.rs:102-160`).
3. Built `ashe` from `origin/main` (`cargo build -p ashe-cli`, Clang 22.1.8, Rust 1.99.1) and ran small probe programs through `ashe check` and `ashe run`. Probe results are in [Appendix A](#appendix-a-probe-results). A feature counts as implemented only when a probe passes, not when a document describes it.

### 1.2 Status legend

| Tag | Meaning |
| --- | --- |
| **I** | Implemented and probed |
| **P** | Partial: a documented subset exists |
| **A** | Approved design, not implemented |
| **Pr** | Proposal, not approved |
| **D** | Pending a decision |
| **X** | Absent: rejected by the lexer, parser, or semantics |

### 1.3 Findings that correct or qualify the documents

Several documents describe things as pending or as present in ways that the code does not confirm. Each finding below was checked against the probes.

- **Ownership modes on parameters are implemented.** `SYNTAX.md:168` says "Parameter ownership forms are not implemented yet". A probe with `borrow mutable Array<Int>` and `own Array<Int>` parameters runs correctly (Appendix A, `ownership_params`). `AGENTS.md` and `MEMORY_MODEL.md` already describe them as implemented. `SYNTAX.md:168` is stale.
- **Closures appear as valid syntax but are not implemented.** `SYNTAX.md:247-253` shows `values.map { value in value * 2 }` and `values.map { $0 * 3 }` in a section that does not mark them as proposals. The parser rejects the first form with `expected an expression, found LeftBrace`. The section should be labeled as a proposal.
- **`LANGUAGE_OVERVIEW.md` already marks `Set` and `Dictionary` as design sketches,** and that is accurate. The audit confirms they are absent.
- **Typed `throws` exists, typed catch does not.** `throws MyError` with an enum error type is implemented (`SEMANTICS.md:3`). The catch binding is untyped and receives rendered text (`STATUS.md:89`, `SYNTAX.md:276`). The two statements are both correct and describe different features.
- **`Std.Collections` is two functions** (`crates/ashe-cli/std/Collections.ashe`, 10 lines): `isEmpty` and `first`, both over `Array<T>`. The bundled-standard-library mechanism works, but it does not yet provide any collection type.

### 1.4 Architectural observations

These are not bugs, but each one raises the cost of every feature in §11.

- **Builtin names are duplicated.** The list of reserved type names appears three times (`declarations.rs:46-62`, `89-105`, `120-136`). Adding a builtin requires editing all three.
- **`Result` is special-cased by name.** `types.rs:123-132` resolves `Result` with two arguments by name, and `declarations.rs` registers it as a builtin enum. A user-declared generic `Result` cannot exist until generic nominal enums exist.
- **Protocols are matched by string.** `Equatable` and `Copyable` are compared as strings in at least five places (`protocols.rs:125-126`, `declarations.rs:6`, `declarations.rs:240-292`, `signatures.rs:87-241`, `statement_bindings.rs:16`). A new protocol such as `Hashable` multiplies those comparisons.
- **Nominal types take no arguments.** `Type::Struct(String)` and `Type::Enum(String)` (`semantics/lib.rs:36-37`) have no type arguments. Generic functions are already monomorphized through `Analysis::generic_instances` (`semantics/lib.rs:54`), so the mechanism exists for functions but not for types.
- **Two `Type` enums must change together.** The semantic `Type` (`semantics/lib.rs:22`) and the IR `Type` (`ir/lib.rs:172`) mirror each other, and both are shared with the IO line (which added `Future`). Changes to them should be sequenced with that line.
- **Expression and statement enums are closed.** `ExpressionKind` (`ast/lib.rs:626-672`) and `Statement` (`ast/lib.rs:506-582`) have no variants for closures, switch expressions, or `defer`. Adding a variant touches the parser, semantics, IR lowering, and every exhaustive match downstream.
- **The lexer discards comments.** Comment skipping (`lexer.rs:362`, `397`) produces no tokens, so a formatter cannot round-trip source without a trivia-preserving token stream.
- **Places are limited to variables and aggregate members.** The diagnostic `assignment target must be a variable or an aggregate member` is produced for `b.items[0] = 9` (probe `field_index_write`). This is the root of the collection dependency analyzed in §4.

---

## 2. Feature matrix

| # | Feature | Tag | Evidence | Notes |
| --- | --- | --- | --- | --- |
| 1 | Non-generic `struct` and `enum` | I | SYNTAX §Structs, §Enums; `enum_switch` | Payload enums and tuples implemented |
| 2 | Generic `struct<T>` / `enum<T>` | X | `generic_struct`, `generic_enum` rejected by parser | `StructDecl`, `EnumDecl` have no type parameters (`ast/lib.rs:394-416`) |
| 3 | Generic functions with constraints | I | `generic_fn`; SYNTAX §Protocol requirements | Monomorphized (`Analysis::generic_instances`) |
| 4 | `Result<T, E>` | P | `checked` (checkedAdd + switch) runs | Builtin name only; not user-generalizable (`types.rs:123`) |
| 5 | Protocol property requirements (get-only) | I | SYNTAX §Protocol requirements | Empty markers and `var … { get }` |
| 6 | Protocol method requirements | X | `protocol_method`: "expected `var` property requirement, found Fn" | |
| 7 | `Self` | X | No token or AST node | |
| 8 | `extension` | X | `extension_decl`: "expected a declaration" | No keyword in lexer |
| 9 | Coherence of implementations | X | Depends on extensions | |
| 10 | Associated types | X | No AST node | |
| 11 | Static dispatch | I | Generic function monomorphization | Only for functions |
| 12 | Dynamic dispatch / protocol values | X | SYNTAX: "not implemented" | |
| 13 | `Equatable` | I | `equatable_eq` checks; primitives automatic, structs/enums opt in | `declarations.rs:279-292` |
| 14 | `Hashable` | X | `hashable`: "protocol `Hashable` is not available" | |
| 15 | `Set<T>` | X | `set_lit`: "unknown type `Set`" | |
| 16 | `Dictionary<K, V>` | X | `dict_lit`: parser rejects `[1: "Aaron"]` | |
| 17 | `Array<T>` | P | Literal, `count`, subscript read/write, `append`, `checkedAt` (SYNTAX §Arrays) | No iteration protocol; no nested place writes (`field_index_write`) |
| 18 | `throws E` with enum `E` | I | `typed_throws` checks | One error type per function |
| 19 | Typed catch binding | X | STATUS.md:89 | Binding is rendered text |
| 20 | Generic error types | X | Requires #2 | |
| 21 | `Int`, `Float64` | I | Numeric sections; probes | `Float` alias |
| 22 | `Int8…Int64`, `UInt8…UInt64`, `UInt` | X | `uint8`: "unknown type `UInt8`"; IR `Type` has none | |
| 23 | `Float32` | X | `float32`: "unknown type `Float32`" | |
| 24 | `Bytes` | X (by design) | V0.8_A_DATA_BOUNDARY.md:29; V0.9_IO0_PROVIDER_CONTRACT.md:73 | Explicitly excluded from public surface so far |
| 25 | Closures | X | `closure`, `map_closure` rejected | SYNTAX §Closures is a sketch |
| 26 | Closure capture rules | D | MEMORY_MODEL.md:123 "not yet decided" | Task captures are analyzed (`Analysis::task_captures`) |
| 27 | Iteration | P | `for_in` runs for arrays and strings; ranges (`range_half`) | No `Iterator` protocol |
| 28 | Borrowing of fields/elements (mutation) | X | `field_index_write`, `borrow_mut_field` rejected | Whole-local borrows implemented (`ownership_params`) |
| 29 | Partial moves | D | OPEN_QUESTIONS #5 | |
| 30 | Inferred lifetimes | I | OPEN_QUESTIONS #13: call-scoped, no escape | Keep |
| 31 | `defer` | X | `defer_stmt`: rejected | |
| 32 | `deinit` | X | No keyword | Depends on a decision on reference types |
| 33 | Deterministic cleanup of owned values | I | OWNERSHIP_AUDIT.md | Lexical exits, returns, `try` routes |
| 34 | `switch` statement over enums | I | `enum_switch` | Exhaustive; `default:` and `case _:` |
| 35 | `switch` over `Int`/`String` literals | X | `switch_stmt`, `str_switch`: "expected `.` before switch case" | SYNTAX: literal patterns are future work |
| 36 | `switch` expression | X | `switch_expr` rejected | |
| 37 | Advanced patterns | P | Payload binding, `_`, tuple destructuring | Nested, literal, range patterns deferred (SYNTAX:101) |
| 38 | `comptime` | X | No keyword | |
| 39 | Value generics | X | Requires #2 | |
| 40 | Formatter | X | `ashe --help`: no `fmt` command | Blocked by comment discarding |
| 41 | Incremental tooling | X | None | |
| 42 | Optional chaining `?.` | X | `optional_chain` rejected | Listed as planned (LANGUAGE_OVERVIEW) |
| 43 | `??` / `otherwise` | I | Documented equivalence (SYNTAX §Optionals) | Keep both |
| 44 | `||` / `or` | I | `alias_ops` reaches type checking | Keep both |
| 45 | `%` (remainder) | X | `modulo`: "unexpected character `%`" | Division traps are implemented |
| 46 | Methods on user `struct` | X | `user_method`: "expected `}` after struct fields, found Fn" | Built-in `Array` methods are special-cased |
| 47 | Parameter ownership modes | I | `ownership_params` | SYNTAX.md:168 is stale |
| 48 | Argument labels | I | ARGUMENT_LABELS.md | Overload resolution pending |
| 49 | `typealias` | I | `TypeAliasDecl` | |
| 50 | Bundled `Std` modules | P | `crates/ashe-cli/std/*.ashe` | Functions only; no types |
| 51 | `async`/`await`, `taskgroup`, `Future` | I | ROADMAP v0.4/v0.9 | Owned by the IO line; not changed here |

---

## 3. Research with primary sources

Each row gives the problem solved, the mechanism used by the reference language, what Ashe can reuse, the cost, the risk, and the alternative that seems appropriate. Sources are linked in [Appendix B](#appendix-b-sources). Where a source could not be read directly, this is stated.

### 3.1 Generic nominal types and monomorphization

- **Problem:** reusable containers (`Set<T>`, `Dictionary<K, V>`) and generalized `Result<T, E>` without copying code.
- **Rust:** monomorphization; each instantiation is a separate function and type.
- **Go:** GC-shape stenciling with runtime dictionaries (Go 1.18 design). Code is generated once per GC shape and dictionaries carry type-specific operations. Trade-off stated by the Go team: stenciling gives better runtime performance at the cost of larger binaries and slower compiles.
- **Swift:** generic code is specialized in optimized builds, with a generic fallback.
- **Reuse in Ashe:** `Analysis::generic_instances` and `specialized_generic_call_targets` already monomorphize functions. Extending the same key to nominal types reuses that path.
- **Cost:** compile time and binary size grow with the number of instantiations. Ashe has no cross-module dictionary machinery; monomorphization avoids introducing it.
- **Risk:** recursive generic types (`struct Node<T> { next: Node<T>? }`) need an explicit rule. The existing rejection of recursive inline layouts (SYNTAX §Enums) must still apply.
- **Recommendation:** monomorphization only. Dictionary passing is not justified while every instantiation is known at compile time.

### 3.2 Protocol methods, `Self`, extensions, coherence, associated types

- **Problem:** `Hashable` needs a method (`hash(into:)`), and collections need `Self`-typed operations.
- **Rust:** traits with method requirements, `Self`, associated types, and coherence (orphan rule). Impl blocks are local to the trait or type.
- **Swift:** protocols with method requirements, `Self`, associated types, and protocol extensions. `Hashable` is declared as inheriting `Equatable`; conforming types implement `hash(into:)`, and the components hashed must match the components compared by `==` ([Hashable](https://developer.apple.com/documentation/swift/hashable)).
- **Zig:** no traits; generic behavior comes from compile-time duck typing ([Zig docs](https://ziglang.org/documentation/master), section not readable in this pass).
- **Mojo:** traits and struct conformance; argument conventions `read`, `mut`, `var` ([Mojo ownership](https://docs.modular.com/mojo/manual/values/ownership)).
- **Reuse:** protocol property requirements already type-check and are verified against stored fields. Method requirements can reuse the same conformance check, with the method signature compared in place of the field type. Static dispatch already comes from monomorphization.
- **Recommendation:**
  - Method requirements and conformance checking first, with static dispatch only.
  - `Self` as a type alias for the conforming type inside protocol and conformance bodies.
  - Methods declared inside `struct`/`enum` bodies before `extension`, because bodies avoid the coherence question entirely.
  - Associated types after closures and iteration are designed, because `Iterator.Item` is the main consumer.
  - No protocol values until a separate decision on dynamic dispatch and its cost.

### 3.3 `Hashable` and `Equatable`

- **Problem:** hash tables require a deterministic hash consistent with equality.
- **Rust:** the `Hash` contract is `k1 == k2` implies `hash(k1) == hash(k2)`; violating it is a logic error. Derived impls satisfy it automatically ([Hash](https://doc.rust-lang.org/std/hash/trait.Hash.html)). A key must not change its hash or equality while in a map.
- **Swift:** `Hashable` refines `Equatable`; `hash(into:)` must feed the same components compared by `==` ([Hashable](https://developer.apple.com/documentation/swift/hashable)).
- **Reuse:** `Equatable` already has structural derivation (`declarations.rs:279-292`). Hashing can follow the same path: derive for structs and enums whose fields are all `Hashable`, and provide built-in hashing for primitives.
- **Cost:** a hashing primitive in the C runtime or the compiler. A deterministic algorithm helps tests and benchmarks. Randomized seeding protects against hash-flooding but makes iteration order differ between runs unless iteration order is defined separately.
- **Risk:** user-written `hash(into:)` that disagrees with `==` silently breaks dictionaries. Derivation removes this risk for the default case.
- **Recommendation:** derived `Hashable` first; user-written `hash(into:)` only after derivation is stable. Iteration order of `Dictionary` and `Set` is unspecified in v1, and tests must not depend on it.

### 3.4 `Set<T>` and `Dictionary<K, V>`

- **Problem:** core collections for applications.
- **Swift:** value-semantic collections with copy-on-write; `Dictionary` and `Set` require `Hashable` keys ([Hashable](https://developer.apple.com/documentation/swift/hashable)).
- **Rust:** `HashSet` and `HashMap` are library types over `Hash` and `Eq`, with the hasher as a parameter.
- **Ashe reuse:** `Array<T>` already has value semantics, CoW, and append growth (MEMORY_MODEL §Provisional collection direction). `Std.Collections` shows that library code over `Array` is an accepted pattern.
- **Intermediate option:** `Set<T: Equatable>` over an `Array<T>` with linear search is possible once generic nominal types exist and does not require `Hashable`. It is O(n) and should be documented as such, not as a hash set.
- **Cost of hash tables in Ashe:** a table of `Array<Bucket>` needs in-place element and field updates. Probes show this is currently rejected (`field_index_write`). Without that capability, each update through a local copy would detach the storage. This is an inference from the CoW rules and must be measured before CORE-5 is accepted.
- **Recommendation:** implement `Set` and `Dictionary` as ordinary generic Ashe library types. Do not add compiler-builtin collection types. Their hash-table internals should use `Array`, which keeps the compiler surface small.

### 3.5 Typed errors and typed catch

- **Problem:** callers should know which error values can escape a `do`.
- **Swift:** SE-0413 adds typed `throws` with a concrete error type and says that untyped `throws` remains the default for most code. Its status in a given toolchain should be checked before citing ([SE-0413](https://github.com/apple/swift-evolution/blob/main/proposals/0413-typed-throws.md)).
- **Zig:** error sets are first-class types merged with `||`; functions may infer their error set, and recursive functions with inferred sets are a known problem ([ziglang issue #2971](https://github.com/ziglang/zig/issues/2971)).
- **Rust:** `Result<T, E>` with `?`; error type is part of the signature.
- **Ashe reuse:** each function already declares one enum error type (`SEMANTICS.md:3`), so the catch binding can receive that exact type without a union.
- **Risk:** a `do` block that calls two functions with different error enums needs a rule. Options: reject, or require a catch per effect. The v0.4 design already rejects distinct escaping task error types without a union (OPEN_QUESTIONS, v0.4 section). The same rule should apply to `do`.
- **Recommendation:** typed catch as a type inference rule, not new syntax: `catch error` has the declared error type when one effect exists. Reject ambiguous blocks. Union or error-aggregation types remain pending.

### 3.6 Fixed-width numerics and bytes

- **Problem:** binary protocols, file formats, networking, and FFI need exact widths. The language currently has only `Int` and `Float64`.
- **Swift and Rust:** fixed-width integer types with checked, wrapping, and saturating operations. Conversion between widths is explicit.
- **Zig:** arbitrary-width integers as a first-class type; not recommended for Ashe v1 because it expands the IR surface.
- **Ashe reuse:** checked arithmetic (`checkedAdd` and related) and the `ConversionError` builtin already exist, so conversion failures have a type. Division and overflow traps are implemented for `Int` and can be parameterized by width.
- **Bytes:** `typealias Bytes = Array<UInt8>` or a bundled `struct Bytes` over `Array<UInt8>`. This requires no new compiler type once `UInt8` exists. The V0.8 and V0.9 documents currently exclude a public `Bytes`; that exclusion must be revisited with the IO line before it changes (see §15).
- **Float32:** IEEE binary32 in LLVM; formatting rules for shortest round-trip output must be specified before printing is enabled.
- **Recommendation:** fixed-width integers as compiler primitives (the minimal set that Bytes needs first), `Bytes` as a library over `Array<UInt8>`.

### 3.7 Closures and captures

- **Problem:** higher-order functions (`map`, `filter`), callbacks, and later lazy iterators.
- **Rust:** closures are anonymous types implementing `Fn`, `FnMut`, or `FnOnce` according to how they use their captures. Closures capture by reference when possible, and `move` forces capture by value. Edition 2021 captures disjoint fields rather than whole variables ([Closure types](https://doc.rust-lang.org/reference/types/closure.html), [Edition guide](https://doc.rust-lang.org/edition-guide/rust-2021/disjoint-capture-in-closures.html)).
- **Mojo:** argument conventions define how captured or passed values are borrowed; closures are part of the ownership model ([Mojo ownership](https://docs.modular.com/mojo/manual/values/ownership)).
- **Go:** closures capture by reference and escape to the heap as needed; this requires GC and is not an option for Ashe.
- **Ashe reuse:** task captures are already analyzed (`Analysis::task_captures`), and ownership transfer is inferred from `own` signatures. The capture analysis for tasks is a starting point, not a complete design.
- **Cost:** a function type in the semantic and IR `Type` enums, a closure environment layout, and an ABI for calling it.
- **Risk:** closures that outlive their captures. Ashe's inferred lifetimes are call-scoped and cannot escape, which prevents this for borrowing captures. Owned captures require an explicit move rule.
- **Recommendation:** two stages. First, non-capturing function values (a plain function pointer type). Second, capturing closures whose default capture is by value copy or `own`, with borrowing captures allowed only within the call. This matches the existing call-scoped borrow model and avoids inventing lifetimes.

### 3.8 Iterators

- **Problem:** one protocol that `for`, `map`, and `filter` can all use.
- **Rust:** `Iterator` with an associated `Item` type; adapters are generic over closures.
- **Swift:** `IteratorProtocol` with `associatedtype Element`.
- **Reuse:** `for` over ranges, arrays, and strings is implemented (`for_in`, `range_half`). The loop lowering can be generalized behind a protocol later.
- **Recommendation:** no `Iterator` protocol until associated types (§3.2) and closures (§3.7) exist. Until then, `for` stays a built-in over the three supported collection kinds.

### 3.9 `defer`, `deinit`, cleanup

- **Problem:** run cleanup on every exit path.
- **Swift:** `defer` runs at scope exit in reverse order of declaration. The Swift compiler's test suite rejects control transfer (`return`, `break`) inside a `defer` body ([defer tests](https://sources.debian.org/src/swiftlang/6.1.3-1/swift/test/stmt/defer.swift)). The official book's wording was not readable in this pass.
- **Rust:** no `defer`; cleanup uses `Drop` and RAII. Scope-based destruction is the model Ashe already uses.
- **Reuse:** deterministic cleanup on lexical exits, returns, loop exits, and `try` routes is implemented (OWNERSHIP_AUDIT, MEMORY_MODEL). `defer` should lower to the same exit edges, so no new cleanup machinery is needed.
- **Risk:** `defer` combined with `try`, `throw`, and task suspension. Ashe must decide whether `defer` bodies may `await`.
- **Recommendation:** `defer` as a statement lowered onto existing exit edges, with `return`, `break`, `continue`, `throw`, and `await` rejected inside its body in v1. `deinit` waits for the reference-type decision (OPEN_QUESTIONS #11).

### 3.10 `switch` as an expression and advanced patterns

- **Problem:** a single value from a multi-branch decision without temporary `var` bindings.
- **Rust:** `match` as an expression with exhaustive checks and nested, literal, range, and guard patterns.
- **Swift:** `switch` as an expression since Swift 5.9 with single-expression branches.
- **Ashe constraints:** no `=>`, no second `match`, and `case PATTERN:` must remain the only branch form.
- **Reuse:** exhaustiveness checking and payload binding exist for `switch` statements.
- **Recommendation:** `switch` expression with the same `case PATTERN:` branches, where each branch is one expression followed by the next `case` or the closing `}`. Literal and range patterns follow in a separate stage, after the equality rules for primitive payloads are settled.

### 3.11 Comptime and value generics

- **Problem:** fixed-size tables, compile-time configuration, and generic code parameterized by values.
- **Zig:** `comptime` parameters and types as values; general compile-time evaluation ([Zig docs](https://ziglang.org/documentation/master), section not readable in this pass; overview at [kristoff.it](https://kristoff.it/blog/what-is-zig-comptime/)).
- **Reuse:** immutable `const` and monomorphization. Value generics would extend the same key (§3.1).
- **Recommendation:** not in this line. Value generics only after generic nominal types, and only for integer constants. Full `comptime` requires its own design, as ROADMAP already states.

### 3.12 Formatter and tooling

- **Problem:** consistent source output and agent-friendly canonical forms.
- **Reuse:** a formatter needs a token stream that keeps comments and whitespace trivia. The current lexer discards comments (`lexer.rs:362`, `397`).
- **Recommendation:** lexer trivia preservation as a prerequisite, and the formatter after the syntax of CORE-3 through CORE-7 stabilizes. Formatting a moving grammar produces churn.

### 3.13 Ownership and mutation places

- **Problem:** mutating a field or an element of a field, and borrowing it across a call.
- **Rust:** place expressions with two-phase borrows and disjoint field borrows.
- **Mojo:** `mut` argument conventions with exclusive access enforcement ([Mojo ownership](https://docs.modular.com/mojo/manual/values/ownership)).
- **Ashe:** field assignment is implemented for `var` roots (`point.x = 3`). Nested places (`b.items[0] = 9`) and borrowed field mutation are rejected (probes). `borrow mutable` works for whole locals.
- **Recommendation:** two sub-steps. CORE-10a: nested place assignment on `var` roots, which extends the existing aggregate-member rule without borrowing. CORE-10b: field places through `borrow mutable` parameters, under the existing overlapping-argument diagnostics.

### 3.14 Research gaps

Ruby and Nim were not researched in this pass. Their relevant points (Ruby: block ergonomics and method-call syntax; Nim: generics, templates, and the `case` expression) should be added before CORE-7 and CORE-8 are approved. This document does not claim their positions.

---

## 4. Dependency graph

Evidence from probes and from the existing code determines the arrows. "Hard" means the feature cannot be built without the prerequisite; "soft" means the prerequisite improves the result or performance.

```
[CORE-1 builtin/protocol registry]  (refactor, no behavior change)
        │ hard: every builtin added below uses it
        ▼
[CORE-2 fixed-width integers] ──hard──▶ [Bytes = Array<UInt8>]
        │
        ▼
[CORE-3 generic struct/enum]  ──hard──▶ [Set<T: Equatable> (linear)]
        │                       ──hard──▶ [generic Result in Ashe prelude]
        │                                        │ soft
        │                                        ▼
        │                               [typed catch inference] (independent of generics, see §3.5)
        ▼
[CORE-4 methods, Self, static method requirements]
        │ hard
        ▼
[CORE-5 Hashable (derived) ──hard──▶ Set<T: Hashable>, Dictionary<K, V>]
        │ soft for performance: CORE-10 (nested places) before in-place updates
        ▼
[CORE-6 switch expression]            independent of CORE-3..5
[CORE-7 literal and range patterns]   after CORE-6; needs primitive equality
[CORE-8 closures]  (non-capturing, then capturing)
        │ hard: generic higher-order functions need CORE-3 and function types
        ▼
[CORE-9 associated types + Iterator protocol]  ──hard──▶ map/filter adapters
[CORE-10 nested places (10a var roots, 10b borrowed params)]  soft for CORE-5
[CORE-11 defer]                        independent; lowers to existing exit edges
[Later] deinit (needs reference-type decision), comptime/value generics, formatter
```

Evidence for the main claims:

- **Generic types before `Set` and `Dictionary`:** `struct Box<T>` is rejected (`generic_struct`), and there is no collection type to extend (`set_lit`, `dict_lit`).
- **`Hashable` before hashed collections:** the probe `hashable` confirms it is absent. A linear `Set<T: Equatable>` does not need it, so `Hashable` is not required for the first `Set`. This avoids an unnecessary dependency.
- **Numerics before `Bytes`:** `UInt8` is unknown (`uint8`); `Bytes` cannot name its element type otherwise.
- **Closures before functional APIs:** `values.map { … }` is rejected (`map_closure`).
- **Borrowing before efficient mutable collections (soft):** nested writes are rejected (`field_index_write`, `borrow_mut_field`). Correctness is preserved by CoW, but performance depends on updating storage in place. This must be measured in CORE-5 before the dependency is made hard.
- **Methods before `Hashable`:** `hash(into:)` is a method requirement, and the probe `protocol_method` confirms that method requirements are not parsed.

What is **not** a prerequisite, to avoid imposing unnecessary dependencies:

- Closures are not needed for `Set` or `Dictionary`.
- Associated types are not needed for `Set<T: Equatable>`.
- Borrowing of fields is not needed for correctness of any collection.
- `defer` and `switch` expressions are not needed by any collection.

---

## 5. Architectural alternatives

| Decision | Options | Recommended | Reason |
| --- | --- | --- | --- |
| Generic nominal types | (a) monomorphization; (b) dictionary passing; (c) type erasure with boxing | (a) | Every instantiation is known at compile time; reuses `generic_instances`; no runtime type metadata |
| `Hashable` | (a) derived only; (b) user `hash(into:)` only; (c) both from start | (a) then (c) | Derivation removes the disagreement risk for the common case (Rust derive, Swift synthesis) |
| `Set`/`Dictionary` | (a) compiler builtins; (b) Ashe library over `Array` | (b) | Keeps builtins minimal; the existing `Std` mechanism is sufficient; internals reuse CoW arrays |
| `Bytes` | (a) builtin type; (b) `typealias` over `Array<UInt8>`; (c) bundled `struct` | (b) first, then (c) if a distinct type is needed | No new compiler type; can be promoted later without breaking code that uses `Array<UInt8>` |
| Typed catch | (a) new syntax `catch e: E`; (b) inference from the single declared error type; (c) union types | (b) | No new syntax; exact because one enum type per function is already enforced |
| Closures | (a) full capturing closures first; (b) non-capturing function values first, then capturing | (b) | Smaller ABI and ownership surface; capturing closures reuse the call-scoped borrow model |
| `switch` expression | (a) new keyword form; (b) `switch` in expression position with `case PATTERN:` | (b) | Keeps the single `switch` identity; no second `match` |
| `defer` | (a) allowed everywhere; (b) rejected inside `return`/`throw`/`await` | (b) | Avoids ordering questions with suspension and error routes; matches the reference rule in §3.9 |
| Method syntax | (a) `fn` inside struct body; (b) `extension` first | (a) | Avoids coherence; `extension` follows once coherence is decided |
| Remainder `%` | (a) add with trap semantics; (b) add with checked variant only | (a) plus `checkedRemainder` | Same trap rule as division; the checked variant mirrors `checkedDivide` |

---

## 6. Ashe syntax examples (proposals, not accepted)

These examples are illustrative. They are not implemented and must not be used as documentation until a stage approves them.

**Generic nominal types (CORE-3):**

```ashe
struct Box<T> {
    value: T
}

enum Maybe<T> {
    case some(T)
    case none
}

const box = Box(value: 3)
```

**Protocol methods, `Self`, derived `Hashable` (CORE-4, CORE-5):**

```ashe
protocol Hashable: Equatable {
    fn hash(into hasher: borrow mutable Hasher)
}

struct Point: Hashable {
    x: Int
    y: Int
}

fn same<T: Equatable>(left: T, right: T) -> Bool {
    return left == right
}
```

The external label `into` follows ARGUMENT_LABELS.md. `Hasher` is an internal primitive, not part of v1's public surface until decided.

**Set and Dictionary (CORE-5):**

```ashe
const tags: Set<String> = ["swift", "rust"]
const users: Dictionary<Int, String> = [1: "Aaron", 2: "Alex"]
```

Empty literals (`[]` for `Set`, `[:]` for `Dictionary`) need a decision (§13). The parser currently treats `[` as an array literal, so the type annotation must select the literal kind.

**Typed catch by inference (CORE-2 or CORE-3, §3.5):**

```ashe
enum ParseError {
    case empty
    case invalid
}

fn parse(text: String) throws ParseError -> Int {
    if text.count == 0 {
        throw ParseError.empty
    }
    return 1
}

fn main() {
    do {
        print(try parse(""))
    } catch error {
        switch error {
        case .empty: print("empty")
        case .invalid: print("invalid")
        }
    }
}
```

`error` has type `ParseError` because `parse` is the single effect of the `do` block.

**`switch` expression (CORE-6):**

```ashe
const label = switch light {
    case .red: "stop"
    default: "go"
}
```

**Closures (CORE-8, stage 1 is non-capturing):**

```ashe
const doubled = values.map({ (value: Int) -> Int in value * 2 })
```

Stage 2 would add captures under the call-scoped borrow model. The sketch in `SYNTAX.md` (`{ value in … }`, `$0`) is not adopted: the `$0` shorthand is harder to read for both humans and agents, and that trade-off needs an owner decision.

**`defer` (CORE-11):**

```ashe
fn write(path: String) {
    const file = open(path)
    defer { close(file) }
    write_all(file)
}
```

**Remainder (CORE-1 or CORE-2):**

```ashe
const parity = value % 2
```

Traps like division for a zero divisor; `checkedRemainder` returns `Result`.

---

## 7. Impact on ownership and safety

- **Generic types:** each instantiation is checked as an ordinary type, so the ownership rules apply unchanged. `T: Copyable` constraints keep the copy rules (`copy` parameters, `Copyable` structural check).
- **Protocol methods:** `borrow` and `borrow mutable` receivers follow the existing parameter modes. `self` is a parameter, not a new ownership form.
- **Hashable:** no unsafe code. The safety risk is a user-written `hash(into:)` inconsistent with `==`, which derivation avoids by default.
- **Set and Dictionary as Ashe library:** no new ownership forms. CoW keeps value semantics; the risk is performance, not safety.
- **Typed catch:** no new effects; the rule narrows what a catch can see.
- **Fixed-width integers:** every width needs trap rules in every profile. Wrapping and saturating variants must be explicit, as already required (OPEN_QUESTIONS #1 confirmed rules).
- **Closures:** the main safety surface. Stage 1 avoids captures entirely. Stage 2 must show that a captured borrow cannot outlive the call, and that owned captures are moved exactly once.
- **Nested places (CORE-10):** writing through a place must keep exclusive access. The existing overlapping-argument diagnostic must cover `borrow mutable` field paths.
- **`defer`:** rejecting control transfer inside the body prevents cleanup from changing control flow.
- **Lifetimes:** no change. Inferred, call-scoped; no stored references.

---

## 8. Impact on ABI, IR and LLVM

- **IR `Type` and semantic `Type`:** each new type (`UInt8`, `Int32`, `Float32`, function types, generic instances) is added to both enums. The IO line already added `Future`; changes must be sequenced (§15).
- **Layout:** generic instances are concrete structs or enums. Existing struct and enum layout rules apply per instance. Recursive inline layouts stay rejected.
- **Fixed-width integers:** LLVM `i8`, `i16`, `i32`, `i64` and `float`. The existing C-boundary mapping (`Int`/`Float64` to `int64_t`/`double`, SYNTAX/INTEROPERABILITY) does not change; new widths need explicit mappings and an ABI decision before FFI exposure.
- **Function types:** a function value is a pointer for stage 1. Calling convention is the existing one; no new ABI for stage 1. Stage 2 (captures) needs an environment layout and a documented calling convention. It is not an approved C ABI.
- **Labels:** erased during typed-IR lowering (ARGUMENT_LABELS), so they do not change IR or LLVM.
- **Switch expression and `defer`:** lowered to existing blocks and exit edges. No new LLVM intrinsics are required.
- **Methods:** lower to ordinary functions with `self` as the first parameter. Symbol names must be mangled from the nominal type and instance, which the current generic function naming already does for functions.
- **C boundary:** nothing in CORE-1 through CORE-11 changes exported symbols or the `@export` contract unless the owner approves a public type.

---

## 9. Impact on compilation time and runtime performance

Measurements are not claimed in this document. The following are the expected effects, each to be verified with a reproducible workload before its stage closes (as `docs/performance.md` requires).

- **Monomorphization:** compile time and binary size grow with instantiations. Expected cost is proportional to the number of distinct `Set<T>`, `Dictionary<K, V>`, and `Result` instances in a program. Benchmark: a fixture with N distinct instances, measuring Clang and frontend time separately.
- **Derived `Hashable`:** no runtime cost beyond the hash function. Benchmark: insertion and lookup over `Int` and `String` keys with a fixed seed.
- **`Set` and `Dictionary` over `Array`:** O(1) average expectations only hold if storage updates happen in place. The inference in §3.4 must be measured before CORE-5 is accepted: compare in-place update (after CORE-10a) against the copy-through-local-root pattern available today.
- **Typed catch:** no runtime cost; it changes only the binding type.
- **Closures stage 1:** a function pointer call. Stage 2 adds an environment allocation or inline storage decision, which must be measured.
- **`defer`:** cost equals the cleanup code at each exit; no runtime bookkeeping if lowered statically.
- **Fixed-width integers:** no cost beyond the checks already present for `Int`, parameterized by width.
- **Formatter:** no runtime impact; compile-time impact is negligible.

Benchmark rules to apply: fixed fixtures with expected output; the harness verifies exact stdout, empty stderr, and process success before recording timings; p50, p95, and a 95% bootstrap interval for median deltas; interleaved variants.

---

## 10. Reuse strategy

Prefer, in order: existing Ashe mechanisms, then Ashe library code, then the compiler, then external libraries.

| Need | Reuse | Do not |
| --- | --- | --- |
| Generic instances | `Analysis::generic_instances`, `specialized_generic_call_targets` | Create a second instantiation mechanism for types |
| Set, Dictionary | Ashe library over `Array<T>`, bundled as `Std.Collections` | Add compiler-builtin collections |
| Hashing algorithm | Evaluate a mature reference implementation for license and fit (SipHash-family is the usual default in Rust and Swift runtimes); record the choice in `docs/reuse-decisions.md` | Write an unreviewed hash and call it final |
| `Equatable` derivation | The existing structural check (`declarations.rs:279-292`) | Create a parallel derivation path |
| Typed catch | Existing single-error-type rule (`SEMANTICS.md:3`) | Add union types |
| Closure capture | Existing task capture analysis and call-scoped borrows | Add inferred lifetimes or heap environments in stage 1 |
| `defer` | Existing lexical-exit and `try` cleanup lowering | A separate cleanup stack |
| Formatter | Mature formatter designs for trivia-preserving token streams; decide the library after the grammar is stable | Build a formatter on the current comment-discarding lexer |
| Fixed-width numerics | LLVM integer types and the existing checked-arithmetic lowering | A new arithmetic path per width |

Any external library needs a license review, platform fit (macOS ARM64 and Fedora 44/45), and an entry in `docs/reuse-decisions.md`.

---

## 11. Incremental roadmap

Each stage is a finite slice with its own acceptance criteria (§12). Structural refactors are separate commits from features (AGENTS.md). Nothing is approved past CORE-1.

| Stage | Scope | Depends on |
| --- | --- | --- |
| **CORE-1** | Builtin and protocol registry consolidation. Behavior-preserving refactor. | none |
| **CORE-2** | Fixed-width integers (`Int8…Int64`, `UInt8…UInt64`, `UInt`) and `%` with trap rules. `Float32` deferred to CORE-2b. | CORE-1 |
| **CORE-3** | Generic `struct` and `enum` declarations, monomorphized. Generic `Result<T, E>` moved to an Ashe prelude. `Set<T: Equatable>` (linear) and the typed catch inference rule. | CORE-1, CORE-2 for `Bytes` |
| **CORE-4** | Protocol method requirements, `Self` in conformance bodies, methods inside `struct`/`enum` bodies, static dispatch only. | CORE-3 |
| **CORE-5** | Derived `Hashable`; hash-table `Set<T: Hashable>` and `Dictionary<K, V>` in Ashe. Measurement of in-place updates. | CORE-4; CORE-10a for performance |
| **CORE-6** | `switch` as an expression with `case PATTERN:` branches. | CORE-1 |
| **CORE-7** | Literal and range patterns for primitive payloads and `Int`/`String`/`Char` `switch`. | CORE-6 |
| **CORE-8** | Closures: stage 1 non-capturing function values; stage 2 capturing closures under call-scoped borrows. | CORE-3 (generic higher-order APIs) |
| **CORE-9** | Associated types and the `Iterator` protocol; `for` generalized over it. | CORE-4, CORE-8 |
| **CORE-10** | Nested places: 10a on `var` roots; 10b through `borrow mutable` parameters. | CORE-1 (10a); existing borrow rules (10b) |
| **CORE-11** | `defer` lowered to existing exit edges. | none |
| **Later** | `deinit` (after the reference-type decision), value generics for integers, full `comptime`, `extension`, formatter with trivia-preserving lexer. | owner decisions in §13 |

---

## 12. Acceptance criteria per stage

Common to every stage:

- Every existing test passes unchanged, including diagnostics text, unless a diagnostic is the subject of the stage.
- `cargo fmt --check`, Clippy with warnings denied, and the workspace test suite pass on macOS ARM64. Fedora 44 CI runs before merge.
- Each new behavior has a positive test, a negative test (rejected input with a source-located diagnostic), and an ownership test if values are created or dropped.
- No `unsafe` code without a safety explanation.
- Frontend changes run the lexer and parser fuzz targets (`fuzz/README.md`).
- Functional and structural changes are separate commits.
- The stage report follows `docs/release-report-template.md` for evidence.

Stage-specific criteria:

- **CORE-1:** no behavior change; the three builtin-name lists become one; protocol names are not compared as raw strings in the semantic analyzer; diagnostics identical.
- **CORE-2:** each width has `MIN`/`MAX` tests; overflow traps in Debug and Release; `checked*` returns `Result`; explicit conversions return `ConversionError` on failure; LLVM output verified for each width on both macOS and Fedora.
- **CORE-3:** `struct Box<T>` and `enum Maybe<T>` compile; mismatched instances are rejected; recursive inline generic layout is rejected; `Result` behaves identically to before on existing programs; generic instance symbol names are deterministic.
- **CORE-4:** a protocol method requirement is checked against each conformance; `Self` resolves to the conforming type; a missing or mismatched method is a diagnostic; no dynamic dispatch exists.
- **CORE-5:** derived `Hashable` agrees with `==` on a property test set; `Set` and `Dictionary` operations match a reference model on random sequences; iteration order is not asserted by tests; benchmark measured with the rules in §9.
- **CORE-6:** exhaustive expressions compile; a non-exhaustive expression is rejected; branch types must agree; no `=>` accepted.
- **CORE-7:** literal patterns are exhaustive only with `default`; equality on primitive payloads matches `==`.
- **CORE-8:** stage 1 passes function values to generic functions; stage 2 rejects a borrowing capture that escapes the call; owned captures are moved exactly once (ownership audit extended, not a new matrix).
- **CORE-9:** `for` over a user type that conforms to `Iterator`; `map` and `filter` over arrays with closures; no regression in ranges, arrays, and strings.
- **CORE-10:** `b.items[0] = 9` on a `var` root compiles and is copy-free (measured); borrowed field mutation passes the overlapping-argument tests.
- **CORE-11:** `defer` runs on normal exit, `return`, `try` error path, and `break`; order is reverse of declaration; control transfer inside `defer` is rejected.

---

## 13. Owner decisions

Status: approved by the owner on 2026-12-23 as recommended below, except item 14, which is closed as stated in the header (all existing operators are kept). Implementation of each item happens only in its stage.

1. **Generic syntax:** `struct Box<T>` with the same `<T: Protocol>` constraints as functions. *Recommended.*
2. **Empty literals:** `[]` typed by annotation for `Set`; `[:]` for `Dictionary`. Alternatively require explicit initializers. *Recommended: annotation-typed literals with `[:]`.*
3. **`Hashable` conformance:** derived only in v1, user `hash(into:)` later. *Recommended.*
4. **Hash function and seed:** deterministic (reproducible benchmarks and tests) versus per-process randomized (flood resistance). *Recommended: randomized seed for `Dictionary`, with an internal deterministic test mode; iteration order unspecified.*
5. **Set/Dictionary placement:** Ashe library in the `Std` bundle versus a top-level prelude. *Recommended: `Std.Collections`, imported like other Std modules, plus a prelude name only if the owner approves.*
6. **`Bytes`:** `typealias Bytes = Array<UInt8>` versus a distinct `struct Bytes`. This affects the IO and networking line. *Recommended: alias first; no public `Bytes` until the IO line confirms its needs.*
7. **Typed catch rule:** inference from one effect; ambiguous `do` blocks rejected. Confirm that union types stay out of scope. *Recommended.*
8. **Closure syntax:** keep `{ (value: Int) -> Int in … }` and reject `$0`, or adopt `$0`. *Recommended: no `$0` in v1.*
9. **Closure capture default:** capture by value copy with `own`/`copy` semantics, or by call-scoped borrow only. *Recommended: borrow-only in stage 2 until an escape rule is proven.*
10. **`switch` expression:** branch form (one expression per branch) and whether `default:` is required. *Recommended: required unless the patterns are exhaustive, consistent with statements.*
11. **`defer` and suspension:** whether `defer` may contain `await`. *Recommended: no in v1; the Swift question shows the ambiguity.*
12. **Method receiver spelling:** `borrow mutable self` versus an implicit receiver. *Recommended: explicit `borrow mutable self`, which matches the existing parameter ownership syntax.*
13. **Remainder operator:** `%` with trap semantics and `checkedRemainder`. *Recommended.*
14. **Redundant spellings:** `??`/`otherwise` and `||`/`or` are kept. Whether to choose a canonical form later is a separate decision. *No change proposed.*
15. **Protocol names in v1:** confirm `Hashable`, `Equatable`, and `Copyable` as the only protocol names, with the spellings used in §6.
16. **Fixed-width exposure to C:** whether `Int32` and `UInt8` may appear in `@export` signatures before an ABI decision. *Recommended: not in CORE-2; a separate ABI stage.*
17. **Documentation corrections:** mark `SYNTAX.md` closures as proposals, correct the ownership-mode statement at `SYNTAX.md:168`. *Recommended: include in the CORE-0 PR as documentation only.*

---

## 14. CORE-1 proposal

**Goal:** make later stages cheaper without changing behavior.

**Scope:**

1. Replace the three duplicated builtin-name arrays (`declarations.rs:46-62`, `89-105`, `120-136`) with one definition used by all three collectors.
2. Introduce a single `BuiltinProtocol` representation for `Equatable` and `Copyable`, and replace the string comparisons in `protocols.rs`, `declarations.rs`, `signatures.rs`, and `statement_bindings.rs`. The string form remains for diagnostics text.
3. Keep `Result` resolution as it is, with the same name check; only move the name list to the registry.

**Not in scope:** new types, new syntax, new diagnostics, changes to the IR `Type`, changes to the IO line's files.

**Files:** `crates/ashe-semantics/src/analyzer/{declarations,types,protocols,signatures,statement_bindings}.rs` and `crates/ashe-semantics/src/lib.rs` if the registry type belongs there. No change to `ashe-ir`, `ashe-codegen-llvm`, or `ashe-cli`.

**Acceptance:**

- Full workspace tests pass with no modified expected output.
- `grep` finds one builtin-name list and no raw `"Equatable"`/`"Copyable"` comparisons in the analyzer, outside the registry and diagnostics.
- Clippy and `cargo fmt --check` clean.
- Lexer and parser fuzzers unchanged (no frontend grammar change, so fuzzing is a sanity check).

**Risk:** low. The change is mechanical, but it touches a shared analyzer module, so it must not be merged alongside IO work that edits the same files.

**Why first:** CORE-2 through CORE-6 each add builtin types or protocols. Without CORE-1, each adds edits in three lists and five string matches.

**Commit structure:** one refactor commit, following the Conventional Commits rule (`refactor(semantics): centralize builtin type and protocol names`). No AI co-author trailer, per `AGENTS.md`.

**Approval needed before starting:** this proposal and the decisions in §13 that affect CORE-2 and CORE-3 (in particular items 1, 2, 6, and 16).

---

## 15. Coordination with the IO2.5-D, Tokio and networking line

The following items overlap with the other agent's work. This document does not change any of them.

| Item | Overlap | Proposed coordination |
| --- | --- | --- |
| Typed errors | Taskgroup and `Future` already use one failure enum with the v0.4 rule (OPEN_QUESTIONS, v0.4 section). | Typed catch (CORE-3) must not change task join or cancellation semantics. The IO line keeps its error propagation unchanged. |
| `Bytes` and buffers | Networking needs byte buffers. | The IO line should not introduce a public or private language-level `Bytes` before the owner decides item 6 in §13. Internal runtime buffers in C can continue, since they are not language types. |
| Collections | Runtime wake queues and frame indexes are C structures (not language collections). | No runtime code should depend on `Set` or `Dictionary` before CORE-5. |
| `Type` enums | Semantic and IR `Type` both gained `Future`. | CORE-1 and CORE-2 edit both enums. Sequence them after the IO line merges its type changes, or coordinate a rebase. |
| `ExpressionKind` / `Statement` | IO adds async expressions and statements. | CORE-6 and CORE-11 add variants to the same enums. Each addition is a separate commit. |
| Shared analyzer files | `async`, `taskgroup`, and `task` checks live in the semantic analyzer. | CORE-1 edits `declarations.rs`, `types.rs`, `protocols.rs`, `signatures.rs`. It must be rebased after any IO change to those files. |
| Benchmarks | IO2.5-D benchmarks use the bridge profiling harness. | Language benchmarks (§9) use separate fixtures and do not share the I/O harness. |

Not touched by this line: `crates/ashe-codegen-llvm` async lowering, wake sink, Tokio bridge, networking, Reqwest, Axum, I/O benchmarks, and the Ashe-Lab worktree.

---

## Appendix A: probe results

Built from `origin/main` at `3066814`. Each probe is a single file run with `ashe check` (or `ashe run` where noted).

| Probe | Program (abridged) | Result |
| --- | --- | --- |
| `set_lit` | `const tags: Set<String> = ["a", "b"]` | `unknown type 'Set'` |
| `dict_lit` | `const users: Dictionary<Int, String> = [1: "Aaron"]` | parser: expected `]`, found `:` |
| `generic_struct` | `struct Box<T> { value: T }` | parser: expected `{` after struct name |
| `generic_enum` | `enum Maybe<T> { case some(T) }` | parser: expected `{` after enum name |
| `generic_fn` | `fn identity<T>(value: T) -> T` and call | Checked |
| `protocol_method` | `protocol Shape { fn area() -> Float64 }` | parser: expected `var` property requirement |
| `closure` | `{ (x: Int) -> Int in x + 1 }` | parser: expected an expression |
| `map_closure` | `values.map { value in value * 2 }` | parser: expected an expression |
| `defer_stmt` | `defer { print("bye") }` | parser: expected an expression |
| `switch_expr` | `const label = switch n { case 1: … }` | parser: expected an expression |
| `switch_stmt` | `switch n { case 1: … }` (Int) | parser: expected `.` before switch case |
| `str_switch` | `switch s { case "a": … }` (String) | parser: expected `.` before switch case |
| `enum_switch` | `switch l { case .red: … default: … }`, run | `stop` |
| `uint8` | `const b: UInt8 = 3` | unknown type `UInt8` |
| `float32` | `const f: Float32 = 1.5` | unknown type `Float32` |
| `modulo` | `7 % 3` | lexical error: unexpected character `%` |
| `equatable_eq` | `struct Point: Equatable`, `==` | Checked |
| `hashable` | `struct Point: Hashable` | protocol `Hashable` is not available |
| `typed_throws` | `fn risky() throws MyError -> Int`, `do/catch` | Checked |
| `user_result` | user `enum Result<T, E>` | parser: expected `{` after enum name |
| `bytes` | `const data: Bytes = [1, 2]` | unknown type `Bytes` |
| `extension_decl` | `extension Int { … }` | parser: expected a declaration |
| `user_method` | method `fn double()` inside `struct` | parser: expected `}` after struct fields, found `fn` |
| `optional_chain` | `u.name?.count` | parser: expected `)`, found `?` |
| `for_in` | `for x in [1, 2]` and `for c in "ab"`, run | `1 2 a b` |
| `range_half` | `for i in 0..<3`, run | `0 1 2` |
| `checked` | `v.checkedAdd(1)` with `switch` on `.success`/`.failure`, run | `6` |
| `ownership_params` | `borrow mutable Array<Int>` and `own Array<Int>` parameters, run | `2` |
| `field_index_write` | `b.items[0] = 9` on a `var` struct | semantic: assignment target must be a variable or an aggregate member |
| `borrow_mut_field` | `bucket.items.append(3)` through `borrow mutable Bucket` | same diagnostic |
| `arr_write` | `xs[0] = 5` on `var` array, run | `5` |

Note on `alias_ops`: the mixed-type `||` line was a test error (`Int || Bool`); the lines using `??`, `otherwise`, and `or` were not the cause of the diagnostic.

## Appendix B: sources

Primary sources were preferred. Where a section could not be read directly in this pass, that is noted.

- Rust `Hash` contract (k1 == k2 implies equal hashes; derive safety; key mutation): https://doc.rust-lang.org/std/hash/trait.Hash.html
- Rust closure types and Fn/FnMut/FnOnce: https://doc.rust-lang.org/reference/types/closure.html
- Rust 2021 disjoint captures: https://doc.rust-lang.org/edition-guide/rust-2021/disjoint-capture-in-closures.html
- Swift `Hashable` (inherits `Equatable`; `hash(into:)`; component consistency): https://developer.apple.com/documentation/swift/hashable
- Swift SE-0413 typed throws (proposal text; check toolchain status before citing): https://github.com/apple/swift-evolution/blob/main/proposals/0413-typed-throws.md
- Swift `defer` compiler tests (reverse order; control transfer rejected): https://sources.debian.org/src/swiftlang/6.1.3-1/swift/test/stmt/defer.swift
- Go generics implementation, GC-shape stenciling: https://go.googlesource.com/proposal/+/master/design/generics-implementation-gcshape.md
- Go 1.18 dictionaries and GC-shape stenciling: https://go.googlesource.com/proposal/+/master/design/generics-implementation-dictionaries-go1.18.md
- Zig error sets (search-indexed secondary summaries; official pages consulted were older versions): https://ziglang.org/documentation/0.11.0 and https://github.com/ziglang/zig/issues/2971
- Zig comptime (official master page reachable but the section was not readable in this pass): https://ziglang.org/documentation/master ; overview: https://kristoff.it/blog/what-is-zig-comptime/
- Mojo ownership and argument conventions: https://docs.modular.com/mojo/manual/values/ownership

Not researched in this pass: Ruby and Nim (see §3.14).

Repository documents referenced: `docs/SYNTAX.md`, `docs/SEMANTICS.md`, `docs/MEMORY_MODEL.md`, `docs/OPEN_QUESTIONS.md`, `docs/LANGUAGE_OVERVIEW.md`, `docs/STATUS.md`, `docs/ARGUMENT_LABELS.md`, `docs/V0.8_A_DATA_BOUNDARY.md`, `docs/V0.9_IO0_PROVIDER_CONTRACT.md`, `docs/ROADMAP.md`, `docs/OWNERSHIP_AUDIT.md`, `docs/performance.md`, `docs/reuse-decisions.md`, `AGENTS.md`.
