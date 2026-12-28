#!/usr/bin/env python3
"""Peak memory of two macOS builds, over several `LC_UUID`s of each.

The macOS allocator places its regions differently from one binary identity to
another, so the same code can differ by hundreds of KiB. Each side is measured
as copies that differ only in their UUID (ad-hoc signed), interleaved, and the
pooled medians are compared next to the spread between copies of one build.
A sample counts only if the process succeeds, prints nothing to stderr and
prints exactly what the baseline binary prints.

Usage: uuid_memory.py --baseline BIN --candidate BIN --output OUT.json
                      [--copies 8] [--rounds 15] -- ASHE_ARGUMENTS...
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import random
import shutil
import statistics
import struct
import subprocess
import tempfile
from pathlib import Path

LC_UUID = 0x1B


def with_uuid(binary: bytes, seed: str) -> bytes:
    """A thin 64-bit Mach-O with its `LC_UUID` derived from `seed`."""
    data = bytearray(binary)
    at, found = 32, False
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        command, size = struct.unpack_from("<II", data, at)
        if command == LC_UUID:
            data[at + 8:at + 24] = hashlib.sha256(seed.encode()).digest()[:16]
            found = True
        at += size
    if not found:
        raise ValueError("the binary has no LC_UUID")
    return bytes(data)


def run(command: list[str]) -> tuple[bytes, float]:
    """Stdout and peak RSS in MiB of one successful run with an empty stderr."""
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        child = subprocess.Popen(command, stdout=out, stderr=err)
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        errors = err.read()
        if child.returncode != 0 or errors:
            raise RuntimeError(f"{command} exited with {child.returncode}: {errors[:400]!r}")
        return out.read(), usage.ru_maxrss / 1048576  # bytes on macOS


def peak_mib(command: list[str], expected: bytes) -> float:
    stdout, peak = run(command)
    if stdout != expected:
        raise RuntimeError(f"{command} did not print the expected output")
    return peak


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--baseline", type=Path, required=True)
    p.add_argument("--candidate", type=Path, required=True)
    p.add_argument("--copies", type=int, default=8)
    p.add_argument("--rounds", type=int, default=15)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("arguments", nargs="+")
    a = p.parse_args()
    if platform.system() != "Darwin":
        p.error("LC_UUID exists only in Mach-O binaries")
    sides = {"baseline": a.baseline.read_bytes(), "candidate": a.candidate.read_bytes()}
    if sides["baseline"] == sides["candidate"]:
        p.error("baseline and candidate are the same binary")
    with tempfile.TemporaryDirectory(prefix="ashe-uuid-") as d:
        copies = {}
        for side, binary in sides.items():
            for index in range(a.copies):
                path = Path(d) / f"{side}-{index}"
                path.write_bytes(with_uuid(binary, f"{side}-{index}"))
                shutil.copymode(getattr(a, side), path)
                subprocess.run(["codesign", "-f", "-s", "-", str(path)], check=True, capture_output=True)
                copies[side, index] = path
        expected, _ = run([str(a.baseline.resolve()), *a.arguments])
        samples: dict = {key: [] for key in copies}
        order = list(copies)
        for round_ in range(a.rounds):
            random.Random(round_).shuffle(order)
            for key in order:
                samples[key].append(peak_mib([str(copies[key]), *a.arguments], expected))
    report: dict = {
        "arguments": a.arguments,
        "expected_stdout_sha256": hashlib.sha256(expected).hexdigest(),
        "copies": a.copies,
        "rounds": a.rounds,
        "host": platform.platform(),
        "binaries": {side: hashlib.sha256(binary).hexdigest() for side, binary in sides.items()},
    }
    for side in sides:
        rows = [samples[side, index] for index in range(a.copies)]
        medians = [statistics.median(row) for row in rows]
        report[side] = {
            "pooled_median_mib": statistics.median(x for row in rows for x in row),
            "copy_median_min_mib": min(medians),
            "copy_median_max_mib": max(medians),
            "all_mib": [[round(x, 3) for x in row] for row in rows],
        }
    a.output.write_text(json.dumps(report, indent=2) + "\n")
    base, cand = report["baseline"], report["candidate"]
    print(f"{a.arguments[0]:12} base {base['pooled_median_mib']:.3f} "
          f"[{base['copy_median_min_mib']:.3f},{base['copy_median_max_mib']:.3f}] "
          f"cand {cand['pooled_median_mib']:.3f} "
          f"[{cand['copy_median_min_mib']:.3f},{cand['copy_median_max_mib']:.3f}] "
          f"delta {cand['pooled_median_mib'] - base['pooled_median_mib']:+.3f} MiB")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
