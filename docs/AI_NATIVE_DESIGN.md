# AI-Native Design

Ashe aims to make software inexpensive to create and maintain with both people and AI coding tools. Its syntax combines Ruby's expressive readability, Swift's clarity and ergonomics, and Rust's safety and performance. These are design influences, not compatibility promises.

## Principles

- **Human-first readability:** Keep names, control flow, and diagnostics easy to understand.
- **Tokenizer-aware source:** Reduce avoidable token cost without trading away clarity. Compare source forms across several existing LLM tokenizers; do not optimize for a proprietary tokenizer.
- **Semantic consistency:** Reuse predictable syntax, APIs, and naming rules across the language and standard library.
- **Minimal ceremony:** Infer types where unambiguous and avoid redundant declarations.
- **Machine-friendly tooling:** Provide structured diagnostics and efficient ways to collect relevant project context for AI-assisted development.
- **Canonical representations:** Define deterministic formatting and, where useful, compact forms that can be expanded back without losing meaning.
- **Reliable generation:** Prefer constructs that are easy to generate correctly and that reduce compile failures and correction cycles.

## Objective

Minimize the total cost of AI-assisted development: context and output tokens, reasoning iterations, compilation failures, and correction cycles. Preserve human readability, runtime performance, and memory safety as hard design constraints.

These principles guide evaluation; they do not by themselves add syntax or guarantee tooling capabilities. Token-efficiency proposals should be measured across tokenizers and reviewed for readability. Compact representations must remain deterministic and reversible before becoming part of the language or tools. Diagnostics and context-generation features should be implemented in the compiler and tooling roadmap as independently testable capabilities.
