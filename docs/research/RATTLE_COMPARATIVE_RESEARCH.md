# Rattle comparative research

**Identity verified:** `anthropics/rattle` at `3237c1496bb7566637d2bacf51c67d8c984d4e56`, inspected 2026-12-27. This is the research preview whose repository contains `rattle/`, `antt/`, and `x86-model/`; there may be unrelated homonyms. The project says it is not maintained, is not security-audited, and should not be used for deployment or verification of untrusted code.

## Executive summary

Rattle's central innovation is making formal contracts and proof obligations part of a general-purpose systems language, then proving selected compiler backends preserve MIR semantics down to an x86/Linux model. It is unusually ambitious and the repository contains substantial language/compiler/proof source, not only a proposal. It is not an end-to-end verified source compiler: the front end that lowers source to MIR is trusted and currently has known miscompilation bugs; AnTT's kernel/elaborator/cache are in the trusted base and have known holes; the machine model is assumed to match hardware/OS. Proofs do not cover unproved builds, foreign-code axioms, resource-exhaustion behavior, or all environmental assumptions.

The key lesson for Ashe is smaller than “adopt dependent types”: define semantics and invariants for typed IR transformations, make invalid transformations fail validation, and use proof-oriented contracts in small safety-critical components where the cost is justified. Ashe can pursue an intermediate assurance ladder: structural IR validators, differential tests, fuzzing, sanitizer runs, property tests, and optionally verified local transformations. Keep ordinary application code free of mandatory theorem proofs.

## What the project actually is

The repository README calls Rattle a research preview and says it is not maintained. It describes a Rust-like, dependently typed language whose `requires`/`ensures` contracts and proofs are written in AnTT. AnTT is a dependent type theory/proof assistant in the same repository. The compiler is self-hosted in Rattle but bootstrapped from an AnTT implementation; the final executable is not itself verified.

At the inspected snapshot:

| Capability | Evidence | Correct classification |
|---|---|---|
| Contracts and proof obligations | `rattle/README.md`, program logic, proof-generation/compiler directories | IMPLEMENTED for supported Rattle/MIR features; contract legibility is an explicit open question |
| Types depend on values / AnTT proofs | AnTT and Rattle source/docs | IMPLEMENTED in the research system; steep proof/toolchain requirements |
| Memory safety | borrow checker plus generated proof obligations and backend theorem | CONDITIONAL: applies to verified builds under trusted-base assumptions, not unproved builds; front end can miscompile |
| Verified backend | `compiler/backend/refinement/`, `compiler/backend/README.md`, bootstrap/recheck materials | IMPLEMENTED proof artifacts for documented backend and target, but not a complete verification of source-to-binary behavior |
| Self-hosting | bootstrapping docs and compiler source in Rattle | IMPLEMENTED as described; bootstrap depends on AnTT, Cargo/Rust, Bazel, and trusted build steps |
| 10x faster Debug / <100ms incremental | stated in README as a goal | GOAL, not a demonstrated result in the inspected source |
| Competitive O3 backend | stated goal; demos include preliminary claims | PROJECT CLAIM / preliminary, not independent broad benchmark evidence |
| Verified zlib/ray tracer | examples and proof tree exist; README reports preliminary results | IMPLEMENTED research examples, project-reported; no independent reproduction here |
| All-platform compiler | only x86-64 Linux is supported | NOT IMPLEMENTED outside stated target |

## Architecture and assurance boundary

Rattle separates front-end/compiler crates, logic, proofs, and backend refinement. The program proof is about MIR. The backend theorem carries a MIR-level semantic result to the executable for the supported target and assumptions. The surface frontend is explicitly trusted to produce the intended MIR. Therefore, a theorem about a MIR program does not prove that the text a programmer wrote was compiled to that MIR. This is a critical distinction for Ashe: a validator on an IR can protect transformations after a trustworthy lowering, but cannot by itself establish source-language correctness.

