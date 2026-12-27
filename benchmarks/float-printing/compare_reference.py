"""Compare a candidate output file against CPython repr (shortest round-trip).

Usage: compare_reference.py <vectors_dir> <candidate.txt>
A line matches when its decimal value equals the reference value (signed zero
compared by sign), and its significant digit count equals the reference count.
"""
import sys
from decimal import Decimal

def digits(d):
    t = d.normalize().as_tuple()
    return len(t.digits) if d != 0 else 1

def main():
    vectors, candidate = sys.argv[1], sys.argv[2]
    ref = open(f"{vectors}/doubles.ref").read().split("\n")[:-1]
    got = open(candidate).read().split("\n")[:-1]
    assert len(ref) == len(got), (len(ref), len(got))
    bad = []
    for i, (r, g) in enumerate(zip(ref, got)):
        dr, dg = Decimal(r), Decimal(g)
        same_sign = r.startswith("-") == g.startswith("-")
        if dr != dg or digits(dr) != digits(dg) or not same_sign:
            bad.append((i, r, g))
    print(f"compared {len(ref)} mismatches {len(bad)}")
    for b in bad[:10]:
        print(b)
    return 1 if bad else 0

if __name__ == "__main__":
    sys.exit(main())
