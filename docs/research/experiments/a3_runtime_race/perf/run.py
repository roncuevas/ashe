"""run.py <dir> <rounds> <side,side,...> [mode ...]
<dir> holds perf_<side> binaries, each built as:
  cat <io_runtime.c of that side> perf.c > all.c && clang -O2 -DNDEBUG -pthread all.c -o perf_<side>
Sides are interleaved and the order rotates each round. The first side is the baseline;
ratios are paired by round: median [min,max]. Writes <dir>/samples.json."""
import json, statistics, subprocess, sys
d, rounds = sys.argv[1], int(sys.argv[2])
sides = sys.argv[3].split(",")
only = sys.argv[4:]
cases = [("owner_wake", 20000), ("external_wake", 5000)] + [("contention", p) for p in (1, 2, 4, 8)] + \
        [("mass_cancel", n) for n in (10, 100, 1000, 4000)] + [("runtimes", p) for p in (1, 2, 4, 8)]
samples = {}
cases = [c for c in cases if not only or c[0] in only]
for r in range(rounds):
    for mode, n in cases:
        k_ = r % len(sides)
        for side in sides[k_:] + sides[:k_]:
            p = subprocess.run([f"{d}/perf_{side}", mode, str(n)], capture_output=True, text=True, timeout=200)
            values = dict(line.split() for line in p.stdout.splitlines())
            verified = {"contention": 512 * 40, "runtimes": n * 3000 * 8}.get(mode, n)
            names = {"owner_wake": [f"owner_wake_p{q}_ns" for q in (50, 95, 99)],
                     "external_wake": [f"external_wake_p{q}_ns" for q in (50, 95, 99)],
                     "contention": ["contention_wakes_per_s"], "mass_cancel": ["cancel_ns", "destroy_ns"],
                     "runtimes": ["runtime_wakes_per_s"]}[mode]
            if p.returncode != 0 or p.stderr or sorted(values) != sorted(names + ["verified", "maxrss"]) \
                    or int(values["verified"]) != verified:
                sys.exit(f"invalid sample: {side} {mode} {n}: rc={p.returncode} out={p.stdout!r} err={p.stderr!r}")
            for k in names + ["maxrss"]:
                samples.setdefault(f"{mode}/{n}/{k}", {}).setdefault(side, []).append(int(values[k]))
json.dump(samples, open(f"{d}/samples.json", "w"))
print(f"{'metric':46}" + "".join(f"{x:>12}" for x in sides) + "".join(f"{x + '/' + sides[0]:>22}" for x in sides[1:]))
for key, s in samples.items():
    def ratio(side):
        p = [y / x for x, y in zip(s[sides[0]], s[side]) if x]
        return f"{statistics.median(p):.2f} [{min(p):.2f},{max(p):.2f}]" if p else "-"
    print(f"{key:46}" + "".join(f"{statistics.median(s[x]):12.0f}" for x in sides) + "".join(f"{ratio(x):>22}" for x in sides[1:]))
