#!/usr/bin/env python3
"""Stand-in for `clang` that gives every Ashe trap a report. Experiment only.

Save as an executable named `clang` first on PATH and set REAL_CLANG. Each
`llvm.trap` in the LLVM text becomes a call to one cold function that flushes
buffered output, prints a site number, and aborts. A compiler would pass the
reason and location instead; the cost on the successful path is the same shape:
one constant argument in a block that does not run.
"""
import os, re, subprocess, sys

args = sys.argv[1:]
for index, name in enumerate(args):
    if name.endswith(".ll"):
        text = open(name).read()
        count = [0]

        def replace(match):
            count[0] += 1
            return f"call void @ashe_experiment_trap(i32 {count[0]})"

        text = re.sub(r"call void @llvm\.trap\(\)", replace, text)
        helper = ('\n@ashe_experiment_format = private constant [20 x i8] c"trap at site %d\\0A\\00\\00\\00\\00"\n'
                  "define internal void @ashe_experiment_trap(i32 %site) cold noinline noreturn {\n")
        for symbol, declaration in (("fflush", "declare i32 @fflush(ptr)\n"), ("abort", "declare void @abort()\n"),
                                    ("dprintf", "declare i32 @dprintf(i32, ptr, ...)\n")):
            if not re.search(rf"^declare .*@{symbol}\(", text, re.M):
                helper = declaration + helper
        text += "\n" + helper + ("  %a = call i32 @fflush(ptr null)\n"
                          "  %b = call i32 (i32, ptr, ...) @dprintf(i32 2, ptr @ashe_experiment_format, i32 %site)\n"
                          "  call void @abort()\n  unreachable\n}\n")
        open(name, "w").write(text)
        if os.environ.get("TRAP_LOG"):
            open(os.environ["TRAP_LOG"], "a").write(f"{count[0]} trap sites\n")
sys.exit(subprocess.run([os.environ["REAL_CLANG"], *args]).returncode)