The repository also documents an x86/Linux model whose Lean form is tested rather than proven equivalent to real hardware, and a new AnTT checker whose kernel/elaborator/cache have known issues. Rattle's threat model acknowledges resource exhaustion, machine assumptions, foreign code contracts as axioms, stale caches, and misleading contracts. Its methods are powerful but the trusted computing base is not small merely because backends carry proofs.

### What “verified” does not mean here

- It does not mean every program is verified; `--unproved` is explicitly offered and has no guarantees.
- It does not mean arbitrary source text is faithfully reflected by MIR; frontend correctness is trusted and has known bugs.
- It does not mean foreign functions are proved; their declared contracts become axioms.
- It does not prove liveness under every scheduler, resource bounds, constant-time behavior, or compatibility with physical hardware beyond model assumptions.
- It does not make the toolchain production-safe; the project warns against untrusted code/deployment.

## Lessons Ashe can apply progressively

1. **PREPARE semantic IR invariants.** For each lowering/optimization, specify preconditions, preserved invariants, and observable semantics. Reuse existing ownership verifier and typed IR rather than creating a formal language layer now.
2. **ADAPT translation validation.** Where a transformation is high-risk and a full proof is too expensive, validate the output with structural checks, differential interpretation/execution, fuzzing, and sanitizers. A future verifier can check individual transformations without asking users to prove application code.
3. **EXPERIMENT with optional contracts.** Start in tests or internal APIs: preconditions/postconditions that generate runtime assertions or proof/test obligations. Do not let unchecked optimization assume a contract that was not established.
4. **ADOPT explicit trusted-base documentation.** State which compiler, backend, runtime, FFI and platform assumptions a guarantee covers.
5. **DEFER a dependent type system and proof assistant.** These would deeply shape syntax, compiler and user workflows; the target-user benefit is currently unmeasured.
6. **KEEP ordinary programming approachable.** If Ashe ever adds contracts, make the normal path useful without hand-written proofs and allow assurance to scale in selected modules.

## Potential fit for Ashe

Ashe's current language already has explicit runtime traps, typed `Result`/throws paths for supported cases, source-level DWARF, a typed IR, and ownership cleanup checks. It could benefit from clearer IR semantics and validators, especially around cancellation and destruction. The codebase should not add a general theorem prover or use “formally verified” for sanitizer/differential coverage.

An incremental assurance ladder could be:

| Level | Evidence | Applies to |
|---|---|---|
| 1 | Type/ownership rules plus positive and negative tests | user-visible language behavior |
| 2 | IR invariant checker and bounded generated programs | lowering and cleanup correctness |
| 3 | Property-based/differential testing against an interpreter/reference | arithmetic, parsing, and transformations |
| 4 | Fuzzing, ASan/UBSan/TSan where applicable, deterministic race model | unsafe boundaries and runtime/provider interactions |
| 5 | Translation validation or small machine-checked proofs | selected optimization/ABI/runtime components |
| 6 | End-to-end compiler and platform proof | only if a concrete high-assurance target justifies a very large TCB and maintenance commitment |

Each level adds different evidence. None makes all other levels unnecessary.

## Benchmarks and maturity

The README's compiler-speed goals (10x Rust Debug, under 100 ms for incremental rebuilds) are goals. The README mentions a verified zlib and ray-tracing demonstrations; the results are project-authored and described as preliminary in places. A proper comparison needs equivalent algorithms and contracts, versions, hardware, flags, warm/cold caches, proof mode, compile time, binary size, memory, and output correctness. Rattle's 4–6 hour bootstrap and long full test/proof commands are material developer costs from its own README, not evidence of poor runtime speed.

The repository itself states “research preview. Not maintained.” and warns of known holes. Ashe should treat it as a source of assurance architecture, not a competitor whose product maturity or general speed has been established.

## References

- Exact repository snapshot: <https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56>.
- Top-level overview, goals and limits: <https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/README.md>.
- Rattle compiler structure/bootstrapping: <https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md>.
- Threat model: <https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md>.
- Backend refinement: <https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/refinement>.
- AnTT trusted base: <https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/README.md>.
- Related work: <https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/RELATED_WORK.md>.

