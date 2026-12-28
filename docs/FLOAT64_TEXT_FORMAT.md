# Float64 and Float32 text format (CORE-2B-0 policy)

Status: **approved by the owner, 2026-12-27**, including the visible output changes listed in §4. **Implemented in CORE-2B-0** (see §7 for evidence). Behavior listed here as "current" is observed from the runtime's `%.15g` path and is not a guarantee. The implementation is described in §6.

Scope: the text produced when a `Float64` (and later a `Float32`) is printed or interpolated. This document does not change literal syntax, conversions, or `Float(Int)` precision (those are in `docs/CORE_2_NUMERICS.md` §4 and §5).

## 1. Two separate decisions

The textual layout is a public Ashe semantic. The digit algorithm is a private implementation detail. The layout must not depend on which provider produces the digits, so that the provider can be replaced later without changing the public behavior described here.

1. **Digit generation (shortest round-trip).** For a finite value, choose the fewest significant decimal digits whose parsed value rounds back to the same bit pattern of its width. When several digit strings have that minimal length, choose the one closest to the exact binary value. If two candidates are equally close, choose the one whose last digit is even (round-half-even). This matches correctly rounded decimal conversion and is the choice Ryu makes; on the 473 exact ties in the evaluation set, Ryu's last digit was even in all cases. It is a digit rule only.
2. **Textual layout.** Where the decimal point goes, when to use scientific notation, how zero, infinities and NaN are written, and whether the output depends on locale. This is the rule defined in this document.

Shortest round-trip alone does not define the output. The two decisions are kept apart so that a change in one does not silently change the other.

## 2. Textual layout (proposed)

| Value | Output (proposed) | Current (`%.15g`) |
|---|---|---|
| `42.0` | `42.0` | `42` |
| `0.0` | `0.0` | `0` |
| `-0.0` | `-0.0` | `-0` |
| `0.1 + 0.2` | `0.30000000000000004` | `0.3` |
| `1.0 / 3.0` | `0.3333333333333333` | `0.333333333333333` |
| `2.5` | `2.5` | `2.5` |
| `1e15` | `1000000000000000.0` | `1e+15` |
| `1e16` | `1e+16` | `1e+16` |
| `0.0001` | `0.0001` | `0.0001` |
| `1e-5` | `1e-05` | `1e-05` |
| `1.25e-7` | `1.25e-07` | `1.25e-07` |
| `+inf` | `inf` | `inf` |
| `-inf` | `-inf` | `-inf` |
| NaN (either sign bit) | `nan` | `nan` on the macOS host; `-nan` is possible on glibc |

Rules:

- **Decimal point:** every finite value that has no fractional digit still prints `.0`. The decimal point is always `.`.
- **Signed zero:** `0.0` and `-0.0` are preserved. The sign of a zero is part of its output, as the IEEE 754 sign bit.
- **Special values:** `inf`, `-inf`, and `nan`, lowercase. NaN is normalized: its sign bit and payload are not preserved in the text, and every NaN prints `nan`.
- **Scientific notation:** used when the decimal exponent `e` of the shortest representation satisfies `e < -4` or `e >= 16`. Mantissa has one leading digit and the minimal fractional digits. The separator is lowercase `e`, the exponent always has a sign, and it has at least two digits (`1e+16`, `1e-05`). This keeps existing `e`-notation output unchanged.
- **Locale:** the output never reads the locale. The digit and layout code is written by Ashe's runtime and does not call `printf`, `setlocale`, or `localeconv`.
- **Width:** each width uses its own shortest rule. `Float64` output is shortest for binary64. `Float32` output (CORE-2B-1) is shortest for binary32 and is not the `Float64` shortest of the same value.

## 3. Threshold for scientific notation

The approved threshold (`e < -4` or `e >= 16`) follows the rule used by CPython's `repr`, which is the reference in this evaluation. It is not taken from the C standard, where `%g` switches at the precision (`e >= 15` for `%.15g`). The owner approved this threshold on 2026-12-27.

## 4. Compatibility with existing programs

The change is observable. Programs that print `Float64` values change text in these cases:

- integral values: `42` becomes `42.0`, `0` becomes `0.0`, `-0` becomes `-0.0`;
- values that need more than 15 significant digits: `0.1 + 0.2` prints `0.30000000000000004` instead of `0.3`;
- values from `1e15` up to `1e16`: `1e+15` becomes `1000000000000000.0`;
- NaN: the sign is never printed.

