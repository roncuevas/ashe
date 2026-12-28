"""Token-level simulation of candidate rules for `ident <` in expressions.
Not Ashe's parser: it tests the disambiguation decision in isolation.
Tokens: ('id', s), ('op', s), ('(' ')' '[' ']' ',' '>>' '>' '<' '&&' etc.)."""
import sys, time
sys.setrecursionlimit(100000)

TYPE_WORDS = {"Int", "Bool", "Float64", "String"}

def parse_type(toks, i, budget):
    """Scan a type-like sequence. Returns (end_index, steps) or (None, steps)."""
    steps = 0
    if i >= len(toks) or toks[i][0] != "id":
        return None, steps
    i += 1
    while True:
        steps += 1
        if steps > budget:
            return None, steps
        if i < len(toks) and toks[i] == ("op", "<"):
            i += 1
            while True:
                j, s = parse_type(toks, i, budget - steps)
                steps += s
                if j is None:
                    return None, steps
                i = j
                if i < len(toks) and toks[i] == ("op", ","):
                    i += 1
                    continue
                break
            if i < len(toks) and toks[i] == ("op", ">"):
                i += 1
                continue
            if i < len(toks) and toks[i] == ("op", ">>"):
                return "split", steps  # needs >> splitting; handled by caller
            return None, steps
        if i + 1 < len(toks) and toks[i] == ("[", ) and toks[i + 1] == ("]",):
            i += 2
            continue
        return i, steps

def scan_generic(toks, i, budget=None):
    """Returns (is_generic, cost). i points at '<' after an identifier."""
    budget = budget if budget is not None else 10**9
    j, cost = parse_type(toks, i, budget)  # treat '<' scan as type args
    if j is None or j == "split":
        return False, cost
    return None, cost  # caller inspects token after the closing '>'

NESTING_BOUND = 64  # R3 bounds nesting depth, not total tokens scanned

def close_index(toks, i, budget, nesting_bound=None):
    """Walk the type-argument list starting at '<' (index i). Return (index_after_close, steps).
    budget caps total tokens scanned; nesting_bound caps delimiter depth."""
    depth = 0
    steps = 0
    k = i
    while k < len(toks):
        steps += 1
        if steps > budget:
            return None, steps
        t = toks[k]
        if t == ("op", "<"):
            depth += 1
            if nesting_bound is not None and depth > nesting_bound:
                return None, steps
        elif t == ("op", ">"):
            depth -= 1
            if depth == 0:
                return k + 1, steps
        elif t == ("op", ">>"):
            depth -= 2
            if depth <= 0:
                return (k + 1 if depth == 0 else None), steps
        elif t[0] not in ("id", "op", ",") and t not in (("[",), ("]",), ("?",)):
            return None, steps
        elif t == ("op", "&&") or t == ("op", "||"):
            return None, steps
        k += 1
    return None, steps

FOLLOW_DEFINITE = {("(",), (")",), ("]",), ("}",), (":",), (";",), (",",), (".",), ("?",), ("op", "=="), ("op", "!="), ("op", "|"), ("op", "^")}

def rule_syntactic_paren(toks, i, budget=10**9):
    """R1: generic iff type-args close and '(' follows. Purely syntactic."""
    end, steps = close_index(toks, i, budget)
    if end is None:
        return False, steps
    return end < len(toks) and toks[end] == ("(",), steps

def rule_csharp(toks, i, budget=10**9):
    """R2: C#-style follow-set. Definite generic on follow-set tokens; identifier
    after '>' is treated as comparison here (C# uses context flags, not modeled)."""
    end, steps = close_index(toks, i, budget)
    if end is None:
        return False, steps
    if end >= len(toks):
        return False, steps
    nxt = toks[end]
    if nxt in FOLLOW_DEFINITE or nxt == ("op", "&&") and False:
        return True, steps
    if nxt in (("op", "&&"), ("op", "||"), ("op", "<"), ("op", "<="), ("op", ">="), ("op", "&")):
        return True, steps  # C# definite follow-tokens
    return False, steps

def rule_bounded_memo(toks, i, budget=10**9):
    """R3: R1 with nesting depth capped at NESTING_BOUND. Wide lists are not capped."""
    end, steps = close_index(toks, i, budget, nesting_bound=NESTING_BOUND)
    if end is None:
        return False, steps
    return end < len(toks) and toks[end] == ("(",), steps