## Open questions

- Which Ashe invariants are sufficiently valuable and bounded for a machine-checked proof?
- Can translation validation fit the current LLVM text/Clang boundary without a new runtime dependency?
- What is the smallest proof-producing component that would reduce a demonstrated safety or compiler-correctness risk?
- How will proof cache integrity and invalidation be made part of the trust boundary if Ashe adopts any proof artifact?

## Phase 2: a progressive assurance path for Ashe

**Ashe baseline:** integrated `main` `1b88ca44c62417b3aee0ef969d46e9658fd84526`. Rattle stays pinned to the exact research snapshot above. No Rattle build, proof run or benchmark was attempted in this phase.

### Concrete ideas and fit

| Rattle idea | Ashe-compatible form | Current architecture fit | Required changes / risks | Recommended proof step |
|---|---|---|---|---|
| Formal semantics for the IR | A finite written semantics for observable typed-IR operations, ownership transfers, drops, checked arithmetic, traps and task outcomes. | Strong fit: `ashe-ir` exists, lowering is explicit, codegen consumes IR, and ownership/drop logic already has finite tests. | The current IR has spans and target-adjacent ABI tags and includes only a supported subset; a specification must scope claims to that subset. | **PREPARE** an IR invariant and behavior table per operation/control-flow family. Keep source-to-IR correctness separate from later backend correctness. |
| Preconditions/postconditions | Internal function/transform contracts and test assertions; optionally runtime assertions for debug/test. | Fits Rust module APIs and test harness without changing public Ashe syntax. | Assertions are not proofs; generated assumptions must never erase safe checks unless validated. | **ADOPT** contracts for high-risk internal ownership/transform functions where it removes ambiguity and can fail closed. Keep proof obligations out of user syntax for now. |
| IR transform validation | Validate structural invariants after lowering/optimization, compare before/after behavior on generated cases, or verify LLVM with its verifier where applicable. | Structural validation can sit between `ashe-ir` transforms and backend; current pipeline has no general Ashe optimization pass framework. | LLVM verifier checks LLVM well-formedness, not Ashe semantic preservation. A differential runtime oracle is needed for behavior. | **ADAPT** translation validation in a bounded transformation test, not a general pass manager. Verify output/traps/errors/drop exactly on deterministic cases. |
| Gradual/formal verification | Scale from negative/positive tests to property-based generation, fuzzing, sanitizer runs, differential execution, then a proof of one bounded helper. | Fits current CI/fuzz and finite stage gates. | Toolchain/proof cache becomes part of trusted computing base; one verified helper does not prove the whole compiler. | **ADOPT** the assurance ladder in test documentation; **EXPERIMENT** only on a critical, bounded unsafe/ownership path with clear threat model. |
| Safe elimination of checks | Prove or validate preconditions before lowering a checked operation to an unchecked backend form. | Compatible with confirmed integer/array semantics and LLVM optimization. Existing guidance allows LLVM to remove checks only when it proves preconditions. | Incorrect no-overflow/no-bounds assumptions can create undefined behavior or violate Release semantics. | **KEEP** current rule. Add negative boundary cases and differential Debug/Release tests; any Ashe-level check removal needs proof or translation validation. |
| Agent-assisted test/proof generation | Ask an agent to propose tests, counterexamples or candidate proof steps; require deterministic replay and independent verifier. | Tooling can read current IR and tests, later via AI query contracts. No formal proof engine is required for this workflow. | Agent-generated tests can miss cases, mirror implementation bugs or be brittle. Never trust generated proof text without a small trusted checker. | **PREPARE** machine-readable invariants and minimized reproducible failures; validate with existing test runner/fuzzer and independent review. No public promise of AI-generated proofs. |
| Dependent types / AnTT | Could encode value-indexed invariants and machine-check contracts. | Not compatible as a small addition; it would reshape public type syntax, elaboration, diagnostics, proof artifacts and compiler TCB. | Steep learning curve, proof maintenance and experimental dependency. Rattle's own assurance limits show its proof layer is not end-to-end verification. | **DEFER**; no user-facing dependent type or theorem proof requirement without a target user need and assurance plan. |
| Verified backend | Proofs for selected IR-to-machine refinements could strengthen a high-assurance subset. | Not a drop-in for current textual LLVM/Clang pipeline; Rattle proves a constrained target/model path and trusts source frontend. | Large formal model, target restrictions, proof maintenance; cannot prove untrusted frontend unless that boundary is included. | **DEFER** full backend verification. Consider only after a high-assurance workload exists and one smaller transformation proof is useful. |

