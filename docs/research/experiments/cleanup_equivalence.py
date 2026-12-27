#!/usr/bin/env python3
"""Compare two Ashe compilers on random programs full of cleanup exits.

Usage: cleanup_equivalence.py BASE CANDIDATE COUNT [ALLOC_COUNT_DYLIB]

Each program mixes owned locals, conditional moves, nested catches, loops and
breaks, then fails at every possible call. Both executables must print the same
text, exit the same way and, with the allocation counter, perform the same
number of allocations and frees. Seeds are 0..COUNT-1, so a failure can be
replayed. Every fourth program is a release build.
"""
import os, random, re, subprocess, sys, tempfile

B, P = map(os.path.abspath, sys.argv[1:3])
N = int(sys.argv[3])
env = dict(os.environ)
if len(sys.argv) > 4:
    env["DYLD_INSERT_LIBRARIES"] = os.path.abspath(sys.argv[4])
os.chdir(tempfile.mkdtemp())
HEAD='''enum E { case x(Int) }
struct S { a: Array<Int>, n: String }
fn arr(i: Int, bad: Int) throws E -> Array<Int> { if i == bad { throw E.x(i) }
 return [i, i + 1] }
fn str(i: Int, bad: Int) throws E -> String { if i == bad { throw E.x(i) }
 return "s\\(i)" }
fn rec(i: Int, bad: Int) throws E -> S { return S(a: try arr(i, bad), n: try str(i + 1000, bad)) }
fn eat(v: own Array<Int>) -> Int { return v.count }
'''
def gen(r):
    k=[0]; body=[]
    def block(depth,ind,scope):
        out=[]; scope=list(scope)
        for _ in range(r.randint(1,5)):
            c=r.random(); i=k[0]; k[0]+=1
            if c<.3: out.append(f"var v{i} = try arr({i}, bad)"); scope.append(("v",i))
            elif c<.45: out.append(f"const t{i} = try str({i}, bad)\nprint(t{i})")
            elif c<.55: out.append(f"const r{i} = try rec({i}, bad)\nprint(r{i}.n)")
            elif c<.7 and scope:
                n=r.choice(scope)[1]
                out.append(f"if bad > {r.randint(0,20)} {{ print(eat(v{n}))\nv{n} = [{i}] }}")
            elif c<.8 and depth<3: out.append(f"do {{\n{block(depth+1,ind,scope)}\n}} catch error {{ print(\"c{i}\")\nprint(error) }}")
            elif c<.9 and depth<3: out.append(f"for q{i} in 0..<2 {{\n{block(depth+1,ind,scope)}\nif q{i} == bad {{ break }}\n}}")
            elif scope: out.append(f"print(v{r.choice(scope)[1]}.count)")
            else: out.append(f"print({i})")
        return "\n".join(out)
    b=block(0,0,[])
    m=k[0]
    return HEAD+"fn h(bad: Int) throws E {\n"+b+"\n}\nfn main() {\nfor bad in -1..<"+str(m+1)+" { do { try h(bad)\nprint(\"ok\") } catch error { print(error) } }\nfor bad in 1000..<"+str(1000+m)+" { do { try h(bad) } catch error { print(error) } }\n}\n"
compared = rejected = 0
live = set()
for seed in range(N):
    with open("f.ashe", "w") as f:
        f.write(gen(random.Random(seed)))
    results = []
    for compiler in (B, P):
        flags = ["--release"] if seed % 4 == 0 else []
        built = subprocess.run([compiler, "build", "f.ashe", "-o", "f.out", *flags], capture_output=True, text=True)
        if built.returncode:
            results.append(("rejected", built.stderr))
            continue
        ran = subprocess.run(["./f.out"], capture_output=True, text=True, env=env)
        runtime_stderr = ran.stderr
        counts = None
        if len(sys.argv) > 4:
            reports = list(re.finditer(r"(?m)^allocs=(\d+) frees=(\d+) reallocs=(\d+) bytes=(\d+)\r?(?:\n|\Z)", runtime_stderr))
            if len(reports) != 1:
                sys.exit(f"seed {seed}: expected one allocation counter report for {compiler}, found {len(reports)}: {runtime_stderr!r}")
            report = reports[0]
            counts = report.groups()[:2]
            runtime_stderr = runtime_stderr[:report.start()] + runtime_stderr[report.end():]
        if runtime_stderr:
            sys.exit(f"seed {seed}: unexpected runtime stderr from {compiler}: {runtime_stderr!r}")
        results.append((ran.returncode, ran.stdout, runtime_stderr, counts))
    if results[0] != results[1]:
        sys.exit(f"seed {seed} differs in {os.getcwd()}: {results}")
    if results[0][0] == "rejected":
        rejected += 1
        continue
    if results[0][0] != 0:
        sys.exit(f"seed {seed} failed: {results[0]}")
    compared += 1
    if results[0][3]:
        allocs, frees = map(int, results[0][3])
        live.add(allocs - frees)
print(f"identical {compared}, rejected {rejected}, live allocations at exit {sorted(live)}")
