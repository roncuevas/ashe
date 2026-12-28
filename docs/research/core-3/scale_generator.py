import sys
mode, n, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
lines = []
if mode == "independent":
    for i in range(n):
        lines.append(f"struct S{i} {{\n    value: Int\n}}\n")
    lines.append("fn identity<T>(value: T) -> T {\n    return value\n}\n")
    lines.append("fn main() {")
    for i in range(n):
        lines.append(f"    const v{i} = identity(S{i}(value: {i}))")
        lines.append(f"    print(v{i}.value)")
    lines.append("}")
else:  # repeated: one type, n call sites
    lines.append("struct S0 {\n    value: Int\n}\n")
    lines.append("fn identity<T>(value: T) -> T {\n    return value\n}\n")
    lines.append("fn main() {")
    for i in range(n):
        lines.append(f"    const v{i} = identity(S0(value: {i}))")
        lines.append(f"    print(v{i}.value)")
    lines.append("}")
open(out, "w").write("\n".join(lines) + "\n")