### Distinguish proof layers

1. **Parsing/language validity:** parser and semantic tests show tested behavior, not a proof that source text is lowered correctly for all inputs.
2. **Lowering correctness:** a contract or translation-validation test can check that a bounded `ashe-ir` fixture preserves a specified source semantic case.
3. **Optimization correctness:** a validator can check a transformation's output against its stated input/output semantics; LLVM's verifier alone does not do this for Ashe.
4. **Backend refinement:** a theorem for IR-to-machine code applies only to its supported IR operations, target, model and trust assumptions.
5. **Runtime/FFI:** external providers and foreign functions remain assumptions or require separate contracts/tests.

A formal IR definition would help only if it makes actual transformations and test or proof obligations clearer. It should not become a requirement for every Ashe developer. A full Rattle-like proof assistant would fundamentally change the public language and trusted toolchain; a bounded IR validator, differential tests and sanitizer evidence do not.

### Reproduction decision

Published Rattle Debug-speed and sub-100 ms incremental statements are goals in the pinned README, not reproduced results. The project itself warns it is an unmaintained research preview, requires a long bootstrap/proof stack, supports a constrained target and documents trusted frontend/proof-kernel holes. Those requirements, plus lack of equivalent Ashe/Rust workloads and exact compiler/toolchain/host alignment, make a benchmark run here poor value and potentially misleading. No benchmark was run. A future comparison is reasonable only after an Ashe representative workload, exact output checks, versions, flags, warm/cold cache state, build duration/RSS/binary size and safety-contract equivalence are all defined.

### Recommendation

**ADOPT** explicit trusted-base statements and internal contracts; **ADAPT** IR semantics/invariant tables and bounded translation validation; **EXPERIMENT** with generated differential tests for arithmetic, ownership/drop and cancellation; **DEFER** dependent types and end-to-end verification. Keep “verified”, “fuzzed”, “sanitized” and “tested” as distinct claims in release evidence.

## Phase 3: independent reading

**Disclosure:** Rattle is published by Anthropic, which also makes the model that wrote this section. Same commit as above. It was not built or run. Context is in [`INDEPENDENT_ARCHITECTURE_REVIEW.md`](INDEPENDENT_ARCHITECTURE_REVIEW.md).

| Earlier finding | Verdict | Detail |
|---|---|---|
| Not end-to-end verified; the frontend is trusted | CONFIRMED | Its documents say the frontend miscompiles some programs |
| Speed statements are goals | CONFIRMED | No independent figures found |
| Defer dependent types | CONFIRMED | They would reshape the whole language |
| Validate IR transformations | COMPLEMENTED | Start with the cleanup-sharing change below |

**Additional findings**

- The repository states it is unmaintained. A community continuation exists at `rattle-foundation/rattle`; it was not reviewed.
- Its borrow checker is outside the verified part, so its proofs do not vouch for that checker.
- Its related-work notes describe two representation choices useful to Ashe: item identity based on a path, and spans relative to the enclosing item. Both fit a later incremental design.
- It keeps drops and drop flags explicit in a control-flow IR. This supports settling Ashe's IR form before closures and `defer`.

**A first use of validation in Ashe.** When cleanup is shared, generate small programs with random fallible calls, moves, and nested catches. Compare output and the test allocation registry before and after the change. Each value must be dropped exactly once. This applies Rattle's principle without a proof system.
