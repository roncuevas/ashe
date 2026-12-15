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

packages=(rustup clang compiler-rt gcc python3)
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

printf '\n==> Formatting\n'
cargo +1.100.1 fmt --all -- --check

printf '\n==> Workspace tests\n'
cargo +1.100.1 test --workspace --locked

printf '\n==> Clippy\n'
cargo +1.100.1 clippy --workspace --all-targets --locked -- -D warnings

printf '\n==> Package workspace crates\n'
cargo +1.100.1 package --workspace --no-verify --offline --allow-dirty
python3 scripts/verify-crate-archives.py

printf '\n==> Benchmark harness tests\n'
python3 -m unittest discover -s benchmarks -p 'test_*.py'

printf '\n==> AddressSanitizer and UndefinedBehaviorSanitizer ownership test\n'
cargo +1.100.1 test -p ashe-cli --test check_command executes_heap_and_c_runtime_paths_under_sanitizers -- --exact

printf '\n==> Native sample\n'
cargo +1.100.1 run --locked --quiet -p ashe-cli -- run benchmarks/fixtures/ashe/core.ashe

printf '\nAll Fedora checks passed.\n'
