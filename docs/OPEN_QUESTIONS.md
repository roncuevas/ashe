# Open design and implementation questions

Do not silently resolve these questions in code. Propose a decision and record the answer.

## Immediate engineering questions
1. What are the exact Fedora 44 versions of Rust, Cargo, LLVM, Clang, and the CPU architecture?
2. Is LLVM 22.1.8 available on Fedora 44, or should the project standardize on another LLVM 22.1.x patch?
3. Which Inkwell release/features work with the selected LLVM 22 build on both hosts?
4. What CI provider and minimum supported macOS/Linux versions should be used?
5. Should `ashe run` invoke an interpreter/reference evaluator before LLVM codegen exists, or wait for native code generation?

## Language specification questions
1. Exact runtime `OverflowError` reporting details.
2. Conversion range/failure rules for fixed-width integers and floating-point special values.
3. Grapheme-cluster operations for strings.
4. Collection ownership details and mutation operations, including the deferred copying strategy.
5. Exact enum and associated-value syntax for future `switch` support.
6. Exhaustiveness and unreachable-pattern rules for `switch`.
7. Closure capture syntax and default capture semantics.
8. `extension` syntax, coherence, and conflicting implementations.
9. Catch patterns and exact placement of `throws` in function signatures.
10. Protocol composition syntax and dynamic dispatch rules.
11. `Copyable` / `Cloneable` contracts.
12. Class reference ownership and cycle handling.
13. Collection copying strategy, including whether copy-on-write is used.
14. Lifetime annotation syntax.
15. `Sendable`, `Shareable`, and `Syncable` semantics.
16. WASM support and timing.
17. Package version/range semantics, registries, and dependency source resolution.

## Scope questions
- Which language features must be in v0.1 versus later releases?
- Is a small interpreter/reference evaluator useful for testing before LLVM codegen?
- What standard library functionality is required for the first public prototype?