Values that print in `e`-notation with the same digits and exponent are unchanged (`1e+16`, `1e-05`, `1.25e-07`).

Existing tests that pin float text must be updated in the same change. I have not yet inventoried every checked-in test that pins float text; that inventory is the first step of the implementation change. The probes `float_special` and `int_to_float_precision`, named in `docs/CORE_2_NUMERICS.md` §4 and §5 with the expected text `-0`, `nan`, `inf`, have **no test file in the repository**. They are documentation only and need a test before they can be cited as evidence.

This is a visible output change. The owner approved it explicitly on 2026-12-27, including `0.30000000000000004` for `0.1 + 0.2`.

## 5. Special values in source text

- **Literals:** `inf`, `-inf`, and `nan` are **not** Ashe literals. Source text cannot spell them; infinities and NaN come only from arithmetic (`1.0 / 0.0`, `0.0 / 0.0`).
- **Parsing text back into a float:** not in scope for CORE-2B. If a parse API is added later, it accepts exactly the text this document prints (`inf`, `-inf`, `nan`, decimal and `e`-notation) and rejects everything else, so that `parse(print(x))` round-trips bit for bit for every finite value.
- **Hashing and equality:** unchanged. `NaN != NaN`, `-0.0 == 0.0`, and `Float` is not `Hashable` (D6).

## 6. Implementation constraints (CORE-2B-0)

- Digits come from Ryu's `d2s_buffered_n` text (`<digits>[.<digits>]E<sign?><exponent>`, with no trailing zeros; zero prints `0E0` or `-0E0`). Ryu's internal `d2d` is `static`, so the runtime reformats this text instead of modifying the vendored source. The reformatting is a small pure function that is tested directly.
- The layout function is written once in the runtime and is used for both `print` and interpolation. The three `%.15g` sites in `function_string_output.rs` now call `ashe_float64_text`.
- Ryu's `d2s()` (heap) and `d2fixed` are not used.

## 7. Evidence

- Bit-exact round-trip, minimal digit count, and nearest-among-round-tripping-candidates on the 2,000,000-value set: **done on macOS ARM64**, 0 failures. Harness: `benchmarks/float-printing/`.
- Layout compared with an independent Python implementation of this policy on the same 2,000,000 values: **done**, 0 mismatches.
- Runtime tests (`crates/ashe-cli/tests/float_text_runtime.rs`): 200,000 generated and edge vectors (signed zeros, infinities, NaN, subnormal minimum, maximum, every power of two, every power of ten), with round-trip, minimal digits against Rust's shortest formatting, and layout rules; a sanitized run under ASan and UBSan; locale independence under `de_DE.UTF-8`; the equal-candidate tie.
- Language tests (`crates/ashe-cli/tests/language_core/float_text.rs`): the `float_special` and `int_to_float_precision` probes, notation thresholds, shortest round-trip, tie, interpolation, subnormal and maximum.
- Sanitized program run (`crates/ashe-cli/tests/sanitizers_float_text.rs`) at debug and release.
- Expected outputs changed by the approved policy: `arithmetic_and_conversions` (`Float64(42)` and `Float(43)` print `42.0` and `43.0`) and `rust_api_binding_generation` (`scale(1.5, 2.0)` prints `3.0`). The inventory criterion: a test changes only if it prints a value that differs between `%.15g` and this layout (an integer-valued float, `-0.0`, NaN, more than 15 significant digits, or an exponent outside `[-4, 16)`). Two tests met it; the full workspace run shows no other change.
- Platform validation:
  - Fedora 44 aarch64, native (clang 22.1.8, rustc 1.101.0), clean build: a fresh cache volume compiled the 39 workspace dependencies and `ashe-cli` from scratch; `cargo test --workspace --locked --no-fail-fast` at `575cf3f`: 942 passed, 0 failed.
  - Ubuntu 24.04 x86_64, native, CI job "Ubuntu 24.04 x86_64 checks" (run 52188097506 at `c74a706`, the same code except the test-only fix in `575cf3f`): `scripts/test-ubuntu.sh` runs `cargo +1.100.1 test --workspace --locked` (944 passed, 0 failed across 62 test binaries, including the float and sanitizer tests), clippy with `-D warnings`, formatting, packaging, sanitizers, and the benchmark. This is the native x86_64 evidence; the workspace was not repeated under QEMU.
  - Fedora 44 x86_64 under QEMU (emulated, not native): the three float test binaries, 14 of 14 passed on the rebased tree.
  - macOS ARM64 (Darwin 27.3.0, Homebrew clang 22.1.8): clippy with `-D warnings` clean on the rebased tree.

