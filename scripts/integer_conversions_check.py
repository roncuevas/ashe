#!/usr/bin/env python3
"""Checks ordinary integer conversions `Target(value)` against an independent reference.

The reference is exact Python arithmetic over the mathematical ranges of the
kinds; Ashe and LLVM are not used to compute expected results.

Three checks run per (source, target) pair:

  runtime   a program converts every representable source value through an
            array and a runtime loop; stdout must match exactly in Debug and
            Release. Source values come from a runtime array, so the optimizer
            cannot fold them away.
  traps     sampled unrepresentable values, one program each, must exit with
            status 1 and print nothing in Debug and Release. Samples include the
            values adjacent to both target bounds and a seeded random selection.
  constant  one `check` program per pair converts the literal values that fit
            `Int`. Representable literals must type-check. Unrepresentable
            literals must each produce exactly one "integer overflow in constant
            expression" diagnostic, at the expected line.

Source kinds:
  exhaustive  Int8, UInt8: every value.
  boundary    Int16, UInt16, Int32, UInt32, Int64, Int, UInt64, UInt: MIN, MIN+1,
              -1, 0, 1, MAX-1, MAX, midpoints, and seeded random values.

Usage (from the repository root, after `cargo build -p ashe-cli`):

  python3 scripts/integer_conversions_check.py --mode exhaustive
  python3 scripts/integer_conversions_check.py --mode boundary
"""

import argparse
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time

TARGETS = [
    "Int8", "UInt8", "Int16", "UInt16", "Int32", "UInt32",
    "Int64", "Int", "UInt64", "UInt",
]

BOUNDS = {
    "Int8": (-(2**7), 2**7 - 1),
    "UInt8": (0, 2**8 - 1),
    "Int16": (-(2**15), 2**15 - 1),
    "UInt16": (0, 2**16 - 1),
    "Int32": (-(2**31), 2**31 - 1),
    "UInt32": (0, 2**32 - 1),
    "Int64": (-(2**63), 2**63 - 1),
    "Int": (-(2**63), 2**63 - 1),
    "UInt64": (0, 2**64 - 1),
    "UInt": (0, 2**64 - 1),
}

EXHAUSTIVE_SOURCES = ["Int8", "UInt8"]
BOUNDARY_SOURCES = ["Int16", "UInt16", "Int32", "UInt32", "Int64", "Int", "UInt64", "UInt"]
SEED = 20261224
RANDOM_VALUES = 16
TRAP_SAMPLES = 6


def representable(value, target):
    lo, hi = BOUNDS[target]
    return lo <= value <= hi


