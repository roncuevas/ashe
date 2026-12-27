#!/usr/bin/env python3
"""Measure how error-cleanup code grows with the number of live owned locals.

Usage: cleanup_scaling.py ASHE [--sizes 50 100 200 400] [--rounds 3] [--int | --returns] [--no-rust]

Builds one Ashe function with N sequential fallible calls and the same Rust
function. A `clang` wrapper placed first on PATH records the time and the LLVM
text of every compiler process that `ashe build` starts. Every executable must
print "1". Works in a temporary directory and changes nothing else.
"""
import argparse, json, os, shutil, statistics, subprocess, sys, tempfile, time

WRAPPER = '''#!{python}
import json, os, shutil, subprocess, sys, time
args = sys.argv[1:]
for a in args:
    if a.endswith(".ll"):
        shutil.copy(a, {ll!r})
start = time.perf_counter()
code = subprocess.run([{real!r}] + args).returncode
with open({log!r}, "a") as f:
    f.write(json.dumps([{kind!r}, "-c" in args, time.perf_counter() - start]) + "\\n")
sys.exit(code)
'''


def ashe_returns(n):
    lines = "".join(f"    const a{i} = g({i})\n    if k == {i} {{ return a{i}.count }}\n" for i in range(n))
    return (
        "fn g(i: Int) -> Array<Int> { return [i] }\n"
        f"fn h(k: Int) -> Int {{\n{lines}    return 0\n}}\n"
        f"fn main() {{ print(h({n // 2})) }}\n"
    )


def ashe_source(n, owned):
    result, value = ("Array<Int>", "[i]") if owned else ("Int", "i")
    calls = "".join(f"    const a{i} = try g({i})\n" for i in range(n))
    return (
        "enum E { case x }\n"
        f"fn g(i: Int) throws E -> {result} {{\n    if i < 0 {{ throw E.x }}\n    return {value}\n}}\n"
        f"fn h() throws E {{\n{calls}}}\n"
        "fn main() {\n    do {\n        try h()\n        print(1)\n    } catch error { print(error) }\n}\n"
    )


def rust_source(n):
    calls = "".join(f"    let _a{i} = g({i})?;\n" for i in range(n))
    return (
        "#[inline(never)]\nfn g(i: i64) -> Result<Vec<i64>, ()> { if i < 0 { return Err(()); } Ok(vec![i]) }\n"
        f"#[inline(never)]\nfn h() -> Result<(), ()> {{\n{calls}    Ok(())\n}}\n"
        'fn main() { h().unwrap(); println!("1"); }\n'
    )


def timed(command, env=None):
    start = time.perf_counter()
    done = subprocess.run(command, env=env, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"{command} failed: {done.stderr or done.stdout}")
    return time.perf_counter() - start


def expect_one(path):
    done = subprocess.run([path], capture_output=True, text=True)
    if (done.returncode, done.stdout, done.stderr) != (0, "1\n", ""):
        sys.exit(f"wrong output from {path}: {done}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("ashe")
    parser.add_argument("--sizes", type=int, nargs="+", default=[50, 100, 200, 400])
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--int", action="store_true", help="control: locals without owned storage")
    parser.add_argument("--returns", action="store_true", help="early returns instead of errors; implies --no-rust")
    parser.add_argument("--no-rust", action="store_true")
    options = parser.parse_args()
    ashe = os.path.abspath(options.ashe)
    with tempfile.TemporaryDirectory() as work:
        os.chdir(work)
        os.mkdir("bin")
        for kind in ("clang", "dsymutil"):
            real = shutil.which(kind)
            if real:
                with open(f"bin/{kind}", "w") as f:
                    f.write(WRAPPER.format(python=sys.executable, ll=f"{work}/last.ll", real=real, log=f"{work}/log", kind=kind))
                os.chmod(f"bin/{kind}", 0o755)
        env = dict(os.environ, PATH=f"{work}/bin:{os.environ['PATH']}")
        for n in options.sizes:
            with open("p.ashe", "w") as f:
                f.write(ashe_returns(n) if options.returns else ashe_source(n, not options.int))
            with open("p.rs", "w") as f:
                f.write(rust_source(n))
            row = {}
            for _ in range(options.rounds):
                row.setdefault("check", []).append(timed([ashe, "check", "p.ashe"]))
                for profile, flags in (("debug", []), ("release", ["--release"])):
                    open("log", "w").close()
                    total = timed([ashe, "build", "p.ashe", "-o", "p.out", *flags], env)
                    expect_one("./p.out")
                    entries = [json.loads(line) for line in open("log")]
                    compile_ = sum(t for k, c, t in entries if k == "clang" and c)
                    link = sum(t for k, c, t in entries if k == "clang" and not c)
                    symbols = sum(t for k, c, t in entries if k == "dsymutil")
                    row.setdefault(f"{profile} total", []).append(total)
                    row.setdefault(f"{profile} clang -c", []).append(compile_)
                    row.setdefault(f"{profile} link", []).append(link)
                    row.setdefault(f"{profile} dsymutil", []).append(symbols)
                    row.setdefault(f"{profile} ashe+overhead", []).append(total - compile_ - link - symbols)
                    if profile == "debug":
                        text = open("last.ll").read()
                        size = os.path.getsize("p.out")
                if not (options.no_rust or options.returns):
                    row.setdefault("rust -O", []).append(timed(["rustc", "-O", "-Cpanic=abort", "p.rs", "-o", "r.out"]))
                    expect_one("./r.out")
            print(json.dumps({
                "n": n, "ll_lines": text.count("\n"), "ll_bytes": len(text),
                "drop_calls": text.count("call void @ashe_drop_"), "debug_exe_bytes": size,
                "median_s": {k: round(statistics.median(v), 3) for k, v in row.items()},
                "samples_s": {k: [round(sample, 6) for sample in v] for k, v in row.items()},
            }))


if __name__ == "__main__":
    main()