### Native-cause record for the Fedora failure

- The first Fedora ARM64 failure (`native_io_bridge`) was a false positive in the test, not a checkout leak. The test searched the consumer's `strings` for the bare checkout path `/work`. The matching string was `.../tokio-1.54.2/src/runtime/metrics/worker.rs`, a crates.io path that contains `/work` as a substring of `/worker.rs`. The assertion now matches the checkout followed by `/` (commit `575cf3f`).
- The second failure (`query_dependency_closure_excludes_ir_and_llvm`) came from a stale test binary: `env!("CARGO_MANIFEST_DIR")` is fixed at compile time, and it pointed to a checkout that no longer existed. A clean cache volume removes it.

### Measurements

Method: macOS ARM64, Darwin 27.3.0, Homebrew clang 22.1.8, Ashe debug compilers built from `d012895` (baseline) and from `c74a706` (candidate; `575cf3f` changes only a test), each in its own target directory. Four programs, each built with `ashe build` in debug and with `--release`: `p0` prints a string 200,000 times (no float or integer printing), `p1` prints integers, `p2` prints `Float64` values, `p3` prints interpolated `Float64`. Eleven rounds; baseline and candidate alternate order by round; every sample is kept (`matrix_samples.csv`). Runs have one warm-up execution, then one sample per round. Intervals are 95 % bootstrap intervals for the difference of medians. Every candidate output matches the approved policy computed independently in Python; baseline `Float64` output differs by design.

| Program | Profile | Build median, base → cand (Δ, 95 % CI) | Executable bytes | Run median, base → cand (Δ, 95 % CI) |
| --- | --- | --- | --- | --- |
| `p0` no float | debug | 0.170 → 0.168 s (−0.002, [−0.009, +0.009]) | 34,376 → 34,376 | 19.8 → 20.2 ms (+0.4, [−0.4, +1.4]) |
| `p0` no float | release | 0.178 → 0.174 s (−0.004, [−0.011, +0.009]) | 33,672 → 33,672 | 16.9 → 16.7 ms (−0.2, [−1.1, +1.1]) |
| `p1` integers | debug | 0.173 → 0.170 s (−0.002, [−0.007, +0.008]) | 34,384 → 34,384 | 16.0 → 15.9 ms (−0.1, [−0.4, +0.8]) |
| `p1` integers | release | 0.171 → 0.173 s (+0.001, [−0.004, +0.007]) | 33,672 → 33,672 | 15.4 → 15.2 ms (−0.2, [−1.0, +1.2]) |
| `p2` Float64 print | debug | 0.175 → 0.255 s (+0.080, [+0.065, +0.089]) | 34,392 → 70,280 (+35,888) | 53.1 → 50.2 ms (−2.9, [−5.8, −1.2]) |
| `p2` Float64 print | release | 0.175 → 0.320 s (+0.146, [+0.127, +0.153]) | 33,672 → 67,976 (+34,304) | 52.1 → 20.7 ms (−31.4, [−33.5, −30.7]) |
| `p3` interpolated Float64 | debug | 0.174 → 0.243 s (+0.069, [+0.064, +0.086]) | 34,392 → 70,280 (+35,888) | 62.3 → 59.6 ms (−2.7, [−4.3, −1.0]) |
| `p3` interpolated Float64 | release | 0.183 → 0.316 s (+0.132, [+0.119, +0.149]) | 33,728 → 68,032 (+34,304) | 61.3 → 34.3 ms (−27.0, [−27.9, −25.7]) |

Allocations (interposed `malloc`/`calloc`/`realloc`, whole program): the 200,000-print `Float64` program makes the same small fixed number of allocations in both variants (baseline 37 `malloc`, 29 `calloc`; candidate 28 `malloc`, 30 `calloc`). The layout uses one thread-local buffer and allocates nothing per value.

Isolated formatter (`fmt_bench.c`, 11 interleaved rounds, same optimization as the program): on the 200,000 values the test program prints, baseline `%.15g` takes 221 ns per value at `-O0` and 223 ns at `-O2`; the candidate takes 169 ns and 50 ns (ratios 0.77 and 0.23). On 2,000,000 random bit patterns, the ratios are 0.28 and 0.08.

Compile cost: the increase is the build of the Ryu and layout unit, compiled on every build that prints `Float64`: 73 ms at `-O0` and 132 ms at `-O2` (median of seven), which accounts for the build increase above. Programs without `Float64` printing compile no Ryu code. This cost is not cached; caching the object is a separate change and is not in this PR.

