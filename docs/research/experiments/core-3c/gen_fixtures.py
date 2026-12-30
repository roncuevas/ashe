# Generates the CORE-3c measurement fixtures (docs/research/core-3/CORE_3C_MEASUREMENTS.md).
# Usage: python3 gen_fixtures.py <output-directory>
import os, sys
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
def w(name, src):
    open(os.path.join(out, name + ".ash"), "w").write(src + "\n")
BOX = "struct Box<T> { value: T }\n"
def indep(n):  # n distinct instances Box<S_i>
    s = "".join(f"struct S{i} {{ x: Int }}\n" for i in range(n))
    fields = ", ".join(f"f{i}: Box<S{i}>" for i in range(n))
    return BOX + s + f"struct Outer {{ {fields} }}\nfn main() {{}}\n"
def repeated(n):  # n applications of the same Box<S0>
    fields = ", ".join(f"f{i}: Box<S0>" for i in range(n))
    return BOX + "struct S0 { x: Int }\n" + f"struct Outer {{ {fields} }}\nfn main() {{}}\n"
def nested(d):  # Box<Box<...<Int>>> depth d
    t = "Int"
    for _ in range(d): t = f"Box<{t}>"
    return BOX + f"struct Outer {{ f: {t} }}\nfn main() {{}}\n"
def valid_rec(n):  # valid recursion via Array indirection, n declarations
    s = "".join(f"struct Tree{i}<T> {{ items: Array<Tree{i}<T>>, v: T }}\n" for i in range(n))
    return s + "struct Holder { t: Tree0<Int> }\nfn main() {}\n"
def grow():  # infinite expansion
    return BOX + "struct Grow<T> { value: T, next: Grow<Box<T>> }\nstruct Outer { g: Grow<Int> }\nfn main() {}\n"
def dbl(d):  # doubling via Pair<T,T>
    return ("struct Pair<T, U> { a: T, b: U }\n"
            "struct Dbl<T> { p: Dbl<Pair<T, T>> }\n"
            "struct Outer { d: Dbl<Int> }\nfn main() {}\n")
def shared(d):  # shared substructure reused in several fields
    t = "S0"
    for _ in range(d): t = f"Pair<{t}, {t}>"
    return ("struct S0 { x: Int }\nstruct Pair<T, U> { a: T, b: U }\n"
            f"struct Outer {{ a: {t}, b: {t}, c: {t} }}\nfn main() {{}}\n")
def control(n):  # non-generic control, same field count, no generics
    s = "".join(f"struct S{i} {{ x: Int }}\n" for i in range(n))
    fields = ", ".join(f"f{i}: S{i}" for i in range(n))
    return s + f"struct Outer {{ {fields} }}\nfn main() {{}}\n"
for n in [1, 10, 100, 512, 1000, 1024, 1025, 2000]:
    w(f"indep_{n}", indep(n)); w(f"control_{n}", control(n))
for n in [100, 1024, 2000]:
    w(f"repeated_{n}", repeated(n))
for d in [1, 8, 16, 32, 63, 64, 65, 100, 200]:
    w(f"nested_{d}", nested(d))
w("valid_rec_1", valid_rec(1)); w("valid_rec_100", valid_rec(100))
w("grow", grow())
for d in [5, 10, 17, 20, 30]:
    w(f"dbl_{d}", dbl(d))
for d in [2, 6, 10, 12, 14, 16]:
    w(f"shared_{d}", shared(d))
print("ok")

# Depth boundary fixtures (nest_N) and extreme depth, kept separate from the families above.
for d in list(range(62, 70)) + [1000, 5000]:
    t = "Int"
    for _ in range(d):
        t = f"Box<{t}>"
    w(f"nest_{d}", BOX + f"struct Outer {{ f: {t} }}\nfn main() {{}}\n")
