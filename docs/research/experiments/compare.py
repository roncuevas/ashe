#!/usr/bin/env python3
"""Time equivalent commands in interleaved rounds.

Usage: compare.py ROUNDS --expected-output FILE "CMD" ["CMD" ...]

The expected-output fixture is checked byte-for-byte on every invocation;
commands must also succeed and write nothing to stderr before a timing counts.
"""
import argparse
import statistics
import subprocess
import sys
import time

parser = argparse.ArgumentParser()
parser.add_argument("rounds", type=int)
parser.add_argument("--expected-output", required=True)
parser.add_argument("commands", nargs="+")
args = parser.parse_args()
if args.rounds < 1:
    parser.error("ROUNDS must be positive")
commands = [command.split() for command in args.commands]
expected = open(args.expected_output, "rb").read()
samples = [[] for _ in commands]
for _ in range(args.rounds):
    for index, command in enumerate(commands):
        start = time.perf_counter()
        done = subprocess.run(command, capture_output=True)
        elapsed = (time.perf_counter() - start) * 1000
        if done.returncode or done.stdout != expected or done.stderr:
            sys.exit(
                f"{command}: rejected sample (exit={done.returncode}, "
                f"stdout_matches={done.stdout == expected}, stderr_bytes={len(done.stderr)})"
            )
        samples[index].append(elapsed)
for command, times in zip(commands, samples):
    print(f"{' '.join(command)}: min {min(times):.1f} ms, p50 {statistics.median(times):.1f} ms, samples_ms {[round(t, 3) for t in times]}")