Executable size: `__text` grows by 8,692 bytes at `-O0` (1,360 → 10,052), `__const` by 10,888 bytes (the Ryu tables `DOUBLE_POW5_INV_SPLIT` and `DOUBLE_POW5_SPLIT`), `__cstring` by 210 bytes, and a `__DATA` segment of one 16 KiB page holds the thread-local buffer. Mach-O segments are page-aligned, so the file grows by about 36 KB, more than the content.

Dead stripping and LTO: the native link passes neither `-dead_strip` (macOS) nor `--gc-sections` (Linux), and no LTO. The Float64 object is linked only when the IR calls `ashe_float64_text`, which is the existing gate for programs without floats. Controlled experiment (C program, object linked as in the Ashe pipeline): with a call to the formatter, `-dead_strip` removes only 240 bytes (70,008 → 69,768). Without a call, `-dead_strip` gives 33,704 bytes, close to the 33,432-byte reference, while the plain link keeps all 70,008 bytes. So dead stripping works when code is unused, and it does not reduce the cost of a program that uses the formatter. No global optimization flag was added for this PR.

Visibility: every Ryu and layout symbol in the executable is non-external. The only exported symbol is `_ashe_main`, as in the baseline. Programs without `Float64` contain no Ryu symbols.

Compiler binary (debug, `ashe`): 76,074,424 → 76,158,328 bytes (+83,904, +0.11 %); the compiler embeds the layout and Ryu source text. The release compiler was not measured.

Limits: the debug and release profiles only, on macOS ARM64; the Linux executable size and link time were not measured on native hardware. Build measurements are single-process wall times with no pinning.

## 8. Technical debt (recorded, not implemented)

Owner decision on integrating CORE-2B-0, 2026-12-28. None of these items is in the CORE-2B-0 scope.

- **Reusable compiled runtime object cache.** The Ryu and layout unit (73 ms at `-O0`, 132 ms at `-O2`) and the async IO runtime are compiled on every build that uses them. The cache must be general runtime infrastructure for every staged runtime unit, not a Ryu-only mechanism. Key it on the source, the vendored upstream commit, the compiler and the flags.
- **Dead stripping and section removal.** The native link passes neither `-dead_strip` nor `--gc-sections`. The measured effect on the Float64 executable is small (240 bytes when the formatter is used). Evaluate it on both platforms before any change.
- **LTO evaluation.** Not evaluated. Measure build time, executable size and runtime before proposing it.
- **Linux native size and link time.** Measured only on macOS ARM64. Measure executable size, link time and the first-run effect on native Linux x86_64 and aarch64.
- **Release compiler size.** Only the debug compiler binary was measured (+83,904 bytes, +0.11 %).
- **Vendored upstream warnings.** Six `unused-function` warnings from Ryu helpers used only by the Float32 path. They are kept unmodified so the vendored file stays identical to upstream `4c0618b`.


## 9. Binary32 text (CORE-2B-1)

`Float32` uses the same textual layout as `Float64`: the same signed zero, special values (`nan`, `inf`, `-inf`), decimal range, and scientific thresholds (`x < 1e-4` or `x >= 1e16` in scientific form). Only the digit source differs: `ashe_float32_text` takes a `float` and asks the vendored Ryu binary32 core (`ryu_f2s.c`, same upstream commit) for the shortest digits that round-trip to the same `float`. It never widens the value to `Float64` first; a widening would print a different, longer string such as `0.10000000149011612` for the `Float32` value of `0.1`.

Layout code is shared in `ashe_float_text.c`. Each width is compiled as its own translation unit: the Ryu units define the same `static` tables, so they cannot share one unit. Programs that print no `Float32` value never stage the binary32 unit, and programs that print no `Float64` value never stage the binary64 unit. The binary32 unit uses Ryu's float-only table (`RYU_FLOAT_FULL_TABLE`), so it carries none of the binary64 power-of-five tables.

Evidence (CORE-2B-1): the binary32 layout passes the same layout checks as binary64 over 200,000 generated and edge vectors, against Rust's shortest formatting at binary32 width, under `-O2` and under AddressSanitizer and UBSan. Locale independence is checked. A program that uses only `Float32` links 6 binary32 symbols and no binary64 symbol; one that uses only `Float64` links the reverse. Linked executables of the single-width programs measure 54,552 bytes (`Float32`), 71,416 bytes (`Float64`), and 35,320 bytes (no float text).
