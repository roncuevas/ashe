#!/usr/bin/env bash
# Ubuntu 24.04 x86_64 platform setup, then the shared validation.
#
# LLVM/Clang 22.1.8 comes from apt.llvm.org (noble, llvm-toolchain-noble-22).
# The repository signing key is pinned by fingerprint, and the packages are
# pinned by exact version. Ubuntu's archive does not carry LLVM 22.
set -Eeuo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"

readonly LLVM_KEY_FINGERPRINT="6084F3CF814B57C1CF12EFD515CF4D18AF4F7421"
readonly LLVM_KEY_URL="https://apt.llvm.org/llvm-snapshot.gpg.key"
readonly LLVM_REPO="deb [signed-by=/usr/share/keyrings/llvm-snapshot.gpg] https://apt.llvm.org/noble/ llvm-toolchain-noble-22 main"
readonly LLVM_VERSION="1:22.1.8~++20260714014902+ca7933e47d3a-1~exp1~20260714135019.80"

if [[ ! -r /etc/os-release ]]; then
    printf 'Cannot identify the operating system. Run this script on Ubuntu 24.04.\n' >&2
    exit 2
fi

# shellcheck disable=SC1091
source /etc/os-release
if [[ "${ID:-}" != ubuntu || "${VERSION_ID:-}" != 24.04 ]]; then
    printf 'Expected Ubuntu 24.04; found %s.\n' "${PRETTY_NAME:-unknown OS}" >&2
    exit 2
fi
if [[ "$(uname -m)" != x86_64 ]]; then
    printf 'Expected x86_64; found %s.\n' "$(uname -m)" >&2
    exit 2
fi

printf 'Testing on %s (%s)\n' "$PRETTY_NAME" "$(uname -m)"

sudo_cmd=()
if (( EUID != 0 )); then
    sudo_cmd=(sudo)
fi

# Verify the repository key before trusting it: fingerprint first, then install.
key_tmp="$(mktemp -d)"
trap 'rm -rf "$key_tmp"' EXIT
curl --fail --silent --show-error --location --output "$key_tmp/llvm.asc" "$LLVM_KEY_URL"
actual_fingerprint="$(gpg --batch --with-colons --import-options show-only --import "$key_tmp/llvm.asc" \
    | awk -F: '$1 == "fpr" { print $10; exit }')"
if [[ "$actual_fingerprint" != "$LLVM_KEY_FINGERPRINT" ]]; then
    printf 'apt.llvm.org key fingerprint mismatch: %s\n' "$actual_fingerprint" >&2
    exit 1
fi
gpg --batch --dearmor --output "$key_tmp/llvm-snapshot.gpg" "$key_tmp/llvm.asc"
"${sudo_cmd[@]}" install -m 0644 "$key_tmp/llvm-snapshot.gpg" /usr/share/keyrings/llvm-snapshot.gpg

printf '%s\n' "$LLVM_REPO" | "${sudo_cmd[@]}" tee /etc/apt/sources.list.d/llvm-22.list >/dev/null
"${sudo_cmd[@]}" apt-get update

# Exact versions for the LLVM packages. Build tools that are already on the
# runner image are not pinned here.
"${sudo_cmd[@]}" apt-get install -y \
    "clang-22=$LLVM_VERSION" \
    "llvm-22=$LLVM_VERSION" \
    "libclang-rt-22-dev=$LLVM_VERSION" \
    python3 git

# Ashe invokes `clang` by name with a minimal PATH, so the versioned driver is
# exposed as /usr/bin/clang.
"${sudo_cmd[@]}" ln -sfn /usr/bin/clang-22 /usr/bin/clang

printf 'Installed LLVM packages:\n'
dpkg-query -W -f='  ${Package} ${Version}\n' clang-22 llvm-22 libclang-rt-22-dev

if ! command -v rustup >/dev/null 2>&1; then
    printf 'rustup is required on the Ubuntu runner image.\n' >&2
    exit 2
fi

export ASHE_PLATFORM_NAME="Ubuntu 24.04"
exec bash "$repo_root/scripts/validate-common.sh"
