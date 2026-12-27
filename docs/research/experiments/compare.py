#!/usr/bin/env python3
"""Time commands in interleaved rounds. Usage: compare.py ROUNDS "CMD" ["CMD" ...]

Every command must succeed and print the same text in every round. The caller
checks that programs meant to be equivalent print the same text as each other.
"""
import statistics, subprocess, sys, time

commands = [c.split() for c in sys.argv[2:]]
samples = [[] for _ in commands]
outputs = [None] * len(commands)
for _ in range(int(sys.argv[1])):
    for index, command in enumerate(commands):
        start = time.perf_counter()
        done = subprocess.run(command, capture_output=True, text=True)
        samples[index].append((time.perf_counter() - start) * 1000)
        if done.returncode or outputs[index] not in (None, done.stdout):
            sys.exit(f"{command}: exit {done.returncode}, or output changed")
        outputs[index] = done.stdout
for command, times, output in zip(commands, samples, outputs):
    print(f"{' '.join(command)}: min {min(times):.1f} ms, p50 {statistics.median(times):.1f} ms, output {output.strip()[:40]!r}")