def rule_square(toks, i, budget=10**9):
    """R4: f[T](x). '[' after identifier is indexing; a bracket list is a generic
    only if the callee is known to be generic (name lookup), so syntax alone says index."""
    return False, 1

def rule_turbofish(toks, i, budget=10**9):
    """R5: f::<T>(x). Only '::' followed by '<' starts type arguments."""
    return False, 1

def rule_contextual(toks, i, budget=10**9):
    """R6: no explicit arguments; always comparison in expressions."""
    return False, 1

def tokenize(src):
    import re
    out = []
    for m in re.finditer(r"[A-Za-z_][A-Za-z_0-9]*|>>|<=|>=|==|!=|&&|\|\||[<>(),\[\]?&|^:;.=+\-*/%]|\d+", src):
        s = m.group(0)
        if s.isdigit():
            out.append(("int", s))
        elif s[0].isalpha() or s[0] == "_":
            out.append(("id", s))
        elif s in "()[]{},;:?.":
            out.append((s,))
        else:
            out.append(("op", s))
    return out

CASES = [
    # (label, source, truth) where truth is 'generic' or 'comparison' for the first '<'
    ("generic call one arg", "identity<Int>(x)", "generic"),
    ("generic nested >>", "first<Array<Int>>(x)", "generic"),
    ("comparison &&", "a < b && c > d", "comparison"),
    ("comparison, paren after >", "(a < b) == (c > (d))", "comparison"),
    ("two args, paren after >", "g(a < b, c > (d))", "comparison"),
    ("two args, ident after >", "g(a < b, c > d)", "comparison"),
    ("parenthesised left operand", "g((a) < b, c > (d))", "comparison"),
    ("shift after", "a << 2", "comparison"),
    ("indexing then call", "table[i](x)", "comparison"),
    ("plain comparison", "a < b", "comparison"),
    ("comparison then call", "x = a < b", "comparison"),
    ("nested generic in call", "f<g<Int>>(x)", "generic"),
    ("generic with array arg", "f<[Int]>(x)", "generic"),
]

def adversarial(n):
    return "a " + " ".join(["<", "a"] * n)

if __name__ == "__main__":
    rules = [("R1 syntactic '(' after >", rule_syntactic_paren),
             ("R2 C#-style follow set", rule_csharp),
             ("R3 bounded lookahead (64)", rule_bounded_memo),
             ("R4 f[T]() (no syntax rule)", rule_square),
             ("R5 f::<T>() (turbofish)", rule_turbofish),
             ("R6 contextual, no explicit args", rule_contextual)]
    print("## Verdicts on real ambiguous cases (True = generic)")
    for label, src, truth in CASES:
        toks = tokenize(src)
        i = next((k for k, t in enumerate(toks) if t == ("op", "<") and k > 0 and toks[k-1][0] == "id"), None)
        if i is None:
            print(f"{label:30s} truth={truth:10s} (no 'ident <' site: not a generic candidate; all rules keep it a comparison or index)")
            continue
        row = []
        for name, fn in rules:
            # table lookups use the token before '<' as the callee
            g, _ = fn(toks, i)
            row.append("generic" if g else "comparison")
        ok = ["ok" if r == truth else "WRONG" for r in row]
        print(f"{label:30s} truth={truth:10s} " + " | ".join(f"{r}:{o}" for r, o in zip(row, ok)))
    print()
    wide = "f<" + ", ".join(["Int"] * 33) + ">(x)"
    wt = tokenize(wide)
    print("## Wide list (33 arguments, depth 1):", wide[:20] + "...")
    for name, fn in rules[:3]:
        print(f"  {name:32s} generic={fn(wt, 1)[0]}")
    print()
    print("## Cost on adversarial input 'a < a < a ...' (N operators, no closing '>')")
    for n in [250, 1000, 4000]:
        toks = tokenize(adversarial(n))
        for name, fn in [("R1 unbounded", rule_syntactic_paren), ("R3 bounded 64", rule_bounded_memo)]:
            t0 = time.perf_counter()
            total_steps = 0
            for k, t in enumerate(toks):
                if t == ("op", "<"):
                    _, s = fn(toks, k)
                    total_steps += s
            dt = (time.perf_counter() - t0) * 1000
            print(f"N={n:5d} {name:16s} steps={total_steps:>10d} time_ms={dt:9.2f}")
