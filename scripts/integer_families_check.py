#!/usr/bin/env python3
"""Runtime checks for integer method families against an independent reference.

The reference is computed with exact Python integers, not with Ashe or LLVM.
Each generated program runs in Debug and in Release; stdout and the exit
status must match exactly.

Modes:
  exhaustive  every operand pair of Int8 and UInt8 (65,536 pairs per family)
  boundary    boundary and seeded values for Int16, Int32, Int64, UInt16,
              UInt32, UInt64, and the Int/UInt aliases of the 64-bit kinds

Usage (from the repository root, after `cargo build -p ashe-cli`):

  python3 scripts/integer_families_check.py --mode boundary
  python3 scripts/integer_families_check.py --mode exhaustive --ashe target/release/ashe

Programs are written to a temporary directory that is removed on exit unless
--keep is given. No absolute path is embedded in the generated programs.
"""

import argparse
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time

FAMILIES = [
    "checkedAdd", "checkedSubtract", "checkedMultiply", "checkedDivide",
    "wrappingAdd", "wrappingSubtract", "wrappingMultiply",
    "saturatingAdd", "saturatingSubtract", "saturatingMultiply",
]

# Spelled type name -> (lower bound, upper bound). Aliases share bounds.
KINDS = {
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

EXHAUSTIVE_KINDS = ["Int8", "UInt8"]
BOUNDARY_KINDS = ["Int16", "UInt16", "Int32", "UInt32", "Int64", "Int", "UInt64", "UInt"]
SEED = 20261224
RANDOM_VALUES_PER_KIND = 8


def reference(family, lo, hi, x, y):
    """Expected printed result of `x.family(y)` for a kind with bounds lo..hi."""
    if family.startswith("checked"):
        operation = family[len("checked"):]
        if operation == "Divide":
            if y == 0:
                return "failure(divisionByZero)"
            quotient = abs(x) // abs(y)
            if (x < 0) != (y < 0):
                quotient = -quotient
            return f"success({quotient})" if lo <= quotient <= hi else "failure(overflow)"
        value = apply(operation, x, y)
        return f"success({value})" if lo <= value <= hi else "failure(overflow)"
    if family.startswith("wrapping"):
        value = apply(family[len("wrapping"):], x, y)
        return str((value - lo) % (hi - lo + 1) + lo)
    value = apply(family[len("saturating"):], x, y)
    return str(min(hi, max(lo, value)))


def apply(operation, x, y):
    if operation == "Add":
        return x + y
    if operation == "Subtract":
        return x - y
    if operation == "Multiply":
        return x * y
    raise ValueError(operation)


def literal(value):
    # A negative literal is accepted in typed array context.
    return str(value)


def boundary_values(lo, hi, rng):
    signed = lo < 0
    candidates = {lo, hi, hi - 1, lo + 1, 0, 1, hi // 2, (hi + 1) // 2}
    if signed:
        candidates |= {-1, -2, lo // 2}
    candidates |= {rng.randint(lo, hi) for _ in range(RANDOM_VALUES_PER_KIND)}
    return sorted(value for value in candidates if lo <= value <= hi)


def exhaustive_program(kind, family, lo, hi):
    return (
        "fn main() {\n"
        f"    var x: {kind} = {lo}\n"
        "    do {\n"
        f"        var y: {kind} = {lo}\n"
        "        do {\n"
        f"            print(x.{family}(y))\n"
        "            y = y + 1\n"
        f"        }} while y != {hi}\n"
        f"        print(x.{family}(y))\n"
        "        x = x + 1\n"
        f"    }} while x != {hi}\n"
        "    var y: " + kind + f" = {lo}\n"
        "    do {\n"
        f"        print(x.{family}(y))\n"
        "        y = y + 1\n"
        f"    }} while y != {hi}\n"
        f"    print(x.{family}(y))\n"
        "}\n"
    )


def boundary_program(kind, family, values):
    items = ", ".join(literal(value) for value in values)
    count = len(values)
    return (
        "fn main() {\n"
        f"    const values: Array<{kind}> = [{items}]\n"
        f"    for i in 0..<{count} {{\n"
        f"        for j in 0..<{count} {{\n"
        f"            print(values[i].{family}(values[j]))\n"
        "        }\n"
        "    }\n"
        "}\n"
    )


def run_program(ashe, path, release):
    args = [ashe, "run", path] + (["--release"] if release else [])
    return subprocess.run(args, capture_output=True, text=True)


def check(ashe, work, name, source, expected):
    path = os.path.join(work, name + ".ashe")
    with open(path, "w") as handle:
        handle.write(source)
    failures = []
    for release in (False, True):
        result = run_program(ashe, path, release)
        got = result.stdout.splitlines()
        if result.returncode != 0:
            failures.append(f"{name} release={release}: exit {result.returncode}: {result.stderr.strip()[:200]}")
            continue
        if got != expected:
            index = next((i for i, (a, b) in enumerate(zip(got, expected)) if a != b), min(len(got), len(expected)))
            detail = f"line {index}: got {got[index] if index < len(got) else '<missing>'!r}, expected {expected[index] if index < len(expected) else '<missing>'!r}"
            failures.append(f"{name} release={release}: {len(got)} lines vs {len(expected)} ({detail})")
    return len(expected), failures


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--mode", choices=["exhaustive", "boundary"], required=True)
    parser.add_argument("--ashe", default=os.path.join("target", "debug", "ashe"),
                        help="path to the ashe executable (default: target/debug/ashe)")
    parser.add_argument("--keep", metavar="DIR", help="write generated programs to DIR and keep them")
    parser.add_argument("--kinds", nargs="+", help="restrict to these spelled type names")
    parser.add_argument("--families", nargs="+", choices=FAMILIES, help="restrict to these families")
    args = parser.parse_args()

    if not os.path.isfile(args.ashe):
        print(f"ashe executable not found: {args.ashe} (build it with `cargo build -p ashe-cli`)", file=sys.stderr)
        return 2

    kinds = args.kinds or (EXHAUSTIVE_KINDS if args.mode == "exhaustive" else BOUNDARY_KINDS)
    families = args.families or FAMILIES
    rng = random.Random(SEED)

    work = args.keep or tempfile.mkdtemp(prefix="ashe-integer-families-")
    os.makedirs(work, exist_ok=True)
    started = time.monotonic()
    total_pairs = 0
    all_failures = []
    try:
        for kind in kinds:
            lo, hi = KINDS[kind]
            values = None if args.mode == "exhaustive" else boundary_values(lo, hi, rng)
            for family in families:
                name = f"{args.mode}_{kind}_{family}"
                if args.mode == "exhaustive":
                    source = exhaustive_program(kind, family, lo, hi)
                    expected = [
                        reference(family, lo, hi, x, y)
                        for x in range(lo, hi + 1)
                        for y in range(lo, hi + 1)
                    ]
                else:
                    source = boundary_program(kind, family, values)
                    expected = [
                        reference(family, lo, hi, x, y) for x in values for y in values
                    ]
                pairs, failures = check(args.ashe, work, name, source, expected)
                total_pairs += pairs
                all_failures.extend(failures)
                status = "FAIL" if failures else "ok"
                print(f"{status:4} {kind:7} {family:19} {pairs:6} pairs (Debug and Release)")
    finally:
        if not args.keep:
            shutil.rmtree(work, ignore_errors=True)

    elapsed = time.monotonic() - started
    for failure in all_failures:
        print("MISMATCH", failure)
    print(f"mode={args.mode} pairs={total_pairs} failures={len(all_failures)} elapsed={elapsed:.1f}s")
    return 1 if all_failures else 0


if __name__ == "__main__":
    sys.exit(main())
