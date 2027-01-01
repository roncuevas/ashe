import os, re, subprocess, sys, time, statistics
ashe, out = sys.argv[1], sys.argv[2]
os.makedirs(out + "/bin", exist_ok=True)
real = subprocess.check_output(["which", "clang"], text=True).strip()
shim = out + "/bin/clang"
open(shim, "w").write('#!/bin/sh\nfor a in "$@"; do case "$a" in *.ll) cp "$a" "$IR_OUT";; esac; done\nexec %s "$@"\n' % real)
os.chmod(shim, 0o755)
print("type n ir_bytes owner_flag_loads destroy_calls frame_O0 build_ms_p50")
for ty, ret, val in (("Int", "Int", "1"), ("Array<Int>", "Array<Int>", "[1, 2]")):
    for n in (1, 10, 50, 200):
        body = "".join(f"const f{i} = v()\nprint(await f{i})\n" for i in range(n))
        src = f"{out}/{ret[:3]}{n}.ashe"
        open(src, "w").write(f"async fn v() -> {ret} {{ return {val} }}\nasync fn work() {{\n{body}}}\nfn main() {{ concurrent {{ await work() }} }}\n")
        ll = src[:-5] + ".ll"
        env = dict(os.environ, PATH=out + "/bin:" + os.environ["PATH"], IR_OUT=ll)
        times = []
        for _ in range(5):
            t = time.perf_counter()
            subprocess.run([ashe, "build", src, "-o", src[:-5]], env=env, check=True, capture_output=True)
            times.append((time.perf_counter() - t) * 1000)
        subprocess.run([src[:-5]], check=True, capture_output=True)
        ir = open(ll).read()
        low = subprocess.check_output([real, "-O0", "-S", "-emit-llvm", "-x", "ir", ll, "-o", "-"], text=True, stderr=subprocess.DEVNULL)
        fn = re.search(r"define [^\n]*@[\w.]*work[\w.]*\([^\n]*\{(.*?)\n\}", low, re.S)
        sizes = re.findall(r"call [^\n]*@[\w.]*(?:alloc|malloc)\w*\(i64 (?:noundef )?(\d+)\)", fn.group(1)) if fn else []
        print(ty, n, len(ir), len(re.findall(r"load i1,", ir)), len(re.findall(r"coro\.destroy\(", ir)), ",".join(sizes) or "?", round(statistics.median(times), 1))
