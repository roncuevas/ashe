# Deterministic double vectors for the CORE-2B-0 float-printing evaluation.
# Usage: python3 gen_vectors.py <count>   (writes doubles.bin and doubles.ref in the current directory)
import random, struct, sys
random.seed(20261227)
N = int(sys.argv[1])
edge = [0.0, -0.0, 5e-324, 2.2250738585072014e-308, 1.7976931348623157e308, 0.1, 0.2, 0.3,
        1e23, 9007199254740992.0, 9007199254740993.0, 2**-1074, 2.0**-1022, 1e-7, 123456789.0,
        1.0, 100.0, 1e16, 1e15, 3.141592653589793, 2.0**63, 2.0**-30]
vals = list(edge)
while len(vals) < N:
    bits = random.getrandbits(64)
    x = struct.unpack('<d', struct.pack('<Q', bits))[0]
    if x != x or x in (float('inf'), float('-inf')):
        continue
    vals.append(x)
with open('doubles.bin', 'wb') as f:
    for x in vals:
        f.write(struct.pack('<d', x))
with open('doubles.ref', 'w') as f:
    for x in vals:
        r = repr(x)  # CPython repr: shortest round-trip (David Gay algorithm)
        f.write(r + '\n')
print('generated', len(vals))
