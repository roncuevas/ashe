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
            out = subprocess.run([f"{d}/perf_{side}", mode, str(n)], capture_output=True, text=True, timeout=200, check=True).stdout
            for line in out.split("\n"):
                if line:
                    k, v = line.split()
                    samples.setdefault(f"{mode}/{n}/{k}", {}).setdefault(side, []).append(int(v))
json.dump(samples, open(f"{d}/samples.json", "w"))
print(f"{'metric':46}" + "".join(f"{x:>12}" for x in sides) + "".join(f"{x + '/' + sides[0]:>22}" for x in sides[1:]))
for key, s in samples.items():
    def ratio(side):
        p = [y / x for x, y in zip(s[sides[0]], s[side]) if x]
        return f"{statistics.median(p):.2f} [{min(p):.2f},{max(p):.2f}]" if p else "-"
    print(f"{key:46}" + "".join(f"{statistics.median(s[x]):12.0f}" for x in sides) + "".join(f"{ratio(x):>22}" for x in sides[1:]))
