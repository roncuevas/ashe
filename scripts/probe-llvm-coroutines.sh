#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fixture="$repo_root/benchmarks/fixtures/runtime/llvm_coroutine_probe.cpp"
state_machine_fixture="$repo_root/benchmarks/fixtures/runtime/explicit_state_machine_probe.c"

for tool in clang++ clang opt; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        printf 'Missing required tool: %s\n' "$tool" >&2
        exit 1
    fi
done

tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/ashe-coroutine-probe.XXXXXX")"
trap 'rm -rf "$tmp_dir"' EXIT

clang++ -std=c++20 -O0 -Xclang -disable-llvm-passes -S -emit-llvm \
    "$fixture" -o "$tmp_dir/unlowered.ll"
if ! grep -q 'call i8 @llvm.coro.suspend' "$tmp_dir/unlowered.ll"; then
    printf 'Expected coroutine suspension intrinsic in unlowered LLVM IR.\n' >&2
    exit 1
fi

opt -passes='coro-early,coro-split,coro-elide,coro-cleanup' -S \
    "$tmp_dir/unlowered.ll" -o "$tmp_dir/lowered.ll"
for function in resume destroy cleanup; do
    if ! grep -q "define .*@_Z4worki\\.$function" "$tmp_dir/lowered.ll"; then
        printf 'Expected generated coroutine %s function in lowered LLVM IR.\n' "$function" >&2
        exit 1
    fi
done
if grep -Eq 'call .*@llvm\.coro\.' "$tmp_dir/lowered.ll"; then
    printf 'Coroutine intrinsics remain after the lowering pass pipeline.\n' >&2
    exit 1
fi
clang -c "$tmp_dir/lowered.ll" -o "$tmp_dir/lowered.o"
clang -O0 -c "$tmp_dir/unlowered.ll" -o "$tmp_dir/direct-debug.o"
clang -O2 -c "$tmp_dir/unlowered.ll" -o "$tmp_dir/direct-release.o"

for profile in debug release; do
    if [[ "$profile" == debug ]]; then
        optimization='-O0'
    else
        optimization='-O2'
    fi
    clang++ -std=c++20 "$optimization" "$fixture" -o "$tmp_dir/$profile"
    output="$("$tmp_dir/$profile")"
    expected=$'dropped\nresumed\ndropped'
    if [[ "$output" != "$expected" ]]; then
        printf 'Unexpected %s output:\n%s\n' "$profile" "$output" >&2
        exit 1
    fi

    clang "$optimization" "$state_machine_fixture" -o "$tmp_dir/$profile-state-machine"
    state_machine_output="$("$tmp_dir/$profile-state-machine")"
    if [[ "$state_machine_output" != "$expected" ]]; then
        printf 'Unexpected explicit state-machine %s output:\n%s\n' \
            "$profile" "$state_machine_output" >&2
        exit 1
    fi
done

clang_version="$(clang++ --version | head -n 1)"
opt_version="$(opt --version | sed -n '/version/{p;q;}')"
printf 'Coroutine probes passed (Clang: %s; opt: %s).\n' \
    "$clang_version" "$opt_version"
