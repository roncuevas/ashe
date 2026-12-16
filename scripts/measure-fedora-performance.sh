#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

if (( $# > 1 )); then
    echo "Usage: $0 [output-directory]" >&2
    exit 2
fi

if [[ ! -r /etc/os-release ]]; then
    echo "Cannot identify the host OS: /etc/os-release is unavailable." >&2
    exit 1
fi
# shellcheck disable=SC1091
source /etc/os-release
if [[ "${ID:-}" != fedora ]]; then
    echo "Run this benchmark on native Fedora; detected ${PRETTY_NAME:-unknown OS}." >&2
    exit 1
fi

container_type=""
if [[ -e /.dockerenv ]]; then
    container_type=docker
elif [[ -e /run/.containerenv ]]; then
    container_type=podman
elif command -v systemd-detect-virt >/dev/null 2>&1; then
    detected_container="$(systemd-detect-virt --container 2>/dev/null || true)"
    if [[ -n "$detected_container" && "$detected_container" != none ]]; then
        container_type="$detected_container"
    fi
fi
if [[ -n "$container_type" ]]; then
    echo "Detected a ${container_type} container; run this benchmark on physical Fedora." >&2
    exit 1
fi

if command -v systemd-detect-virt >/dev/null 2>&1; then
    virtual_machine="$(systemd-detect-virt --vm 2>/dev/null || true)"
    if [[ -n "$virtual_machine" && "$virtual_machine" != none ]]; then
        echo "Detected a ${virtual_machine} virtual machine; run this benchmark on physical Fedora." >&2
        exit 1
    fi
fi

arch="$(uname -m)"
host_label="native Fedora ${VERSION_ID:-unknown} ${arch}"
timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
output_dir="${1:-benchmarks/results/fedora${VERSION_ID:-unknown}-${arch}-native-${timestamp}-$$}"
target_dir="${CARGO_TARGET_DIR:-target}"
compiler="${target_dir%/}/debug/ashe"

if ! command -v cargo >/dev/null 2>&1 || ! command -v clang >/dev/null 2>&1; then
    echo "Install Rust/Cargo and Clang first; see docs/PLATFORMS.md." >&2
    exit 1
fi
clang_version="$(clang --version | head -n 1)"
if [[ -z "$clang_version" ]]; then
    echo "Could not read the installed Clang version." >&2
    exit 1
fi
echo "Using ${clang_version}; each CLI report records the Clang version."

echo "Building Ashe CLI on ${host_label}..."
cargo build --locked -p ashe-cli
mkdir -p "$output_dir"

measure() {
    local mode="$1"
    local profile="$2"
    local repeats="$3"
    local output="$output_dir/${mode}-${profile}.json"
    local -a profile_args=()
    if [[ "$profile" == release ]]; then
        profile_args+=(--release)
    fi
    echo "Measuring ${mode} (${profile})..."
    python3 benchmarks/measure_cli.py \
        --binary "$compiler" \
        --mode "$mode" \
        --host-label "$host_label" \
        --warmup 2 \
        --repeats "$repeats" \
        "${profile_args[@]}" \
        --output "$output"
}

measure check debug 30
measure build debug 10
measure run debug 30
measure build release 10
measure run release 30

echo "Fedora performance reports saved under ${output_dir}."
