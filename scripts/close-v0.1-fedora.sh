#!/usr/bin/env bash
set -Eeuo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

if [[ ! -r /etc/os-release ]]; then
    printf 'Cannot identify the operating system. Run this script on Fedora 45 x86_64.\n' >&2
    exit 2
fi

# shellcheck disable=SC1091
source /etc/os-release
architecture="$(uname -m)"
if [[ "${ID:-}" != fedora || "${VERSION_ID:-}" != 45 || "$architecture" != x86_64 ]]; then
    printf 'Expected Fedora 45 x86_64; found %s (%s).\n' "${PRETTY_NAME:-unknown OS}" "$architecture" >&2
    exit 2
fi

if [[ -e /.dockerenv || -e /run/.containerenv ]]; then
    printf 'This release baseline requires physical Fedora hardware, not a container.\n' >&2
    exit 2
fi
if command -v systemd-detect-virt >/dev/null 2>&1; then
    container_type="$(systemd-detect-virt --container 2>/dev/null || true)"
    virtual_machine="$(systemd-detect-virt --vm 2>/dev/null || true)"
    if [[ -n "$container_type" && "$container_type" != none ]]; then
        printf 'Detected a %s container; run this script on physical Fedora.\n' "$container_type" >&2
        exit 2
    fi
    if [[ -n "$virtual_machine" && "$virtual_machine" != none ]]; then
        printf 'Detected a %s virtual machine; run this script on physical Fedora.\n' "$virtual_machine" >&2
        exit 2
    fi
fi

working_tree_status="$(git status --porcelain --untracked-files=all -- Cargo.toml Cargo.lock crates scripts benchmarks)"
ignored_crate_files="$(git ls-files --others --ignored --exclude-standard -- crates)"
if [[ -n "$working_tree_status" || -n "$ignored_crate_files" ]]; then
    printf 'The closure run requires committed source files and no local changes.\n' >&2
    if [[ -n "$working_tree_status" ]]; then
        printf '%s\n' "$working_tree_status" >&2
    fi
    if [[ -n "$ignored_crate_files" ]]; then
        printf 'Ignored files under crates/:\n%s\n' "$ignored_crate_files" >&2
    fi
    exit 2
fi

export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.100.1
timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
run_id="fedora${VERSION_ID}-${architecture}-native-${timestamp}-$$"
cli_report_dir="benchmarks/results/${run_id}"
cargo_report="benchmarks/results/fedora${VERSION_ID}-${architecture}-native-cargo-build-${timestamp}-$$.json"

if [[ -e "$cli_report_dir" || -e "$cargo_report" ]]; then
    printf 'Refusing to overwrite benchmark artifacts for run %s.\n' "$run_id" >&2
    exit 2
fi

printf '==> Full Fedora validation\n'
bash scripts/test-fedora.sh

printf '\n==> Native Fedora CLI performance\n'
bash scripts/measure-fedora-performance.sh "$cli_report_dir"

printf '\n==> Native Fedora Cargo build performance\n'
python3 benchmarks/measure_cargo_build.py \
    --repeats 5 \
    --host-label "Fedora Linux ${VERSION_ID} ${architecture} native" \
    --output "$cargo_report"

printf '\n==> Commit Fedora v0.1 baseline reports\n'
git add -- "$cli_report_dir" "$cargo_report"
git commit --only \
    -m "perf(benchmarks): record Fedora 45 v0.1 baseline" \
    -m "Run ID: ${run_id}" \
    -- "$cli_report_dir" "$cargo_report"

printf '\nFedora 45 v0.1 closure checks and baselines passed.\n'
printf 'Created commit %s; push it to origin when ready.\n' "$(git rev-parse --short HEAD)"
