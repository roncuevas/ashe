"""stress.py <binary> <runs> <parallel>: classifies the outcome of every run."""
import subprocess, sys, collections, re, os, concurrent.futures as cf
exe, rounds = sys.argv[1], int(sys.argv[2])
env = dict(os.environ, TSAN_OPTIONS="halt_on_error=1:second_deadlock_stack=1")
def run(i):
    try:
        p = subprocess.run([exe], capture_output=True, env=env, timeout=30)
    except subprocess.TimeoutExpired:
        return i, "timeout", ""
    err = p.stderr.decode(errors="replace")
    if p.returncode == 0 and p.stdout == b"29\n1\n1\n" and not err:
        return i, "ok", ""
    m = re.search(r"SUMMARY: ThreadSanitizer: (.*)", err)
    kind = m.group(1).split("/")[-1] if m else f"rc={p.returncode} out={p.stdout!r}"
    return i, re.sub(r"\(\S+\+0x\w+\)", "", kind), err
counts = collections.Counter()
with cf.ThreadPoolExecutor(int(sys.argv[3])) as pool:
    for i, kind, err in pool.map(run, range(rounds)):
        counts[kind] += 1
        if kind != "ok" and counts[kind] <= 3:
            open(f"report_{os.path.basename(exe)}_{i}.txt", "w").write(err or kind)
print(dict(counts))
