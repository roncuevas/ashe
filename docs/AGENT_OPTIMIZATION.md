# Ashe — Reuse-first engineering and token efficiency

## Mission
Act as a compiler engineer, not a framework inventor. Deliver small, tested increments of Ashe. Optimize development time, compiler latency, generated program performance and total LLM tokens independently. Prefer mature open-source components over custom implementations when they satisfy the specification. Never rewrite working code merely to adopt a new dependency.

## Non-negotiable language constraints
- Preserve existing specifications and tests; inspect them before editing. `const` for immutable bindings, `var` for mutable bindings; never `let` in Ashe source. `fn`, braces, no mandatory semicolons, static typing with inference where specified.
- Ruby-like readability, Rust-like ownership and borrowing, no GC, LLVM backend, hybrid foreign-language interoperability. Preserve existing ownership, lifetime and concurrency decisions; do not infer unspecified semantics.
- Rust implementation syntax is not Ashe syntax. Swift/Kotlin bindings are long-term goals, not a reason to build everything now.
- Do not change public grammar, ABI, safety rules or licensing policy without approval. Record unresolved decisions separately.

## 1. Audit before implementing
Read AGENTS.md, specifications, Cargo manifests, lockfile and relevant tests. Inspect git status and preserve user changes. Run the existing targeted tests and record baseline timings. Search existing modules with rg and symbol navigation before adding code. For each missing component, compare: existing internal implementation, dependency, upstream adaptation, small custom implementation. Choose the simplest option that meets correctness and performance. Record upstream URL, exact tag/commit, license, compatibility, maintenance and reason for choice. Prefer dependency APIs over vendoring; never copy entire compilers. Review transitive licenses and preserve notices; do not assume public repositories are permissively licensed. Do not execute untrusted upstream scripts.

## 2. Reference repositories and reuse candidates
These are candidates, not mandatory dependencies. Verify current APIs, licenses, supported Rust/LLVM versions and exact paths before adoption.

| Area | Upstream | Action |
|---|---|---|
| Lexer | https://github.com/maciejhirsz/logos | Prototype generated DFA lexer if existing lexer is absent or measured bottleneck; compare against current implementation. |
| Rust lexer and ownership | https://github.com/rust-lang/rust | Study compiler/rustc_lexer and MIR borrow checking; reuse concepts, not the whole compiler or unstable internals. |
| Ruby readability/parser | https://github.com/ruby/prism | Study error recovery, spans, lexer modes and test fixtures; do not import Ruby grammar into Ashe. |
| Julia concision | https://github.com/JuliaLang/JuliaSyntax.jl | Study token kinds, lossless trees and parser diagnostics. |
| Lua minimal grammar | https://github.com/lua/lua | Study llex.c and lparser.c for compact lexical and parsing design. |
| Swift syntax | https://github.com/swiftlang/swift-syntax | Study trivia preservation and source-accurate syntax trees. |
| Parser | https://github.com/zesterer/chumsky | Evaluate combinators versus existing recursive descent/Pratt parser; avoid migration without benefit. |
| Lossless CST | https://github.com/rust-analyzer/rowan | Evaluate when formatter, refactoring or IDE support requires trivia-preserving trees. |
| Incremental queries | https://github.com/salsa-rs/salsa | Evaluate after measuring repeated semantic analysis. |
| IDE architecture | https://github.com/rust-lang/rust-analyzer | Study event-based parsing, incremental analysis and separation of syntax/semantics. |
| LLVM | https://github.com/TheDan64/inkwell ; https://github.com/tari/llvm-sys.rs ; https://github.com/llvm/llvm-project | Use existing LLVM APIs; verify LLVM 22 compatibility on arm64 macOS and CI before selecting bindings. Do not implement optimizations LLVM already supplies. |
| Diagnostics | https://github.com/brendanzab/codespan ; https://github.com/zesterer/ariadne | Reuse source-span rendering; add structured diagnostic output separately. |
| Rust interop | https://github.com/mozilla/uniffi-rs ; https://github.com/mozilla/cbindgen ; https://github.com/dtolnay/cxx | Study generated adapters, ownership and stable boundaries. None provides arbitrary Rust crate interoperability automatically. |
| Token measurement | https://github.com/openai/tiktoken ; https://github.com/huggingface/tokenizers | Reuse existing BPE/tokenizer implementations and exact vocabularies; do not write a new BPE engine. |
| Testing | https://github.com/proptest-rs/proptest ; https://github.com/rust-fuzz/cargo-fuzz ; https://github.com/bheisler/criterion.rs | Property tests, fuzzing and reproducible performance benchmarks. |

