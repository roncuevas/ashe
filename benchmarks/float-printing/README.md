# Float printing evaluation (CORE-2B-0)

Reproducible harness for the shortest round-trip evaluation recorded in
`docs/reuse-decisions.md` ("CORE-2B-0 measured evaluation") and in
`docs/FLOAT64_TEXT_FORMAT.md` §7. Vectors are regenerated from a fixed seed
and are not committed (16 MB).

## Inputs

- `gen_vectors.py <count>`: seed `20261227`; 22 edge values, then uniformly
  random 64-bit patterns excluding NaN and infinities. Writes `doubles.bin`
  (little-endian binary64) and `doubles.ref` (CPython `repr`, the shortest
  round-trip reference). Reference `doubles.ref` SHA-256 prefix `41205b3f1e43b583`
  on the run recorded below.
- Ryu source: `https://github.com/ulfjack/ryu` at commit `4c0618b`
  (`ryu/` subdirectory). Pass its checkout root with `-I`.

## Commands

```sh
python3 gen_vectors.py 2000000
clang -O2 -I <ryu checkout> -o ryu_bench <ryu>/ryu/{d2s,f2s,d2fixed,generic_128}.c ryu_bench.c -lm
./ryu_bench dump && python3 compare_reference.py . ryu.txt
clang -O2 -I <ryu checkout> -o roundtrip_check <ryu>/ryu/{d2s,f2s,d2fixed,generic_128}.c roundtrip_check.c -lm
./roundtrip_check          # exits 1 on any failure
./ryu_bench time            # Ryu, printf %.15g, libc shortest loop
./ryu_bench libc && python3 compare_reference.py . libc.txt
rustc --edition 2021 -O -o rust_oracle rust_format_oracle.rs && ./rust_oracle && python3 compare_reference.py . rust.txt
clang++ -std=c++17 -O2 -o tc tochars_oracle.cpp && ./tc && python3 compare_reference.py . tochars.txt
```

`compare_reference.py` counts a line as a mismatch when its decimal value,
its significant digit count, or its sign differs from the reference.

## Recorded run (macOS 27.3 Darwin arm64, clang 22.1.8, rustc 2021 -O)

| Check | Result |
|---|---|
| Ryu `d2s_buffered` vs CPython `repr` | 0 / 2,000,000 mismatches |
| Ryu bit-exact round-trip | 0 failures |
| No shorter digit string round-trips | 0 failures |
| Ryu canonical digits equal the correctly rounded decimal at the same digit count | 0 failures |
| libc loop (`%.Pg` + `strtod`) vs reference | 0 / 2,000,000 mismatches |
| `std::to_chars` vs reference | 0 / 2,000,000 mismatches |
| Rust `format!("{:e}")` vs reference | 473 / 2,000,000 mismatches; all are exact 17-digit ties, both outputs round-trip |

Timings (2,000,000 values, three runs each, same boundary for every candidate:
only the conversion into a reused buffer is timed, with a summed length as the
sink; output files are written in an untimed pass; the host was under varying
load, so ranges are reported):

| Implementation | Time range |
|---|---|
| Ryu `d2s_buffered` | 0.067–0.122 s |
| `std::to_chars` (scientific) | 0.071–0.147 s |
| Rust `{:e}` into a reused `String` | 0.236–0.268 s |
| `printf("%.15g")` (current runtime) | 1.61–2.15 s |
| libc shortest loop | 12.5–15.6 s |

Correctness of the Ryu output with canonical decimal comparison
(`roundtrip_check.c`): 0 round-trip, 0 minimality, 0 nearest failures.

Fedora x86_64 and aarch64 runs are not in this record; they are required before integration.
