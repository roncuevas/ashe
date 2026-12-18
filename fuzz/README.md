# Frontend fuzzing

The isolated fuzz package exercises the public lexer and parser entry points with arbitrary byte input. Each target converts bytes with `String::from_utf8_lossy` because those APIs accept valid Rust strings; malformed source-file UTF-8 belongs to the CLI input layer and needs separate regression tests.

Install the pinned cargo-fuzz release and run a bounded campaign from this directory:

```sh
cargo install cargo-fuzz --version 0.13.2 --locked
cargo +nightly fuzz run lexer -- -max_total_time=30 -max_len=4096 -timeout=2 -seed=20261215
cargo +nightly fuzz run parser -- -max_total_time=30 -max_len=4096 -timeout=2 -seed=20261215
cargo +nightly fuzz run package_manifest -- -max_total_time=30 -max_len=4096 -timeout=2 -seed=20261215
```

The checked-in corpora seed each target with valid and malformed Ashe-like inputs. LibFuzzer adds coverage discoveries to the corpus directory and saves crashes under `artifacts/`; generated files are ignored so only reviewed `.ashe` seeds are tracked. A reproducible seed and time/input bounds make CI cost predictable, but a short campaign is not a proof of parser correctness or memory safety.