## 3. Compiler lexer performance
Keep compiler tokens separate from LLM tokens. Use byte offsets and spans into source instead of allocating a String for each token. Intern identifiers only where useful. Consider compact token enums, contiguous buffers, ASCII fast path with correct Unicode fallback, deterministic longest-match rules and avoiding unnecessary backtracking. Preserve comments/trivia and newlines where semantically or tooling-relevant. Benchmark before adding SIMD, unsafe code, parallel lexing or incremental parsing. Never weaken UTF-8 handling or error recovery. Test interpolation, nested comments if specified, malformed literals, CRLF, Unicode, operator ambiguity and EOF. Compare token streams and spans against baseline. Measure MB/s, allocations, peak memory and p50/p95 latency on real files and malformed input.

## 4. LLM token efficiency
External model vocabularies cannot be changed by Ashe. Faster tokenization does not imply fewer tokens. Use tiktoken o200k_base and cl100k_base as reproducible baselines; use Hugging Face tokenizers with pinned tokenizer.json for selected open models. Use provider token-count endpoints where available for closed models; otherwise mark unsupported, never substitute another tokenizer and label it exact. Count source without chat special tokens, and separately measure full agent usage including tool calls, prompts, retries and cached tokens. Pin versions and vocabulary hashes. Cache counts by source hash + tokenizer identity + options; batch independent files, but do not assume counts of concatenated fragments are additive.

Build an offline benchmark tool first (Python tiktoken is acceptable for tooling; integrate Rust only if needed). Compare equivalent programs in Ashe, Ruby, Python, Julia, Lua, Swift, Rust and Kotlin. Include HTTP/JSON, collections, errors, generics, ownership, async, modules and realistic multi-file projects. Use identical observable behavior, document library differences and count imports/dependencies separately as well as total. Compare canonical formatting and compact formatting, with and without comments as separate scenarios. Measure snake_case vs camelCase, keyword alternatives, type inference, delimiters, whitespace, closure syntax and boilerplate. Do not change approved syntax based on a single microbenchmark. Use held-out tasks, report median and distribution, and preserve human-readable names. Optimize correctness and total agent tokens over raw source length.

Optional research only: train a BPE/Unigram tokenizer using Hugging Face on a licensed Ashe corpus if a custom model is planned. Evaluate held-out compression, vocabulary size, Unicode coverage and round-trip fidelity. A new vocabulary requires compatible model training/adaptation; it cannot reduce billed tokens of existing external APIs. Do not prioritize this for the compiler MVP.

