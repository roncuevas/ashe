#!/usr/bin/env bash
set -euo pipefail

readonly commit="b19ef24b9a83ea8db398bc88aa312e5a1b5d32ff"
readonly repo_root="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
readonly timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
readonly output_dir="${repo_root}/benchmarks/results/fedora45-x86_64-native-io2-1a-tsan-${timestamp}"
readonly worktree="/tmp/ashe-pr41-tsan-worktree-${timestamp}"
readonly archive="/tmp/ashe-pr41-tsan-${timestamp}.tar.gz"

mkdir -p "$output_dir"
touch "$output_dir/session.log"

cleanup() {
    git -C "$repo_root" worktree remove --force "$worktree" >/dev/null 2>&1 || true
    git -C "$repo_root" worktree prune >/dev/null 2>&1 || true
    if [[ -d "$output_dir" ]]; then
        (cd "$output_dir" && sha256sum ./*.log ./*.exit environment.txt source-identity.txt >SHA256SUMS) || true
        tar -C "$(dirname "$output_dir")" -czf "$archive" "$(basename "$output_dir")" || true
        if [[ -f "$archive" ]]; then
            sha256sum "$archive" >"$archive.sha256"
        fi
    fi
}
trap cleanup EXIT

die() {
    printf 'ERROR: %s\n' "$*" | tee -a "$output_dir/session.log" >&2
    exit 2
}

printf 'IO2-1a Fedora 45 native TSan gate\nUTC: %s\nRepository: %s\n' "$timestamp" "$repo_root" | tee -a "$output_dir/session.log"
[[ "$(uname -m)" == x86_64 ]] || die "Se requiere x86_64; detectado $(uname -m)."
[[ -r /etc/os-release ]] || die "No se puede leer /etc/os-release."
# shellcheck disable=SC1091
source /etc/os-release
[[ "${VERSION_ID:-}" == 45 ]] || die "Se requiere Fedora 45; detectado ${PRETTY_NAME:-desconocido}."
if command -v systemd-detect-virt >/dev/null; then
    virtualization="$(systemd-detect-virt || true)"
    [[ -z "$virtualization" || "$virtualization" == none ]] || die "Se detectó virtualización ($virtualization); ejecuta esto en el host físico."
fi
command -v rustup >/dev/null || die "Falta rustup para seleccionar Rust 1.100.1."
command -v clang >/dev/null || die "Falta Clang."
git -C "$repo_root" cat-file -e "${commit}^{commit}" || die "El commit funcional $commit no está disponible localmente. Ejecuta git fetch antes del script."

{
    printf 'Fedora: %s\n' "${PRETTY_NAME:-unknown}"
    printf 'VERSION_ID=%s\n' "$VERSION_ID"
    uname -a
    printf '\nVirtualization/container detection:\n'
    if command -v systemd-detect-virt >/dev/null; then
        systemd-detect-virt || true
        systemd-detect-virt --container || true
        systemd-detect-virt --vm || true
    else
        printf 'systemd-detect-virt unavailable\n'
    fi
    printf '\nASLR setting (read only):\n'
    cat /proc/sys/kernel/randomize_va_space
    printf '\nToolchains:\n'
    rustc +1.100.1 --version --verbose
    cargo +1.100.1 --version --verbose
    clang --version
    printf '\nSource identity:\n'
    git -C "$repo_root" rev-parse HEAD
    git -C "$repo_root" status --short --branch
    printf 'Functional commit: %s\n' "$commit"
} >"$output_dir/environment.txt" 2>&1 || die "No se pudo capturar el entorno o falta Rust 1.100.1."
grep -q '^rustc 1\.100\.1 ' "$output_dir/environment.txt" || die "No está disponible rustc 1.100.1."
grep -q '^cargo 1\.100\.1 ' "$output_dir/environment.txt" || die "No está disponible cargo 1.100.1."
cat "$output_dir/environment.txt" | tee -a "$output_dir/session.log"

unset ASHE_TSAN_DOCKER
git -C "$repo_root" worktree add --detach "$worktree" "$commit"
[[ "$(git -C "$worktree" rev-parse HEAD)" == "$commit" ]] || die "El worktree no quedó en el commit funcional esperado."

status=0
run_case() {
    local test_name="$1"
    local log_name="$2"
    printf '\n=== Running %s ===\n' "$test_name" | tee -a "$output_dir/session.log"
    local result=0
    if TSAN_OPTIONS=halt_on_error=1:second_deadlock_stack=1 \
        cargo +1.100.1 test --locked -p ashe-cli --test async_external_wakeup \
        "$test_name" -- --exact --nocapture 2>&1 | tee "$output_dir/$log_name" | tee -a "$output_dir/session.log"; then
        result=0
    else
        result=${PIPESTATUS[0]}
    fi
    printf '%s\n' "$result" >"$output_dir/$log_name.exit"
    if (( result != 0 )); then
        printf 'FAILED (%s): exit %s\n' "$test_name" "$result" | tee -a "$output_dir/session.log"
        status=1
    else
        printf 'PASSED (%s)\n' "$test_name" | tee -a "$output_dir/session.log"
    fi
}

cd "$worktree"
run_case concurrent_duplicate_wakeups_finish_before_operation_retirement duplicate-wakeups.log
run_case nested_group_await_completion_is_thread_sanitizer_clean nested-group-completion.log

printf '\nSource worktree: %s\n' "$(git rev-parse HEAD)" >"$output_dir/source-identity.txt"
printf '\nEvidence directory: %s\nEvidence archive: %s\n' "$output_dir" "$archive" | tee -a "$output_dir/session.log"
printf 'Evidence files are stored in the checkout at %s; archive: %s. Review and commit the evidence directory if it should be versioned.\n' "$output_dir" "$archive" | tee -a "$output_dir/session.log"
exit "$status"
