#!/usr/bin/env bash
set -Eeuo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

if [[ ! -r /etc/os-release ]]; then
    printf 'Cannot identify the operating system. Run this script on Fedora.\n' >&2
    exit 2
fi

# shellcheck disable=SC1091
source /etc/os-release
if [[ "${ID:-}" != fedora ]]; then
    printf 'Expected Fedora; found %s.\n' "${PRETTY_NAME:-unknown OS}" >&2
    exit 2
fi

printf 'Testing on %s (%s)\n' "${PRETTY_NAME:-Fedora}" "$(uname -m)"

packages=(git rustup clang compiler-rt gcc python3)
if (( EUID == 0 )); then
    dnf install -y "${packages[@]}"
else
    if ! command -v sudo >/dev/null 2>&1; then
        printf 'Install sudo or run this script as root to install Fedora packages.\n' >&2
        exit 2
    fi
    sudo dnf install -y "${packages[@]}"
fi

export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v rustup >/dev/null 2>&1; then
    if ! command -v rustup-init >/dev/null 2>&1; then
        printf 'Fedora installed rustup-init but its executable is unavailable.\n' >&2
        exit 2
    fi
    rustup-init -y --default-toolchain none
    export PATH="$HOME/.cargo/bin:$PATH"
fi

rustup toolchain install 1.100.1 --profile minimal --component clippy --component rustfmt
rustup toolchain install nightly-2026-12-16 --profile minimal

printf '\n==> Formatting\n'
cargo +1.100.1 fmt --all -- --check

printf '\n==> Rust source file size policy\n'
python3 - <<'PY'
from pathlib import Path
import sys

files = sorted(Path("crates").rglob("*.rs"))
sizes = [(len(path.read_text(encoding="utf-8").splitlines()), path) for path in files]
oversized = [(lines, path) for lines, path in sizes if lines > 1_000]

if oversized:
    print("Rust source files exceed the 1,000-line review threshold:", file=sys.stderr)
    for lines, path in oversized:
        print(f"  {lines:>5} {path}", file=sys.stderr)
    sys.exit(1)

largest = sorted(sizes, reverse=True)[:5]
print(f"Checked {len(files)} Rust source files; none exceed 1,000 lines.")
if largest:
    print("Largest files:")
    for lines, path in largest:
        print(f"  {lines:>5} {path}")
PY

printf '\n==> Workspace tests\n'
cargo +1.100.1 test --workspace --locked

printf '\n==> IO1 benchmark results (Debug/Release and synchronous baseline)\n'
cargo +1.100.1 test -p ashe-cli --test async_io1_benchmark --locked -- --exact measures_io1_wakeup_and_idle_behavior_in_native_profiles --show-output

printf '\n==> Clippy\n'
cargo +1.100.1 clippy --workspace --all-targets --locked -- -D warnings

printf '\n==> Package workspace crates\n'
cargo +1.100.1 package --workspace --no-verify --offline --allow-dirty
python3 scripts/verify-crate-archives.py

printf '\n==> Benchmark harness tests\n'
python3 -m unittest discover -s benchmarks -p 'test_*.py'

printf '\n==> Architecture layering (controls, then the workspace graph)\n'
ASHE_ARCH_TOOLCHAIN=1.100.1 python3 -m unittest discover -s scripts -p 'test_check_architecture.py'
python3 scripts/check_architecture.py --toolchain 1.100.1

printf '\n==> AddressSanitizer and UndefinedBehaviorSanitizer ownership test\n'
cargo +1.100.1 test -p ashe-cli --test sanitizers executes_heap_and_c_runtime_paths_under_sanitizers -- --exact

printf '\n==> Native sample\n'
cargo +1.100.1 run --locked --quiet -p ashe-cli -- run benchmarks/fixtures/ashe/core.ashe

printf '\n==> Install and run CLI from a fresh root\n'
install_root="$(mktemp -d)"
trap 'rm -rf "$install_root"' EXIT
cargo +1.100.1 install --path crates/ashe-cli --locked --offline --root "$install_root"
installed_ashe="$install_root/bin/ashe"
installed_version="$("$installed_ashe" --version)"
if [[ "$installed_version" != "ashe 0.1.0" ]]; then
    printf 'Expected installed CLI version "ashe 0.1.0"; found "%s".\n' "$installed_version" >&2
    exit 1
fi
"$installed_ashe" check benchmarks/fixtures/ashe/core.ashe
installed_output="$("$installed_ashe" run benchmarks/fixtures/ashe/core.ashe)"
expected_output=$'sample\nposition: 12, 7\nwest'
if [[ "$installed_output" != "$expected_output" ]]; then
    printf 'Installed CLI produced unexpected sample output:\n%s\n' "$installed_output" >&2
    exit 1
fi

async_source="benchmarks/fixtures/ashe/async_taskgroup.ashe"
expected_async_output="$(cat benchmarks/fixtures/ashe/async_taskgroup.stdout)"
for profile in debug release; do
    async_binary="$install_root/async-$profile"
    build_args=(build "$async_source" -o "$async_binary")
    if [[ "$profile" == release ]]; then
        build_args+=(--release)
    fi
    # The installed compiler must link its bundled bridge without Cargo or rustc.
    async_build_output="$(env PATH=/usr/bin:/bin "$installed_ashe" "${build_args[@]}")"
    if [[ "$async_build_output" != "Built $async_binary" ]]; then
        printf 'Installed Ashe failed to build the %s async consumer:\n%s\n' "$profile" "$async_build_output" >&2
        exit 1
    fi
    async_output="$("$async_binary")"
    if [[ "$async_output" != "$expected_async_output" ]]; then
        printf 'Installed Ashe produced unexpected %s async output:\n%s\n' "$profile" "$async_output" >&2
        exit 1
    fi
done

printf '\nAll Fedora checks passed.\n'