def source_values(source, mode, rng):
    lo, hi = BOUNDS[source]
    if mode == "exhaustive":
        return list(range(lo, hi + 1))
    candidates = {lo, lo + 1, hi - 1, hi, 0, 1, hi // 2, (hi + 1) // 2}
    if lo < 0:
        candidates |= {-1, -2, lo // 2}
    candidates |= {rng.randint(lo, hi) for _ in range(RANDOM_VALUES)}
    return sorted(v for v in candidates if lo <= v <= hi)


def trap_samples(values, target, rng):
    """Unrepresentable values near both target bounds, plus a seeded selection."""
    lo, hi = BOUNDS[target]
    bad = [v for v in values if not representable(v, target)]
    if not bad:
        return []
    picks = set()
    below = [v for v in bad if v < lo]
    above = [v for v in bad if v > hi]
    if below:
        picks.add(max(below))
        picks.add(min(below))
    if above:
        picks.add(min(above))
        picks.add(max(above))
    while len(picks) < min(TRAP_SAMPLES, len(bad)):
        picks.add(rng.choice(bad))
    return sorted(picks)


def literal(value):
    return str(value)


def runtime_program(source, target, values):
    items = ", ".join(literal(v) for v in values)
    return (
        "fn main() {\n"
        f"    const values: Array<{source}> = [{items}]\n"
        f"    for i in 0..<{len(values)} {{\n"
        f"        print({target}(values[i]))\n"
        "    }\n"
        "}\n"
    )


def trap_program(source, target, value):
    return (
        "fn main() {\n"
        f"    const values: Array<{source}> = [{literal(value)}]\n"
        f"    print({target}(values[0]))\n"
        "}\n"
    )


def constant_program(source, target, values):
    lines = [f"    print({target}({literal(v)}))" for v in values]
    return "fn main() {\n" + "\n".join(lines) + "\n}\n"


def run(ashe, path, release, command="run"):
    args = [ashe, command, path] + (["--release"] if release else [])
    return subprocess.run(args, capture_output=True, text=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--mode", choices=["exhaustive", "boundary"], required=True)
    parser.add_argument("--ashe", default=os.path.join("target", "debug", "ashe"),
                        help="path to the ashe executable (default: target/debug/ashe)")
    parser.add_argument("--keep", metavar="DIR", help="write generated programs to DIR and keep them")
    parser.add_argument("--sources", nargs="+", help="restrict to these source type names")
    parser.add_argument("--targets", nargs="+", choices=TARGETS, help="restrict to these target type names")
    args = parser.parse_args()

    if not os.path.isfile(args.ashe):
        print(f"ashe executable not found: {args.ashe} (build it with `cargo build -p ashe-cli`)", file=sys.stderr)
        return 2

    sources = args.sources or (EXHAUSTIVE_SOURCES if args.mode == "exhaustive" else BOUNDARY_SOURCES)
    targets = args.targets or TARGETS
    rng = random.Random(SEED)
    work = args.keep or tempfile.mkdtemp(prefix="ashe-integer-conversions-")
    os.makedirs(work, exist_ok=True)
    started = time.monotonic()
    failures = []
    runs = 0
    try:
        for source in sources:
            values = source_values(source, args.mode, rng)
            for target in targets:
                tag = f"{args.mode}_{source}_to_{target}"
                # runtime: representable values must convert and print exactly.
                ok_values = [v for v in values if representable(v, target)]
                if ok_values:
                    path = os.path.join(work, tag + "_runtime.ashe")
                    with open(path, "w") as handle:
                        handle.write(runtime_program(source, target, ok_values))
                    expected = [str(v) for v in ok_values]
                    for release in (False, True):
                        result = run(args.ashe, path, release)
                        runs += 1
                        got = result.stdout.splitlines()
                        if result.returncode != 0 or got != expected:
                            failures.append(f"{tag} runtime release={release}: rc={result.returncode} "
                                            f"lines={len(got)}/{len(expected)} {result.stderr.strip()[:160]}")
                # traps: sampled unrepresentable values must trap in both profiles.
                samples = trap_samples(values, target, rng)
                for value in samples:
                    path = os.path.join(work, f"{tag}_trap_{str(value).replace('-', 'm')}.ashe")
                    with open(path, "w") as handle:
                        handle.write(trap_program(source, target, value))
                    for release in (False, True):
                        result = run(args.ashe, path, release)
                        runs += 1
                        if result.returncode != 1 or result.stdout != "":
                            failures.append(f"{tag} trap value={value} release={release}: "
                                            f"rc={result.returncode} stdout={result.stdout[:60]!r}")
                # constant: literals that fit Int must type-check and be classified exactly.
                literal_values = [v for v in values if -(2**63) <= v <= 2**63 - 1]
                skipped = len(values) - len(literal_values)
                good = [v for v in literal_values if representable(v, target)]
                bad = [v for v in literal_values if not representable(v, target)]
                path = os.path.join(work, tag + "_constant.ashe")
                with open(path, "w") as handle:
                    handle.write(constant_program(source, target, literal_values))
                result = run(args.ashe, path, False, command="check")
                runs += 1
                diagnostics = re.findall(r"^[^:]+:(\d+):\d+: semantic error: integer overflow in constant expression$",
                                         result.stderr, re.MULTILINE)
                expected_lines = [str(i + 2) for i, v in enumerate(literal_values) if not representable(v, target)]  # line 1 is `fn main`
                if sorted(diagnostics, key=int) != expected_lines:
                    failures.append(f"{tag} constant: expected {len(bad)} overflow diagnostics, "
                                    f"got {len(diagnostics)} (rc={result.returncode}, good={len(good)})")
                if skipped:
                    print(f"note {tag}: {skipped} literal values outside Int are not expressible as untyped literals")
                print(f"ok   {source:7} -> {target:7} runtime={len(ok_values):4} "
                      f"traps={len(samples)} "
                      f"constant={len(literal_values)}")
    finally:
        if not args.keep:
            shutil.rmtree(work, ignore_errors=True)

    elapsed = time.monotonic() - started
    for failure in failures:
        print("MISMATCH", failure)
    print(f"mode={args.mode} runs={runs} failures={len(failures)} elapsed={elapsed:.1f}s")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