## 5. AI-facing tooling
Proposed commands (adapt to existing CLI conventions): `ashe tokens`, `ashe format`, `ashe export --compact`, `ashe check --format json`, `ashe context`. Start with a small benchmark script and structured diagnostics before adding commands. Any agent-oriented form must preserve semantic constructs and parse deterministically; do not strip whitespace with regex or treat fewer characters as fewer model tokens. The semantic language model is shared; human `.ashe` remains the only implemented and current repository representation. Ashe will have a second representation for agents ([ADR-005](AI_NATIVE_ROADMAP.md#adr-005-a-second-agent-oriented-representation-is-required)): a first-class syntax whose grammar is not yet selected, not a second language or independent analyzer. Retain comments and source maps if claiming lossless reversibility. Test semantic parse equivalence and same-representation format idempotence. Context generation should select relevant symbols, signatures, dependency edges and diagnostics rather than dumping entire repositories; expand on demand. Keep stable prompt prefixes where provider caching supports them. Never hide necessary safety or ownership context.

## 6. Agent execution protocol
1. Inspect only relevant files and existing decisions; avoid rereading unchanged files or large generated outputs.
2. Make a short plan for the current task; reuse existing abstractions and upstream libraries. Avoid speculative frameworks and premature optimization.
3. Implement one vertical slice at a time. Use targeted cargo check/test while iterating, then full regression checks at integration boundaries. Reuse Cargo build cache; measure clean and warm builds separately. Consider sccache only if measurements justify it.
4. Use concise tool output; retain complete failure logs on disk and inspect relevant sections. Do not suppress failures or skip tests to save tokens. Avoid repeated full builds and repeated dependency downloads.
5. Keep dependencies pinned and minimal; isolate experimental dependencies. No unrelated refactors, no destructive git operations, no automatic commits unless authorized.
6. Report changed files, reuse decisions, tests actually run, baseline versus result, remaining blockers and any unverified assumptions. Never claim an optimization without measurements.

## 7. Implementation order and acceptance gates
- P0: audit repository, establish baseline, create `docs/reuse-decisions.md` and benchmark fixtures. Verify actual LLVM/toolchain versions.
- P1: improve existing lexer only if needed; add regression/property tests and benchmark. No grammar changes.
- P2 initial baseline delivered: token-count benchmark across eight languages and three pinned tokenizer identities, with five single-file tasks (`summary`, `invoice`, `generics`, `array_copy`, and `protocols`), canonical and compact forms each with and without comments, output-equivalence validation, and reproducible CSV/JSON metadata. Five languages ran locally; Julia, Kotlin, and Lua are recorded as unavailable. The shallow scalar-array copy task does not validate general ownership behavior. Add representative HTTP/JSON, async, modules, and multi-file tasks before drawing broad design conclusions.
- P3: structured diagnostics and canonical formatting; add compact export only after semantic-equivalence tests.
- P4: profile compiler and incrementality; adopt CST/query engine only if justified. Prototype Rust interop using one HTTP crate through a generated stable adapter, explicitly handling errors, async and ownership. No arbitrary ABI promises.
- P5: controlled agent benchmark: same tasks, model/version, budget and tools; measure success rate, input/output/reasoning tokens when available, cached tokens, retries, wall time and cost. Include runtime and memory of generated programs.

Acceptance: existing tests pass; new behavior has regression coverage; no safety or semantic regression; benchmarks are reproducible; no invented savings. Establish numerical targets only after baseline. Prefer a simpler implementation if performance is statistically indistinguishable.

## 8. Research links
- Logos: https://github.com/maciejhirsz/logos — generated deterministic lexer, useful candidate for compiler front end.
- Prism: https://ruby.github.io/prism/ — portable error-tolerant Ruby parser.
- tiktoken: https://github.com/openai/tiktoken — existing BPE encodings and token counting.
- Hugging Face Tokenizers: https://github.com/huggingface/tokenizers — reusable tokenizer pipelines and training.
- LLVM language frontend tutorial: https://llvm.org/docs/tutorial/ — reference for lowering and LLVM optimization APIs.
- Rust compiler guide: https://rustc-dev-guide.rust-lang.org/ — reference for compiler queries and borrow checking.

Research status: Logos, Prism, tiktoken and Hugging Face Tokenizers were checked against public upstream descriptions. Other repositories are engineering reference candidates; their exact revisions, licenses and compatibility must be verified by the implementing agent. No Ashe repository was inspected or benchmarked when drafting this brief. Start with P0, not a wholesale rewrite.
