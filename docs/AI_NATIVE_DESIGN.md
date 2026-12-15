# AI-Native Design

Ashe is designed for people and AI coding tools. Its syntax draws on Ruby's expressive readability, Swift's clarity and ergonomics, and Rust's memory safety and performance. Mojo and other systems languages are comparative references for selected implementation trade-offs. These are influences, not compatibility promises.

## Design principles

1. **Human-first readability:** Keep source expressive, descriptive, and easy to understand.
2. **Tokenizer-aware source:** Reduce avoidable token cost without sacrificing clarity. Compare representative source across several existing LLM tokenizers; do not optimize for a proprietary tokenizer.
3. **Semantic consistency:** Prefer predictable syntax, APIs, naming, and language constructs.
4. **Minimal ceremony:** Use type inference and concise constructs to remove redundant declarations and boilerplate.
5. **AI-assisted development:** Provide structured, machine-readable diagnostics and efficient project-context generation.
6. **Canonical representation:** Make formatting deterministic. Any compact representation must be reversible without loss of meaning.
7. **Generation reliability:** Prefer constructs that AI tools can generate correctly on the first attempt, reducing compilation failures and correction cycles.

## Core objective

Minimize the total cost of AI-assisted software development: input tokens, output tokens, reasoning iterations, compilation failures, and correction cycles. Preserve runtime performance, memory safety, and human readability as constraints.

These principles guide evaluation; they do not add syntax or guarantee that tooling exists. Measure token-efficiency proposals across tokenizers and review them for readability. Define compact representations only when they are deterministic and reversible. Build structured diagnostics and context-generation tools as independently testable work, and evaluate language and tooling changes by their effect on first-attempt correctness and total correction effort.
