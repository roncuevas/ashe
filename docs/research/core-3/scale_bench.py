"""Scaling harness for CORE-3g evidence.

For each program (mode, N): generate the Ashe source, compute the exact
expected stdout, build with `ashe build --release`, run the executable, and
only record timings when stdout equals the expected bytes, stderr is empty and
the exit status is 0. Records every sample, p50 and p95 (nearest rank).

Usage: python3 scale_bench.py <ashe-binary> <work-dir> [samples]
Build wall time is measured with the harness clock; peak RSS and exit codes come
from /usr/bin/time -l. Host and toolchain are printed at the top of the output.
"""
import hashlib, os, re, statistics, subprocess, sys, time

ASHE, WORK = sys.argv[1], sys.argv[2]
SAMPLES = int(sys.argv[3]) if len(sys.argv) > 3 else 5
CONFIGS = [("independent", n) for n in (1, 10, 100, 512, 1000)] + [("repeated", n) for n in (1, 10, 100, 512, 1000)]

def source(mode, n):
    lines = []
    if mode == "independent":
        for i in range(n):
            lines.append(f"struct S{i} {{\n    value: Int\n}}\n")
        lines.append("fn identity<T>(value: T) -> T {\n    return value\n}\n")
        lines.append("fn main() {")
        for i in range(n):
            lines.append(f"    const v{i} = identity(S{i}(value: {i}))")
            lines.append(f"    print(v{i}.value)")
    else:
        lines.append("struct S0 {\n    value: Int\n}\n")
        lines.append("fn identity<T>(value: T) -> T {\n    return value\n}\n")
        lines.append("fn main() {")
        for i in range(n):
            lines.append(f"    const v{i} = identity(S0(value: {i}))")
            lines.append(f"    print(v{i}.value)")
    lines.append("}")
    return "\n".join(lines) + "\n"

def run(cmd, cwd=None):
    p = subprocess.run(cmd, capture_output=True, text=True, cwd=cwd)
    return p

def timed(cmd):
    """Run cmd under /usr/bin/time -l, reporting to a file so stderr stays the program's own."""
    report = os.path.join(WORK, "time.report")
    t0 = time.perf_counter()
    p = subprocess.run(["/usr/bin/time", "-l", "-o", report] + cmd, capture_output=True, text=True)
    wall = time.perf_counter() - t0
    with open(report) as f:
        rss = re.search(r"(\d+)\s+maximum resident set size", f.read())
    return p.returncode, wall, int(rss.group(1)) if rss else None, p.stderr

def pct(values, q):
    v = sorted(values)
    k = max(0, min(len(v) - 1, int(-(-q * len(v) // 1)) - 1))  # nearest rank
    return v[k]

def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()

def first_line(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    return (p.stdout or p.stderr).strip().splitlines()[0]

# Provenance: host, toolchain and compiler identity, so later runs can be matched.
print(f"# host: {os.uname().sysname} {os.uname().machine} {first_line(['sw_vers', '-productVersion'])}")
print(f"# ashe: {first_line([ASHE, '--version'])}  binary_sha256={sha256(ASHE)}")
print(f"# clang: {first_line(['clang', '--version'])}")
print(f"# git: {first_line(['git', '-C', os.path.dirname(os.path.abspath(ASHE)), 'rev-parse', 'HEAD'])}")
print("mode\tn\tsamples\tp50_build_s\tp95_build_s\tpeak_rss_bytes\texe_bytes\tunique_identity_symbols\tstdout_check\tsource_sha256\texe_sha256\tsample_list_s")
os.makedirs(WORK, exist_ok=True)
for mode, n in CONFIGS:
    d = os.path.join(WORK, f"{mode}_{n}")
    os.makedirs(d, exist_ok=True)
    src, exe = os.path.join(d, "main.ashe"), os.path.join(d, "main.bin")
    with open(src, "w") as f:
        f.write(source(mode, n))
    expected = "".join(f"{i}\n" for i in range(n))
    builds, rss_values = [], []
    ok = True
    for _ in range(SAMPLES):
        rc, wall, rss, err = timed([ASHE, "build", src, "-o", exe, "--release"])
        if rc != 0 or err.strip():
            print(f"REJECTED build {mode} {n}: rc={rc} stderr={err[:200]}", file=sys.stderr); ok = False; break
        builds.append(wall); rss_values.append(rss)
        r = run([exe])
        if r.stdout != expected or r.stderr != "" or r.returncode != 0:
            print(f"REJECTED output {mode} {n}: rc={r.returncode}", file=sys.stderr); ok = False; break
    if not ok:
        print(f"{mode}\t{n}\t-\t-\t-\t-\t-\t-\tFAILED\t-\t-\t-")
        continue
    nm = subprocess.run(["nm", exe], capture_output=True, text=True).stdout
    uniq = sum(1 for l in nm.splitlines() if "identity" in l and " T " in l or ("identity" in l and " t " in l))
    print(f"{mode}\t{n}\t{len(builds)}\t{pct(builds,0.5):.3f}\t{pct(builds,0.95):.3f}\t{max(rss_values)}\t{os.path.getsize(exe)}\t{uniq}\tPASS\t{sha256(src)}\t{sha256(exe)}\t{','.join(f'{b:.3f}' for b in builds)}")
