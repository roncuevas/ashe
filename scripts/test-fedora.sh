#!/usr/bin/env bash
# Fedora 44 platform setup, then the shared validation.
set -Eeuo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"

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

export ASHE_PLATFORM_NAME="Fedora 44"
exec bash "$repo_root/scripts/validate-common.sh"
