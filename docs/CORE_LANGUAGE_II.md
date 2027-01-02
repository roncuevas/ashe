# Core Language II: architectural audit and plan (CORE-0)

Status: **design decisions approved by the owner** (see [§13](#13-owner-decisions)). This document changes no functional code. CORE-1 is authorized separately (see [§14](#14-core-1-proposal)).

Baseline for the audit: `origin/main` at `3066814` (`docs(io2.5): close frame lookup integration (#52)`).
Scope boundary: this line does not touch the concurrent runtime, wake sink, Tokio bridge, IO2.5-D, networking, Reqwest, Axum, I/O benchmarks, or other worktrees.

Goal: evolve Ashe's core so that real applications can be written without workarounds: generic nominal types, protocol methods, `Self`, `mutating fn`, `Hashable`, `Set<T>`, `Dictionary<K, V>`, typed errors, fixed-width numerics, bytes, closures, iterators, and the surrounding ownership rules, while keeping the confirmed identity of the language.

Identity constraints (kept): `fn`; `const` and `var`; no `let`; `switch` with `case PATTERN:` and `default:`; no `=>`; no second `match`; no mandatory semicolons; ownership through `own`, `borrow`, `borrow mutable`, and `copy`; inferred lifetimes whenever viable; mandatory safety in every profile. Every existing operator and its semantic equivalence is kept: `??` and `otherwise`, `||` and `or`.

Deferred and out of this line: the Ashe Source, Compact, Semantic, and Context architecture, including any additional lexers, compact representations, or AI-agent tooling. The core keeps the option to add them later.

## Change log from the first draft

- Decision 5: collections live in `Std.Collections` and are exposed through an automatic prelude. The earlier "optional import" placement is replaced.
- Decision 6: `Bytes` is a public, independent type. The earlier `typealias Bytes = Array<UInt8>` option is removed. A provisional internal implementation may use `Array<UInt8>`.
- Decision 7 (typed catch): the earlier inference rule changed the type of an existing `catch error` binding, which breaks compatibility. The revised rule keeps the current binding and makes typed catch opt-in (see §3.5).
- Decision 12: receivers use Swift-style `mutating fn`, with an implicit receiver. The compiler lowers mutation to `borrow mutable self`. Read-only methods borrow the receiver.
- Decision 15: `Equatable`, `Copyable`, and `Hashable` are the initial builtin protocols. `Hashable` enters the registry in CORE-5, not CORE-1, so today's `protocol Hashable is not available` diagnostic does not change early.
- Set and Dictionary: the linear provisional implementation is removed. Nothing is published before nested mutation is resolved (CORE-10a).
- Result: generalizing `Result` is evaluated in CORE-3. It is not assumed to require a rewrite.
- Stages were renumbered so that typed catch and the numeric split (CORE-2A/2B) are explicit. The mapping is in [§11](#11-incremental-roadmap).

---

## 1. Real state audit

### 1.1 Method

1. Read the governing documents (`AGENTS.md`, `ROADMAP.md`, `STATUS.md`, `OPEN_QUESTIONS.md`, `LANGUAGE_OVERVIEW.md`, `SYNTAX.md`, `SEMANTICS.md`, `MEMORY_MODEL.md`, `CONCURRENCY.md`, `INTEROPERABILITY.md`).
2. Read the frontend definitions at `origin/main`: lexer keyword table (`crates/ashe-lexer/src/lexer.rs:161-200`), AST (`crates/ashe-ast/src/lib.rs`), semantic `Type` enum (`crates/ashe-semantics/src/lib.rs:22-43`), IR `Type` enum (`crates/ashe-ir/src/lib.rs:172-191`), builtin-name tables (`crates/ashe-semantics/src/analyzer/declarations.rs:46-136`), and type resolution (`crates/ashe-semantics/src/analyzer/types.rs:102-160`).
3. Built `ashe` from `origin/main` (`cargo build -p ashe-cli`, Clang 22.1.8, Rust 1.99.1) and ran small probe programs through `ashe check` and `ashe run`. Probe results are in [Appendix A](#appendix-a-probe-results). A feature counts as implemented only when a probe passes.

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

- **Ownership modes on parameters are implemented.** `SYNTAX.md` said they were not. A probe with `borrow mutable Array<Int>` and `own Array<Int>` parameters runs correctly (Appendix A, `ownership_params`). The statement has been corrected.
- **Closures appear as valid syntax but are not implemented.** The closures section in `SYNTAX.md` was then labeled as a proposal; on 2027-01-01 the direction was approved (still not implemented).
- **`LANGUAGE_OVERVIEW.md` marks `Set` and `Dictionary` as design sketches,** which is accurate. The audit confirms they are absent.
- **Typed `throws` exists, typed catch does not.** `throws MyError` with an enum error type is implemented (`SEMANTICS.md:3`). The catch binding is untyped and receives rendered text (`STATUS.md:89`, `SYNTAX.md`).
- **`Std.Collections` is two functions** (`crates/ashe-loader/std/Collections.ashe`, 10 lines; moved from `crates/ashe-cli/std/` in PR #73): `isEmpty` and `first`, both over `Array<T>`. The bundled-standard-library mechanism works, but it does not yet provide any collection type.

### 1.4 Architectural observations

- **Builtin names are duplicated.** The list of reserved type names appears three times in `declarations.rs`. CORE-1 replaces them with one registry.
- **`Result` is special-cased by name.** `types.rs:123-132` resolves `Result` with two arguments by name, and `declarations.rs` registers it as a builtin enum.
- **Protocols are matched by string.** `Equatable` and `Copyable` are compared as strings in several analyzer files. CORE-1 replaces these with a typed `BuiltinProtocol`.
- **Nominal types take no arguments.** `Type::Struct(String)` and `Type::Enum(String)` have no type arguments. Generic functions are already monomorphized through `Analysis::generic_instances` (`semantics/lib.rs:54`), so the mechanism exists for functions but not for types.
- **Two `Type` enums must change together.** The semantic and IR `Type` enums mirror each other, including integrated `Future`. Cross-component changes must be proposed against current `main` and integrated sequentially; an unmerged branch is not a dependency (§15).
- **Expression and statement enums are closed.** `ExpressionKind` and `Statement` have no variants for closures, switch expressions, or `defer`. Adding a variant touches the parser, semantics, IR lowering, and every exhaustive match downstream.
- **The lexer discards comments** (`lexer.rs:362`, `397`), so a formatter cannot round-trip source without a trivia-preserving token stream.
- **Places are limited to variables and aggregate members.** `b.items[0] = 9` is rejected (probe `field_index_write`). This is the root of the collection dependency analyzed in §3.4.

---

## 2. Feature matrix

| # | Feature | Tag | Evidence | Notes |
| --- | --- | --- | --- | --- |
| 1 | Non-generic `struct` and `enum` | I | SYNTAX §Structs, §Enums; `enum_switch` | Payload enums and tuples implemented |
| 2 | Generic `struct<T>` / `enum<T>` | X | `generic_struct`, `generic_enum` rejected by parser | `StructDecl`, `EnumDecl` have no type parameters |
| 3 | Generic functions with constraints | I | `generic_fn`; SYNTAX §Protocol requirements | Monomorphized (`Analysis::generic_instances`) |
| 4 | `Result<T, E>` | P | `checked` (checkedAdd + switch) runs | Builtin name only; generalization evaluated in CORE-3 |
| 5 | Protocol property requirements (get-only) | I | SYNTAX §Protocol requirements | Empty markers and `var … { get }` |
| 6 | Protocol method requirements | X | `protocol_method`: "expected `var` property requirement, found Fn" | |
| 7 | `Self` | X | No token or AST node | |
| 8 | `extension` | X | `extension_decl`: "expected a declaration" | No keyword in lexer |
| 9 | Coherence of implementations | X | Depends on extensions | |
| 10 | Associated types | X | No AST node | |
| 11 | Static dispatch | I | Generic function monomorphization | Only for functions |
| 12 | Dynamic dispatch / protocol values | X | SYNTAX: "not implemented" | |
| 13 | `Equatable` | I | `equatable_eq`; primitives automatic, structs/enums opt in | `declarations.rs` conformance checks |
| 14 | `Hashable` | X | `hashable`: "protocol `Hashable` is not available" | Enters the registry in CORE-5 |
| 15 | `Set<T>` | X | `set_lit`: "unknown type `Set`" | |
| 16 | `Dictionary<K, V>` | X | `dict_lit`: parser rejects `[1: "Aaron"]` | |
| 17 | `Array<T>` | P | Literal, `count`, subscript read/write, `append`, `checkedAt` | No iteration protocol; no nested place writes |
| 18 | `throws E` with enum `E` | I | `typed_throws` | One error type per function |
| 19 | Typed catch binding | X | STATUS.md:89 | Binding is rendered text; typed form is opt-in (§3.5) |
| 20 | Generic error types | X | Requires #2 | |
| 21 | `Int`, `Float64` | I | Numeric sections; probes | `Float` alias |
| 22 | `Int8…Int64`, `UInt8…UInt64`, `UInt` | X | `uint8`: "unknown type `UInt8`"; IR `Type` has none | CORE-2A |
| 23 | `Float32` | X | `float32`: "unknown type `Float32`" | CORE-2B |
| 24 | `Bytes` | X | V0.8_A_DATA_BOUNDARY.md:29; V0.9_IO0_PROVIDER_CONTRACT.md:73 | Independent public type is a design direction; public surface remains open. Cross-component contracts must be integrated in main (§15) |
| 25 | Closures | X | `closure`, `map_closure` rejected | Approved 2027-01-01 (#241), not implemented; see SYNTAX §Closures |
| 26 | Closure capture rules | D | MEMORY_MODEL.md "not yet decided" | Task captures are analyzed (`Analysis::task_captures`) |
| 27 | Iteration | P | `for_in`; ranges (`range_half`) | No `Iterator` protocol |
| 28 | Borrowing of fields/elements (mutation) | X | `field_index_write`, `borrow_mut_field` | Whole-local borrows implemented (`ownership_params`) |
| 29 | Partial moves | D | OPEN_QUESTIONS #5 | |
| 30 | Inferred lifetimes | I | OPEN_QUESTIONS #13: call-scoped, no escape | Keep |
| 31 | `defer` | X | `defer_stmt`: rejected | |
| 32 | `deinit` | X | No keyword | Depends on a reference-type decision |
| 33 | Deterministic cleanup of owned values | I | OWNERSHIP_AUDIT.md | Lexical exits, returns, `try` routes |
| 34 | `switch` statement over enums | I | `enum_switch` | Exhaustive; `default:` and `case _:` |
| 35 | `switch` over `Int`/`String` literals | X | `switch_stmt`, `str_switch` | SYNTAX: literal patterns are future work |
| 36 | `switch` expression | X | `switch_expr` rejected | |
| 37 | Advanced patterns | P | Payload binding, `_`, tuple destructuring | Nested, literal, range patterns deferred |
| 38 | `comptime` | X | No keyword | |
| 39 | Value generics | X | Requires #2 | |
| 40 | Formatter | X | `ashe --help`: no `fmt` command | Blocked by comment discarding |
| 41 | Incremental tooling | X | None | |
| 42 | Optional chaining `?.` | X | `optional_chain` rejected | Planned |
| 43 | `??` / `otherwise` | I | Documented equivalence (SYNTAX §Optionals) | Keep both |
| 44 | `||` / `or` | I | `alias_ops` reaches type checking | Keep both |
| 45 | `%` (remainder) | X | `modulo`: "unexpected character `%`" | CORE-2B |
| 46 | Methods on user `struct` | X | `user_method`: "expected `}` after struct fields, found `fn`" | Decision 12 defines `mutating fn` |
| 47 | Parameter ownership modes | I | `ownership_params` | Corrected in SYNTAX |
| 48 | Argument labels | I | ARGUMENT_LABELS.md | Overload resolution pending |
| 49 | `typealias` | I | `TypeAliasDecl` | |
| 50 | Bundled `Std` modules | P | `crates/ashe-loader/std/*.ashe` | Functions only; no types |
| 51 | `async`/`await`, `taskgroup`, `Future` | I | ROADMAP v0.4/v0.9 | Owned by the IO line |

---

## 3. Research with primary sources

Each subsection gives the problem, the reference languages' mechanisms, what Ashe can reuse, the cost, the risk, and the recommendation. Sources are in [Appendix B](#appendix-b-sources). Where a source could not be read directly, this is stated.

### 3.1 Generic nominal types and monomorphization

- **Problem:** reusable containers (`Set<T>`, `Dictionary<K, V>`) and a generalized `Result<T, E>` without copying code.
- **Rust:** monomorphization; each instantiation is a separate function and type.
- **Go:** GC-shape stenciling with runtime dictionaries (Go 1.18 design). The Go team states that stenciling gives better runtime performance at the cost of larger binaries and slower compiles ([gcshape design](https://go.googlesource.com/proposal/+/master/design/generics-implementation-gcshape.md), [Go 1.18 dictionaries](https://go.googlesource.com/proposal/+/master/design/generics-implementation-dictionaries-go1.18.md)).
- **Swift:** generic code is specialized in optimized builds, with a generic fallback.
- **Reuse:** `Analysis::generic_instances` and `specialized_generic_call_targets` already monomorphize functions. Extending the same key to nominal types reuses that path.
- **Cost:** compile time and binary size grow with the number of instantiations.
- **Risk:** recursive generic types (`struct Node<T> { next: Node<T>? }`) need an explicit rule. The rejection of recursive inline layouts must still apply.
- **Result (evaluated in CORE-3):** two candidates are compared with probes and tests. (a) Keep `Result` builtin, with the name list in the registry and generic arguments handled by the new nominal-type path. (b) Move `Result<T, E>` into an Ashe prelude declaration once generic enums exist. The choice is made in CORE-3 from measured compile and diagnostic behavior. Nothing here assumes a complete rewrite.
- **Recommendation:** monomorphization only. Dictionary passing is not justified while every instantiation is known at compile time.

### 3.2 Protocol methods, `Self`, `mutating fn`, extensions, associated types

- **Problem:** `Hashable` needs a method (`hash(into:)`), collections need `Self`-typed operations, and mutating methods need a receiver model.
- **Rust:** traits with method requirements, `Self`, associated types, and coherence (orphan rule). Methods take `&self` or `&mut self`.
- **Swift:** protocols with method requirements, `Self`, associated types, and protocol extensions. Value types declare `mutating` methods that may change `self` ([Hashable](https://developer.apple.com/documentation/swift/hashable)).
- **Mojo:** argument conventions for `self` and other parameters, with exclusive access enforced for mutable references ([Mojo ownership](https://docs.modular.com/mojo/manual/values/ownership)).
- **Zig:** no traits; generic behavior comes from compile-time parameters ([Zig docs](https://ziglang.org/documentation/master), section not readable in this pass).
- **Reuse:** protocol property requirements already type-check and are verified against stored fields. Method requirements can reuse this check with method signatures. Static dispatch comes from monomorphization.
- **Decision 12 (approved):** Swift-style `mutating fn`.
  - The receiver is implicit inside the body.
  - A `mutating fn` lowers internally to a parameter in the `borrow mutable self` mode, reusing the existing ownership rules and overlapping-argument diagnostics.
  - A non-mutating method borrows its receiver.
  - `mutating` is a method modifier, not a parameter spelling. The lexer treatment (reserved or contextual) is decided in CORE-4.
- **Recommendation:**
  - Method requirements and conformance checking first, with static dispatch only.
  - `Self` as a type alias for the conforming type inside protocol and conformance bodies.
  - Methods declared inside `struct` and `enum` bodies before `extension`, because bodies avoid the coherence question.
  - Associated types after closures and iteration are designed, because `Iterator.Item` is the main consumer.
  - No protocol values until a separate decision on dynamic dispatch.

### 3.3 `Hashable` and `Equatable`

- **Problem:** hash tables require a deterministic hash consistent with equality.
- **Rust:** the `Hash` contract is `k1 == k2` implies `hash(k1) == hash(k2)`; violating it is a logic error. Derived impls satisfy it automatically ([Hash](https://doc.rust-lang.org/std/hash/trait.Hash.html)). A key must not change its hash or equality while in a map.
- **Swift:** `Hashable` inherits `Equatable`. The components fed to `hash(into:)` must match the components compared by `==` ([Hashable](https://developer.apple.com/documentation/swift/hashable)).
- **Decision 15 (approved):** `Equatable`, `Copyable`, and `Hashable` are the initial builtin protocols. Future user-defined protocols remain open and are not part of this line.
- **Requirements (approved):**
  - `Hashable` requires `Equatable`. Any type that conforms to `Hashable` must also conform to `Equatable`.
  - Conformance is explicit: `struct Point: Equatable, Hashable`. A type never becomes `Hashable` implicitly.
  - Initially the implementation is derived. Derivation applies when every stored field (or payload) is `Hashable`.
- **Reuse:** `Equatable` already has structural derivation and explicit conformance checks (`declarations.rs`). Hashing follows the same path.
- **Registry timing:** `Hashable` is added to the builtin registry in CORE-5. Adding it in CORE-1 would change the current `protocol Hashable is not available` diagnostic, which CORE-1 must not do.
- **Cost:** a hashing primitive. Deterministic hashing helps tests and benchmarks. Randomized seeding protects against hash flooding but makes iteration order vary unless the order is defined separately.
- **Risk:** a user-written `hash(into:)` that disagrees with `==` silently breaks dictionaries. Derivation removes this risk for the default case. User-written `hash(into:)` is deferred until derivation is stable.
- **Recommendation:** derived `Hashable` first. Iteration order of `Dictionary` and `Set` is unspecified in v1, and tests must not depend on it.

### 3.4 `Set<T>` and `Dictionary<K, V>`

- **Problem:** core collections for applications.
- **Swift:** value-semantic collections with copy-on-write; `Dictionary` and `Set` require `Hashable` keys ([Hashable](https://developer.apple.com/documentation/swift/hashable)).
- **Rust:** `HashSet` and `HashMap` are library types over `Hash` and `Eq`.
- **Decision 5 (approved and clarified):**
  - Collections are implemented in `Std.Collections`.
  - Fundamental types are exposed automatically through a prelude. Explicit imports are not mandatory for them.
  - The prelude is a new mechanism. Its design (which names, shadowing rules, interaction with `Std` modules) is part of CORE-5 and needs its own review.
  - Proposed prelude contents, for confirmation: `Array`, `Set`, `Dictionary`, `Result`, `Bytes`. This list is not yet approved.
- **No provisional linear implementation.** No linear `Set<T: Equatable>` or other provisional collection is published in any release, branch, or public API. Hash-table `Set` and `Dictionary` are the first published collections, and only after the gates below.
- **Nested mutation and copy-on-write (must be resolved before stabilizing collections):**
  - Today `b.items[0] = 9` is rejected (probe `field_index_write`). Writing through a local copy of `b.items` would make the array share storage with `b.items`, so the write triggers copy-on-write and copies the whole buffer. Every update would then cost O(n).
  - This is an inference from the CoW rules and must be measured, not assumed.
  - Options to resolve it, in CORE-10a: (a) in-place mutation through a nested place on a `var` root, after checking that the storage is uniquely referenced; (b) moving the field out (whole-binding move) before mutation, then moving it back; (c) both, with (a) as the target.
  - CORE-10a must include tests for unique and shared storage, nested struct and array values, and copy independence.
- **Literal syntax:** empty literals are typed by annotation (`[]` for `Set`, `[:]` for `Dictionary`), see decision 2.
- **Recommendation:** implement both as ordinary generic Ashe library types in `Std.Collections`, over `Array` storage, after CORE-3, CORE-4, CORE-5 derivation, and CORE-10a.

### 3.5 Typed errors and typed catch

- **Problem:** callers should know which error values can escape a `do` block, without breaking the handling code that already compiles.
- **Current compatibility:** `do { … } catch error { print(error) }` binds `error` as rendered text today. Every existing program that uses that binding must keep its meaning.
- **Swift:** SE-0413 adds typed `throws` with a concrete error type. Untyped `throws` remains the default for most code. Its status in a given toolchain should be checked before citing ([SE-0413](https://github.com/apple/swift-evolution/blob/main/proposals/0413-typed-throws.md)).
- **Zig:** error sets are first-class and merged with `||`. Inferred error sets exist, and recursive functions with inferred sets are a known problem ([ziglang issue #2971](https://github.com/ziglang/zig/issues/2971)).
- **Rust:** `Result<T, E>` with `?`; the error type is part of the signature.
- **Decision 7 (revised for compatibility):**
  - The untyped `catch error` binding keeps its current type and rendering. No type inference is applied to it.
  - Typed catch is opt-in and additive. A catch binding may carry an explicit error type, which must match the single declared failure type of the `do` body.
  - A `do` body with more than one distinct failure type is rejected for a typed catch. Union or aggregation types remain out of scope.
  - The exact spelling is a new public syntax decision (§13, item 7a).
- **Reuse:** each function already declares one enum error type (`SEMANTICS.md`), so the typed form has an exact type to check against.
- **Interaction with runtime/IO:** the integrated taskgroup and `Future` error rules from v0.4 are unchanged. Typed error values must preserve task join, cancellation, and error selection. Cross-component changes depend only on contracts integrated in `main`; no direct agent coordination or unmerged branch is required.
- **Recommendation:** an opt-in typed form implemented as a separate stage (CORE-6), independent of generics, with compatibility tests that compile the existing untyped programs unchanged.

### 3.6 Fixed-width numerics and `Bytes`

- **Problem:** binary protocols, file formats, networking, and FFI need exact widths. The language has only `Int` and `Float64`.
- **Swift and Rust:** fixed-width integer types with checked, wrapping, and saturating operations. Conversions between widths are explicit.
- **Zig:** arbitrary-width integers. Not recommended for Ashe v1 because it expands the IR surface.
- **Ashe reuse:** checked arithmetic (`checkedAdd` and related), `ConversionError`, and the division and overflow trap lowering already exist for `Int`. They can be parameterized by width.
- **Decision 6 (owner-approved direction; public details open):**
  - `Bytes` is a public, independent value type.
  - `Array<UInt8>` may be provisional internal storage, with no public layout or ABI commitment.
  - The public surface and ownership/conversion details remain open and must be documented in integrated `main` before implementation relies on them.
  - No permanent public `typealias Bytes = Array<UInt8>` is committed.
- **Requirement:** `UInt8` (CORE-2A) exists before `Bytes`.
- **Float32:** IEEE binary32 in LLVM. Shortest round-trip printing rules must be specified before printing is enabled (CORE-2B).
- **Recommendation:** CORE-2A for integers, CORE-2B for floats and operators, then `Bytes` after its public contract is integrated in `main`; IO may continue provider and buffer research independently.

### 3.7 Closures and captures

- **Problem:** higher-order functions (`map`, `filter`), callbacks, and later lazy iterators.
- **Rust:** closures are anonymous types implementing `Fn`, `FnMut`, or `FnOnce` by use. They capture by reference when possible, and `move` forces capture by value. Edition 2021 captures disjoint fields ([Closure types](https://doc.rust-lang.org/reference/types/closure.html), [Edition guide](https://doc.rust-lang.org/edition-guide/rust-2021/disjoint-capture-in-closures.html)).
- **Mojo:** argument conventions define how captured and passed values are borrowed ([Mojo ownership](https://docs.modular.com/mojo/manual/values/ownership)).
- **Go:** closures capture by reference and escape to the heap as needed. This requires a garbage collector and is not an option for Ashe.
- **Reuse:** task captures are already analyzed (`Analysis::task_captures`), and ownership transfer is inferred from `own` signatures.
- **Cost:** a function type in both `Type` enums, a closure environment layout, and a calling convention.
- **Risk:** closures outliving their captures. Ashe's call-scoped borrows cannot escape, which prevents this for borrowing captures. Owned captures need an explicit move rule.
- **Recommendation:** two stages. Stage 1: non-capturing function values. Stage 2: capturing closures, with borrowing captures limited to the call.

### 3.8 Iterators

- **Problem:** one protocol that `for`, `map`, and `filter` can all use.
- **Rust:** `Iterator` with an associated `Item` type. **Swift:** `IteratorProtocol` with `associatedtype Element`.
- **Reuse:** `for` over ranges, arrays, and strings is implemented. Its lowering can be generalized later.
- **Recommendation:** no `Iterator` protocol until associated types (§3.2) and closures (§3.7) exist.

### 3.9 `defer`, `deinit`, cleanup

- **Problem:** run cleanup on every exit path.
- **Swift:** `defer` runs at scope exit in reverse order. The Swift compiler's test suite rejects control transfer (`return`, `break`) inside a `defer` body ([defer tests](https://sources.debian.org/src/swiftlang/6.1.3-1/swift/test/stmt/defer.swift)). The official book's wording was not readable in this pass.
- **Rust:** no `defer`; cleanup uses `Drop`. Ashe's deterministic cleanup on lexical exits, returns, loop exits, and `try` routes is implemented (OWNERSHIP_AUDIT.md), so `defer` can lower to the same exit edges.
- **Risk:** `defer` combined with `try`, `throw`, and task suspension.
- **Recommendation:** `defer` as a statement lowered onto cleanup exit edges remains a proposal. The owner approved designing noncopyable resource values with deterministic destruction; this does not settle `deinit`, partial initialization, cancellation, or async cleanup semantics. In v1, `await` inside `defer` is prohibited (owner decision 11); whether `return`, `break`, `continue`, or `throw` are allowed inside a `defer` body remains open. Reference-type `deinit` remains separate from value-resource destruction.

### 3.10 `switch` as an expression and advanced patterns

- **Problem:** a single value from a multi-branch decision without temporary bindings.
- **Rust:** `match` as an expression, exhaustive, with nested, literal, range, and guard patterns. **Swift:** `switch` as an expression since Swift 5.9 with single-expression branches.
- **Ashe constraints:** no `=>`, no second `match`, and `case PATTERN:` remains the only branch form.
- **Recommendation:** `switch` expression with `case PATTERN:` branches, where each branch is one expression followed by the next `case` or the closing `}`. Literal and range patterns follow in a later stage, after primitive equality is settled.

### 3.11 Comptime and value generics

- **Zig:** `comptime` parameters and types as values ([Zig docs](https://ziglang.org/documentation/master), section not readable in this pass; overview at [kristoff.it](https://kristoff.it/blog/what-is-zig-comptime/)).
- **Recommendation:** not in this line. Value generics for integer constants come after generic nominal types. Full `comptime` requires its own design.

### 3.12 Formatter and tooling

- **Reuse:** a formatter needs a token stream that keeps comments and whitespace. The current lexer discards comments.
- **Recommendation:** trivia preservation first, then the formatter once the grammar of CORE-3 through CORE-9 stabilizes.

### 3.13 Ownership and mutation places

- **Rust:** place expressions with two-phase borrows and disjoint field borrows. **Mojo:** `mut` conventions with exclusive access enforcement.
- **Ashe:** field assignment on `var` roots works (`point.x = 3`). Nested places (`b.items[0] = 9`) and borrowed field mutation are rejected.
- **Recommendation:** CORE-10a for nested places on `var` roots (required before stabilizing collections, §3.4). CORE-10b for field places through `borrow mutable` parameters.

### 3.14 Research gaps

Ruby and Nim were not researched in this pass. Their relevant points (Ruby: block ergonomics and method-call syntax; Nim: generics, templates, and `case` expressions) should be added before the closure and switch-expression stages are approved. This document does not claim their positions.

---

## 4. Dependency graph

"Hard" means the feature cannot be built or stabilized without the prerequisite. "Soft" means it improves the result.

```
CORE-1  builtin/protocol registry (refactor, no behavior change)
   │ hard
   ▼
CORE-2A integers ──hard──▶ Bytes (public type, UInt8 storage)
CORE-2B floats & operators (%, checkedRemainder, Float32)
   │
   ▼
CORE-3  generic struct/enum; evaluate Result generalization
   │ hard
   ▼
CORE-4  protocol method requirements, Self, mutating fn, static dispatch
   │ hard
   ▼
CORE-5  builtin Hashable (derived, explicit conformance) + Std.Collections
        Set/Dictionary (prelude), internal only until CORE-10a
   │ hard for stabilization
   ▼
CORE-10a nested places on var roots (CoW resolution)  ──▶ publish Set/Dictionary

CORE-6  typed catch (opt-in)          independent; needs compatibility tests
CORE-7  switch expression             depends on CORE-1 only
CORE-8  literal and range patterns    after CORE-7; needs primitive equality
CORE-9  closures                      stage 1 non-capturing, stage 2 capturing
        hard: generic higher-order APIs need CORE-3 and function types
CORE-10b borrowed field mutation      after CORE-10a
CORE-11 associated types + Iterator   needs CORE-4 and CORE-9
CORE-12 defer                         independent; lowers to existing exit edges
Later   deinit (reference types), value generics, full comptime, extension,
        formatter (needs trivia-preserving lexer)
```

Evidence for the main arrows:

- **Generic types before collections:** `struct Box<T>` is rejected (`generic_struct`), and no collection type exists (`set_lit`, `dict_lit`).
- **`Hashable` before hashed collections:** `hashable` confirms it is absent.
- **Numerics before `Bytes`:** `uint8` is unknown, so `Bytes` cannot name its element type otherwise.
- **Nested places before stabilizing collections:** nested writes are rejected (`field_index_write`, `borrow_mut_field`). Correctness is preserved by CoW, but performance depends on in-place updates (§3.4).
- **Methods before `Hashable`:** `hash(into:)` is a method requirement, and `protocol_method` shows method requirements are not parsed.
- **Typed catch independent:** it depends on the single-failure-type rule (`SEMANTICS.md`), not on generics.

Not prerequisites, to avoid unnecessary dependencies: closures for collections, associated types for `Hashable`, field borrowing for correctness of any collection, and `defer` or switch expressions for any collection.

---

## 5. Architectural alternatives

| Decision | Options | Recommended | Reason |
| --- | --- | --- | --- |
| Generic nominal types | (a) monomorphization; (b) dictionary passing; (c) type erasure | (a) | Instantiations known at compile time; reuses `generic_instances` |
| `Hashable` | (a) derived; (b) user `hash(into:)`; (c) both from start | (a), then (c) | Derivation removes the disagreement risk for the default case |
| `Set` / `Dictionary` | (a) compiler builtins; (b) Ashe library in `Std.Collections` with prelude | (b) | Keeps builtins minimal; reuses CoW arrays |
| `Bytes` | (a) typealias over `Array<UInt8>`; (b) public independent type with provisional internal storage | (b) | Avoids committing a permanent public alias; keeps the public surface under control |
| Typed catch | (a) change `catch error` inference; (b) opt-in explicit type on the binding; (c) union types | (b) | Preserves existing programs; union types stay out of scope |
| Closures | (a) capturing closures first; (b) non-capturing first | (b) | Smaller ABI and ownership surface |
| Receiver model | (a) explicit `borrow mutable self`; (b) Swift-style `mutating fn` with implicit receiver | (b) | Approved decision 12; lowers to the same ownership model |
| `switch` expression | (a) new keyword form; (b) `switch` in expression position with `case PATTERN:` | (b) | Keeps the single `switch` identity |
| `defer` | (a) allowed everywhere; (b) rejected inside `return`/`throw`/`await` | (b) | Avoids ordering questions with suspension and error routes |
| Methods | (a) `mutating fn` and methods in struct bodies; (b) `extension` first | (a) | Avoids coherence; `extension` follows later |
| Remainder `%` | (a) trap semantics plus `checkedRemainder` | (a) | Same trap rule as division |

---

## 6. Ashe syntax examples (proposals, not accepted syntax)

These examples are illustrative. They are not implemented and must not be used as documentation until their stage is approved.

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

**Builtin protocols and explicit conformance (CORE-5):**

```ashe
struct Point: Equatable, Hashable {
    x: Int
    y: Int
}

fn same<T: Equatable>(left: T, right: T) -> Bool {
    return left == right
}
```

`Hashable` is builtin, so there is no `protocol Hashable` declaration in source. The conformance is explicit and derived.

**Properties (CORE-4), approved 2027-01-01 (#241), not implemented:** stored fields take `var`
(mutable, subject to the owner's mutability) or `const`; `var name: T { ... }` is computed at run
time; `const name: T { ... }` is allowed only when known at compile time, which needs a
constant-evaluation design that does not exist yet. The examples below use today's bare fields,
whose future is open. Rules and open points:
[`CORE_EXPRESSIONS_DESIGN.md` §5.5](CORE_EXPRESSIONS_DESIGN.md#55-stored-and-computed-properties-p4).

**Methods and `mutating fn` (CORE-4):**

```ashe
struct Counter {
    value: Int

    fn current() -> Int {
        return value
    }

    mutating fn increment() {
        value = value + 1
    }
}

fn main() {
    var counter = Counter(value: 0)
    counter.increment()
    print(counter.current())
}
```

The receiver is implicit. `increment` lowers internally to a `borrow mutable self` parameter. `current` borrows its receiver. Callers need a `var` root to call `mutating fn`.

**Set and Dictionary (CORE-5, published only after CORE-10a):**

```ashe
const tags: Set<String> = ["swift", "rust"]
const users: Dictionary<Int, String> = [1: "Aaron", 2: "Alex"]
```

Empty literals (`[]` for `Set`, `[:]` for `Dictionary`) are typed by annotation. The parser currently treats `[` as an array literal, so the annotation selects the literal kind.

**Typed catch, opt-in (CORE-6, spelling pending decision 7a):**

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
        print(error)
    }
}
```

This untyped form keeps its current meaning. The typed form (spelling pending) would be `catch error: ParseError` and would be rejected if the `do` body could throw a different type.

**`switch` expression (CORE-7):**

```ashe
const label = switch light {
    case .red: "stop"
    default: "go"
}
```

**Closures (CORE-9, stage 1 non-capturing):**

```ashe
const doubled = values.map({ (value: Int) -> Int in value * 2 })
```

The `$0` shorthand was not adopted at first; decision 8 was amended on 2027-01-01 and it is now approved (not implemented).

**`defer` (CORE-12):**

```ashe
fn write(path: String) {
    const file = open(path)
    defer { close(file) }
    write_all(file)
}
```

**Remainder (CORE-2B):**

```ashe
const parity = value % 2
```

Traps like division for a zero divisor. `checkedRemainder` returns `Result`.

---

## 7. Impact on ownership and safety

- **Generic types:** each instantiation is checked as an ordinary type. `T: Copyable` constraints keep the copy rules.
- **`mutating fn`:** lowers to `borrow mutable self`, so exclusive-access and overlapping-argument diagnostics apply unchanged. Read methods borrow the receiver.
- **Hashable:** no unsafe code. The risk is a user-written `hash(into:)` inconsistent with `==`, which derivation avoids by default. Explicit conformance prevents accidental `Hashable`.
- **Set and Dictionary:** no new ownership forms. CoW keeps value semantics. The safety-relevant risk is in nested mutation: writes through a place must keep exclusive access and must not alias a shared buffer. CORE-10a covers this with tests.
- **Typed catch:** opt-in only. Untyped programs keep their meaning. The typed form can only narrow what a catch sees; it adds no new effects.
- **Fixed-width integers:** every width has trap rules in every profile. Wrapping and saturating variants are explicit, as already required.
- **Closures:** the main safety surface. Stage 1 avoids captures. Stage 2 must show that a borrowing capture cannot outlive the call and that owned captures are moved exactly once.
- **Nested places (CORE-10a/10b):** writes through a place keep exclusive access, and the overlapping-argument diagnostic covers borrowed field paths.
- **`defer`:** rejecting control transfer inside the body keeps cleanup from changing control flow.
- **Lifetimes:** unchanged. Inferred, call-scoped, no stored references.

---

## 8. Impact on ABI, IR and LLVM

- **IR and semantic `Type`:** each new type (`UInt8`, `Int32`, `Float32`, function types, generic instances, `Bytes`) is added to both enums. `Future` is already integrated; future cross-component type changes use the contract in `main` (§15).
- **Layout:** generic instances are concrete structs or enums. Recursive inline layouts stay rejected.
- **Fixed-width integers:** LLVM `i8`, `i16`, `i32`, `i64`, and `float`. The current C-boundary mapping (`Int`/`Float64` to `int64_t`/`double`) does not change. New widths need explicit mappings and an ABI decision before FFI exposure (decision 16).
- **Function types:** stage 1 uses a plain function pointer with the existing calling convention. Stage 2 needs an environment layout and a documented calling convention. It is not an approved C ABI.
- **Labels:** erased during typed-IR lowering (ARGUMENT_LABELS), so they do not change IR or LLVM.
- **`mutating fn`:** an ordinary function whose first parameter is the receiver in `borrow mutable` mode. Symbol names are mangled from the nominal type and instance, as generic functions already are.
- **`switch` expression and `defer`:** lowered to existing blocks and exit edges. No new LLVM intrinsics.
- **C boundary:** nothing in CORE-1 through CORE-12 changes exported symbols or the `@export` contract unless the owner approves a public type.

---

## 9. Impact on compilation time and runtime performance

No measurements are claimed here. Each effect below is verified with a reproducible workload before its stage closes (`docs/performance.md`).

- **Monomorphization:** compile time and binary size grow with instantiations. Benchmark: a fixture with N distinct instances, measuring frontend and Clang time separately.
- **Derived `Hashable`:** no runtime cost beyond the hash function. Benchmark: insertion and lookup over `Int` and `String` keys with a fixed seed.
- **Set and Dictionary over `Array`:** O(1) expectations hold only if updates happen in place. Measure before and after CORE-10a: in-place nested update against the copy-through-local-root pattern available today. Publication waits for this result.
- **Typed catch:** no runtime cost.
- **Closures stage 1:** a function pointer call. Stage 2 environment allocation or inline storage must be measured.
- **`defer`:** cost equals the cleanup code at each exit.
- **Fixed-width integers:** no cost beyond the existing checks, parameterized by width.

Benchmark rules: fixed fixtures with expected output; the harness verifies exact stdout, empty stderr, and process success before recording timings; p50, p95, and a 95% bootstrap interval for median deltas; interleaved variants.

---

## 10. Reuse strategy

| Need | Reuse | Do not |
| --- | --- | --- |
| Generic instances | `Analysis::generic_instances` | Create a second instantiation mechanism for types |
| Set, Dictionary | Ashe library in `Std.Collections` over `Array`, exposed by prelude | Add compiler-builtin collections; publish a linear provisional version |
| Hashing algorithm | Evaluate a mature reference implementation for license and fit; record the choice in `docs/reuse-decisions.md` | Write an unreviewed hash and call it final |
| `Equatable` and `Hashable` conformance | The existing explicit conformance and derivation path | Create a parallel derivation path |
| `mutating fn` receiver | Existing `borrow mutable` parameter mode and diagnostics | A separate mutability system |
| Typed catch | Existing single-failure-type rule | Change the type of untyped `catch error`; add union types |
| `Result` | Existing builtin path until CORE-3 evaluates the alternatives | Rewrite `Result` before the evaluation |
| Closure capture | Task capture analysis and call-scoped borrows | Add inferred lifetimes or heap environments in stage 1 |
| `defer` | Existing lexical-exit and `try` cleanup lowering | A separate cleanup stack |
| Formatter | A mature trivia-preserving design, chosen after the grammar stabilizes | Build a formatter on the comment-discarding lexer |
| Fixed-width numerics | LLVM integer types and the existing checked-arithmetic lowering | A new arithmetic path per width |

Any external library needs a license review, platform fit (macOS ARM64 and Fedora 44/45), and an entry in `docs/reuse-decisions.md`.

---

## 11. Incremental roadmap

Each stage is a finite slice with its own acceptance criteria (§12). Structural refactors are separate commits from features (AGENTS.md). Nothing past CORE-1 is authorized to start until its owner approval.

| Stage | Scope | Depends on |
| --- | --- | --- |
| **CORE-1** | Builtin type and protocol registry (`Equatable`, `Copyable`). Behavior-preserving. | none |
| **CORE-2A** | Fixed-width integers: `Int8…Int64`, `UInt8…UInt64`, `UInt`; compatibility with `Int`. | CORE-1 |
| **CORE-2B** | `Float32`; `%`; `checkedRemainder`; float special values and precision rules. | CORE-2A for integer conversions |
| **CORE-3** | Generic `struct` and `enum` declarations, monomorphized. Evaluate and decide the `Result` generalization. | CORE-1, CORE-2A |
| **CORE-4** | Protocol method requirements, `Self`, `mutating fn`, methods in `struct`/`enum` bodies, static dispatch only; stored `var`/`const` fields and computed properties ([approved 2027-01-01](CORE_EXPRESSIONS_DESIGN.md#55-stored-and-computed-properties-p4), design pending). | CORE-3 |
| **CORE-5** | Builtin `Hashable` (derived, explicit conformance); prelude design; `Set` and `Dictionary` in `Std.Collections`, internal until CORE-10a. | CORE-4 |
| **CORE-6** | Typed catch, opt-in, compatibility-preserving. | CORE-1; independent of CORE-3 to CORE-5 |
| **CORE-7** | `switch` as an expression with `case PATTERN:` branches. | CORE-1 |
| **CORE-8** | Literal and range patterns for primitive payloads and `Int`/`String`/`Char` switches. | CORE-7 |
| **CORE-9** | Closures: stage 1 non-capturing; stage 2 capturing with call-scoped borrows. | CORE-3 (generic higher-order APIs), CORE-4 |
| **CORE-10a** | Nested place assignment on `var` roots; CoW uniqueness rules. Gate for publishing `Set` and `Dictionary`. | CORE-1 |
| **CORE-10b** | Field places through `borrow mutable` parameters. | CORE-10a |
| **CORE-11** | Associated types and the `Iterator` protocol; `for` generalized over it. | CORE-4, CORE-9 |
| **CORE-12** | `defer` lowered to existing exit edges. | none |
| **Public Bytes** | Independent public value type; surface and ownership details stay open until documented in main. | CORE-2A; integrated contract (§15) |
| **Later** | `deinit`, value generics, full `comptime`, `extension`, formatter. | owner decisions |

The CORE-2 technical design (integers, floats, operators, cross-component contracts, and pending decisions D1–D15) is in [`CORE_2_NUMERICS.md`](CORE_2_NUMERICS.md).

Changes from the first draft: the first draft placed typed catch inside CORE-3 and numbered switch expressions as CORE-6. Typed catch is now CORE-6 and switch expressions CORE-7 onward.

---

## 12. Acceptance criteria per stage

Common to every stage:

- Every existing test passes unchanged, including diagnostic text and spans, unless the diagnostic is the subject of the stage.
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace --locked` pass on macOS ARM64. The required Ubuntu 24.04 CI passes before merge. Fedora 44 CI runs after merge, and a stage is accepted only once that run on `main` passes; a manual dispatch can check a branch earlier.
- Each new behavior has a positive test, a negative test (rejected input with a source-located diagnostic), and an ownership test when values are created or dropped.
- No `unsafe` code without a safety explanation.
- Frontend changes run the lexer and parser fuzz targets (`fuzz/README.md`).
- Functional and structural changes are separate commits.
- The stage report follows `docs/release-report-template.md` for evidence.

Stage-specific criteria:

- **CORE-1:** no behavior change; one builtin-name list; protocol names are typed and not compared as raw strings in analyzer logic outside the registry; diagnostics and spans identical; `Hashable` not yet in the registry; generic and ownership tests unchanged.
- **CORE-2A:** each width has `MIN`/`MAX` tests; overflow traps in Debug and Release; `checked*` returns `Result`; explicit conversions return `ConversionError` on failure; no implicit signed/unsigned conversion; LLVM output verified on macOS and Fedora.
- **CORE-2B:** `%` traps on zero divisor, and the `MIN % -1` rule is fixed in the CORE-2 design document before implementation; `checkedRemainder` distinguishes zero divisor and overflow; float NaN, infinity, and negative zero tests; conversion precision rules tested.
- **CORE-3:** `struct Box<T>` and `enum Maybe<T>` compile; mismatched instances are rejected; recursive inline generic layout is rejected; `Result` behaves identically on existing programs; the `Result` alternatives are compared with measured diagnostics and compile time before one is chosen; instance symbol names are deterministic.
- **CORE-4:** a method requirement is checked against each conformance; `Self` resolves to the conforming type; a missing or mismatched method is a diagnostic; `mutating fn` on a non-`var` receiver is rejected; read methods cannot mutate; no dynamic dispatch.
- **CORE-5:** `Hashable` requires `Equatable` (missing is a diagnostic); conformance is explicit; derivation fails with a diagnostic when a field is not `Hashable`; hash and equality agree on a property test set; the prelude has tests for shadowing and missing imports; `Set` and `Dictionary` are internal and not released.
- **CORE-6:** all existing untyped `catch error` programs compile and print the same output; the typed form is accepted only when it matches the single failure type; ambiguous `do` bodies are rejected; task join and cancellation tests unchanged.
- **CORE-7:** exhaustive expressions compile; a non-exhaustive expression is rejected; branch types must agree; no `=>` accepted.
- **CORE-8:** literal patterns require `default` unless exhaustive; equality on primitive payloads matches `==`.
- **CORE-9:** stage 1 passes function values to generic functions; stage 2 rejects a borrowing capture that escapes the call; owned captures are moved exactly once.
- **CORE-10a:** `b.items[0] = 9` on a `var` root compiles; tests cover unique and shared storage, nested values, and copy independence; the performance measurement from §9 is recorded before `Set` and `Dictionary` are published.
- **CORE-10b:** borrowed field mutation passes the overlapping-argument tests.
- **CORE-11:** `for` over a user type that conforms to `Iterator`; `map` and `filter` over arrays with closures; no regression in ranges, arrays, and strings.
- **CORE-12:** `defer` runs on normal exit, `return`, the `try` error path, and `break`; order is reverse of declaration; control transfer inside `defer` is rejected.

---

## 13. Owner decisions

Approved by the owner on 2026-12-23. Status column: **Approved** (as recommended), **Modified** (approved with the change shown), or **Closed**.

| # | Topic | Decision | Status |
| --- | --- | --- | --- |
| 1 | Generic syntax | `struct Box<T>` with the same `<T: Protocol>` constraints as functions | Approved |
| 2 | Empty literals | `[]` typed by annotation for `Set`; `[:]` for `Dictionary` | Approved |
| 3 | `Hashable` conformance | Derived first; explicit conformance required; `Equatable` required | Modified (explicit conformance and `Equatable` requirement made explicit) |
| 4 | Hash function and seed | Randomized seed for `Dictionary`, with an internal deterministic test mode; iteration order unspecified | Approved |
| 5 | Collections placement | Implemented in `Std.Collections`; fundamental types exposed through an automatic prelude without mandatory explicit imports. Prelude contents proposed as `Array`, `Set`, `Dictionary`, `Result`, `Bytes`, pending confirmation | Modified |
| 6 | `Bytes` | Public independent type; may use `Array<UInt8>` internally provisionally; no layout/ABI commitment or permanent public typealias | Modified |
| 7 | Typed catch | Untyped `catch error` unchanged; typed catch opt-in and additive; must match the single failure type; ambiguous bodies rejected | Modified (inference rule replaced for compatibility) |
| 7a | Typed catch spelling | Not yet decided. Candidate: `catch error: ParseError` | Pending |
| 8 | Closure syntax | `{ (value: Int) -> Int in … }`, named parameters, `$n`, `fn` literals, contextual typing and trailing closures ([design](CORE_EXPRESSIONS_DESIGN.md#4-braces-closures-and-blocks-d1)); not implemented. Amended 2027-01-01 (#241); the original decision excluded `$0` from v1 | Modified |
| 9 | Closure capture default | Borrow-only capture in stage 2 until an escape rule is proven | Approved |
| 10 | `switch` expression | A branch takes several statements and its value is the final expression; `default:` required unless patterns are exhaustive; not implemented. Amended 2027-01-01 (#241); the original decision allowed one expression per branch | Modified |
| 11 | `defer` and suspension | No `await` inside `defer` in v1 | Approved |
| 12 | Receiver model | Swift-style `mutating fn` with implicit receiver; lowered internally to `borrow mutable self`; read methods borrow the receiver | Modified (from explicit `borrow mutable self` to implicit `mutating fn`) |
| 13 | Remainder `%` | Trap semantics like division; `checkedRemainder` returns `Result` | Direction approved; implemented (`ce25237`) before the unary-minus change, whose interaction with `%` is specified in [the A1 specification](research/A1_UNARY_PRECEDENCE_SPEC.md) |
| 14 | Redundant spellings | All existing operators and their equivalences are kept (`??`/`otherwise`, `||`/`or`). The Ashe Source, Compact, Semantic, and Context architecture is deferred | Closed |
| 15 | Builtin protocols | `Equatable`, `Copyable`, `Hashable` initially. User-defined protocols remain open for later | Modified (adds `Hashable`; registry entry in CORE-5) |
| 16 | Fixed-width exposure to C | Not in CORE-2A. A separate ABI stage decides exposure in `@export` signatures | Approved |
| 17 | Documentation corrections | `SYNTAX.md` closures marked as a proposal; ownership-mode statement corrected | Approved (applied) |

Open items that the owner must still resolve before their stages:

- **7a:** typed catch spelling (CORE-6).
- **5a:** confirm the prelude contents (CORE-5).
- **6a:** the public `Bytes` surface and cross-component ownership contract, documented in integrated `main` (§15).

---

## 14. CORE-1 proposal

**Goal:** make later stages cheaper without changing behavior.

**Scope:**

1. One builtin type-name registry replacing the three duplicated lists in `declarations.rs`.
2. A typed `BuiltinProtocol` for `Equatable` and `Copyable`, replacing raw string comparisons in analyzer logic. Diagnostic text is unchanged.
3. `Hashable` is not added. Adding it now would change the current `protocol Hashable is not available` diagnostic (see §3.3).
4. `Result` resolution keeps its existing name check. Only the name list moves to the registry.

**Not in scope:** new types, new syntax, new diagnostics, `Hashable`, changes to the IR `Type`, changes to the IO line's files.

**Files:** `crates/ashe-semantics/src/analyzer/` (registry module and its consumers). No change to `ashe-ir`, `ashe-codegen-llvm`, or `ashe-cli`.

**Acceptance:** all tests pass unchanged; one builtin-name list; no raw `"Equatable"`/`"Copyable"` comparisons in analyzer logic outside the registry; Clippy, fmt, and `git diff --check` clean; no change to fuzzing inputs.

**Risk:** low, but the change touches shared analyzer modules, so it must not be merged alongside IO work that edits the same files.

**Commit:** one refactor commit (`refactor(semantics): centralize builtin type and protocol names`), with no AI co-author trailer (AGENTS.md).

---

## 15. Component boundaries and integration through main

CORE, IO, AI-Native, and CI/CD work independently. `origin/main` is the only shared source of truth. A contract that crosses components must be documented and integrated in main before a later PR relies on it; no agent must communicate directly, rebase another line, or wait for an unmerged branch. An independent line can continue with work that does not depend on the missing integrated contract.

| Boundary | Owning concern | Integrated contract / current limit |
| --- | --- | --- |
| Language types and errors | CORE owns `UInt8`, public `Bytes`, typed errors and source semantics | `Bytes` is not implemented. Current `throws`/taskgroup behavior remains authoritative until a new contract is integrated. |
| Runtime buffers and provider | IO owns private buffer lifetimes, pointer-plus-length bridge, provider limits, HTTP transport and cancellation handshake | Private providers remain replaceable implementation choices; a public `Bytes` layout or ABI is not established. |
| Shared semantic/IR types | The shared AST/semantic/IR types must express cross-component contracts | Change only against current main; do not depend on an open PR's type edits. Keep language semantics out of providers/backends. |
| Async errors and ownership | CORE owns public error semantics; IO/runtime must preserve integrated task join/cancellation/error-selection | Any future error-value representation needs explicit payload ownership, destruction and ABI tests. |
| CI and measurements | CI/CD owns reproducible checks and platform evidence | Ordinary checks run in PR CI; expensive research benchmarks are local and opt-in, not routine CI. |

### Owner-approved architecture directions (design only)

The following direction index is separate from the numbered CORE decisions and does not finalize public semantics:

| Direction | Status in CORE | Required next design/evidence |
|---|---|---|
| D1 — unary minus precedence | Approved and implemented: tighter than multiplication, specified in [the A1 specification](research/A1_UNARY_PRECEDENCE_SPEC.md) | Grammar, associativity, `Int.min`, overflow, division/remainder edge cases and compatibility tests before remainder (`%`) implementation |
| D2 — informative traps | Approved direction for Debug and Release | Reason encoding, optional source location, success-path cost, flush/order, concurrent output, FFI/runtime sources and path privacy |
| D3 — typed error values | Approved direction to extend CORE-6 | Representation/payload ownership/ABI, propagation/destruction/composition/conversion/exhaustivity; no implicit conversions or unions approved |
| D4 — noncopyable resources | Design approved | Move/partial initialization, exactly-once destruction, error/early exits, async/cancel/taskgroups, FFI and `defer`; syntax not fixed |
| D5 — HTTP Client ownership | Open | Compare exclusive owner, shared reusable handle and service/actor models against provider lifecycle and concurrency contracts |
| D6 — efficient text accumulation | Capability approved as an objective | Internal append/reserve/UTF-8/formatting investigation independent of method syntax; public API not approved |
| D7 — enum storage | Direction approved to have correct efficient private layout before ABI stability | Compare tagged layout, payload alignment, ownership/drop and nested cases; niche packing may follow measurements |
| D8 — related diagnostic locations | Direction approved for JSON diagnostics | Optional related ranges, source mapping, path/privacy policy, LSP encoding and version compatibility |

### Cleanup scaling and IR verification

The research recorded 16.8 s for 400 fallible calls versus 0.46 s for a throwaway cleanup prototype, on one macOS ARM64 host. It is preliminary and does not describe current implemented performance. Before selecting an IR representation, reproduce on Linux, record growth of IR and compiler stages, and compare cleanup trees, DAGs and shared CFG blocks. Keep the final representation open.

Add an explicit IR-verification stage before LLVM emission. The source semantic analyzer remains responsible for user-program legality; the IR verifier checks internal invariants and does not duplicate name/type/borrow analysis. Verify that lowering preserves semantic types and ownership transfers; that initialized/moved/partial resources agree at joins; that no value is used after move, destroyed twice, destroyed uninitialized, or left live/pending at terminal exits; and that cleanup order, temporaries, error exits, async frames, cancellation and taskgroups are consistent. Validate transformations before/after, then have LLVM translate the verified contract rather than reconstruct ownership. Extend tests to future destructors and `defer` only when those features enter scope.

The prototype's 200 generated programs are preliminary. Its CLI exact-block-count test fails and is not to be removed or weakened; determine whether block count is contractual and, if not, replace it with stronger resource identity, drop-count, verifier and runtime-equivalence assertions. Require growth tests, differential behavior and ASan/UBSan; add TSan where a supported threaded path exists. The detailed finite work units belong in the existing `ROADMAP.md` cross-cutting section; this section records CORE-owned contracts only.

---

## Appendix A: probe results

Built from `origin/main` at `3066814`. Each probe is a single program run with `ashe check` (or `ashe run` where noted).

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

## Appendix B: sources

Primary sources were preferred. Where a section could not be read directly in this pass, that is noted.

- Rust `Hash` contract: https://doc.rust-lang.org/std/hash/trait.Hash.html
- Rust closure types and Fn/FnMut/FnOnce: https://doc.rust-lang.org/reference/types/closure.html
- Rust 2021 disjoint captures: https://doc.rust-lang.org/edition-guide/rust-2021/disjoint-capture-in-closures.html
- Swift `Hashable`: https://developer.apple.com/documentation/swift/hashable
- Swift SE-0413 typed throws (check toolchain status before citing): https://github.com/apple/swift-evolution/blob/main/proposals/0413-typed-throws.md
- Swift `defer` compiler tests: https://sources.debian.org/src/swiftlang/6.1.3-1/swift/test/stmt/defer.swift
- Go generics implementation, GC-shape stenciling: https://go.googlesource.com/proposal/+/master/design/generics-implementation-gcshape.md
- Go 1.18 dictionaries and GC-shape stenciling: https://go.googlesource.com/proposal/+/master/design/generics-implementation-dictionaries-go1.18.md
- Zig error sets (secondary summaries; official pages consulted were older versions): https://ziglang.org/documentation/0.11.0 and https://github.com/ziglang/zig/issues/2971
- Zig comptime (official master page reachable, section not readable in this pass): https://ziglang.org/documentation/master ; overview: https://kristoff.it/blog/what-is-zig-comptime/
- Mojo ownership and argument conventions: https://docs.modular.com/mojo/manual/values/ownership

Not researched in this pass: Ruby and Nim (see §3.14). Kotlin, C, and C++ are researched for CORE-2 in the separate CORE-2 design document.

Repository documents referenced: `docs/SYNTAX.md`, `docs/SEMANTICS.md`, `docs/MEMORY_MODEL.md`, `docs/OPEN_QUESTIONS.md`, `docs/LANGUAGE_OVERVIEW.md`, `docs/STATUS.md`, `docs/ARGUMENT_LABELS.md`, `docs/V0.8_A_DATA_BOUNDARY.md`, `docs/V0.9_IO0_PROVIDER_CONTRACT.md`, `docs/ROADMAP.md`, `docs/OWNERSHIP_AUDIT.md`, `docs/performance.md`, `docs/reuse-decisions.md`, `AGENTS.md`.
