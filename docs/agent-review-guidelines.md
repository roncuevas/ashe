# Durable design guidance from the 2026-12-15 review

Source: the complete owner-provided `ASHE_REVIEW.md` review. This short guide preserves durable direction; it is not a release audit or a replacement for the language specifications.

## Design invariants

- Prefer readable, low-ceremony syntax, static safety, deterministic ownership, native performance, and low total AI-assisted development cost. Keep Rust Edition 2024, textual LLVM IR, Clang, and macOS/Fedora support. Do not introduce MLIR or LLVM bindings without measured need and approval.
- Ordinary integer arithmetic must be checked and trap on runtime overflow consistently in debug and release. Never allow silent wrapping or undefined behavior by default. Diagnose invalid constant expressions at compile time. Recoverable checked arithmetic must use `Result`; wrapping and saturating behavior must be explicit. Keep `throws`/`try` for recoverable operations; do not add ordinary arithmetic or bounds failures to the error system.
- Confirmed checked APIs are `checkedAdd`, `checkedSubtract`, `checkedMultiply`, and `checkedDivide`; `Result<T, E>` has `success` and `failure`. Checked division distinguishes division by zero from quotient overflow. Wrapping and saturating variants cover addition, subtraction, and multiplication. Ordinary array subscripting traps on invalid bounds; `checkedAt(index)` returns `Result<Element, BoundsError>`. Extend these rules to other integer types as they are implemented.
- LLVM may eliminate overflow and bounds checks only when it proves they are unnecessary. Never encode unproven assumptions as `nsw`/`nuw`, undefined behavior, or silent wrapping.
- Use `const` and `var` for bindings. Optional binding uses `if const name = value`; `if let` is not an alias. Preserve the confirmed ownership forms `borrow`, `borrow mutable`, `own`, and `copy`.
- Preserve symbolic and textual operator spellings where approved, with identical precedence and behavior. Existing aliases `or`/`||` and `otherwise`/`??` remain. Do not add proposed operator keywords or force one spelling in the formatter without an owner decision.
- Keep the frontend and typed IR independent of LLVM. Audit ownership and cleanup across temporaries, returns, assignment, errors, loop exits, aggregates, and snapshots; current non-atomic reference counts do not permit cross-thread sharing.
- Reuse established components where they fit. Record material custom implementation choices and their trade-offs. Make cohesive, tested changes without mixing unrelated refactors.

## Evidence and open boundaries

Treat v0.1 and later features as provisional until their release checklist and tests prove the stated scope. Distinguish native Fedora checks from emulated/container checks. Do not claim Rust-equivalent memory safety, a stable ABI, or complete feature support based only on sanitizer or sample-program success. For open public syntax/API names, update the relevant spec and request a decision before freezing them.

See [`STATUS.md`](STATUS.md), [`OPEN_QUESTIONS.md`](OPEN_QUESTIONS.md), [`SEMANTICS.md`](SEMANTICS.md), [`MEMORY_MODEL.md`](MEMORY_MODEL.md), [`SYNTAX.md`](SYNTAX.md), and the applicable [`release checklist`](releases/v0.1.0-checklist.md) for current details and evidence.
