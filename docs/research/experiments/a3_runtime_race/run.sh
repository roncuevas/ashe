#!/usr/bin/env bash
# run.sh <work dir> [runs]  — from a clean Ashe checkout on macOS or Linux with clang.
# Keeps the IR and C of nested_group_await_completion_is_thread_sanitizer_clean,
# forces the producer/destroy order under ASan, then stresses the TSan build.
# It measures the runtime in the checkout; to measure the candidate fix, apply
# lifetime-lock.patch to the checkout first.
set -euo pipefail
work=$(mkdir -p "$1" && cd "$1" && pwd); runs=${2:-2000}
here=$(cd "$(dirname "$0")" && pwd); repo=$(git -C "$here" rev-parse --show-toplevel)
mkdir -p "$work/shim" "$work/keep"
cat > "$work/shim/clang" <<'SHIM'
#!/bin/sh
case " $* " in *" -fsanitize=thread "*)
  for a in "$@"; do case "$a" in *.ll|*.c) [ -f "$a" ] && cp "$a" "$ASHE_KEEP/";; esac; done;;
esac
PATH="$ASHE_REAL_PATH" exec clang "$@"
SHIM
chmod +x "$work/shim/clang"
(cd "$repo" && ASHE_KEEP="$work/keep" ASHE_REAL_PATH="$PATH" PATH="$work/shim:$PATH" \
  cargo test --locked -p ashe-cli --test async_external_wakeup \
  nested_group_await_completion_is_thread_sanitizer_clean)
cp "$work"/keep/ashe-tsan-*.ll "$work/prog.ll"
cp "$work"/keep/ashe-tsan-*.c "$work/rt.c"
# The generated IR names macOS's stdout symbol; Linux calls it stdout.
[ "$(uname)" = Darwin ] || sed -i 's/@__stdoutp/@stdout/g' "$work/prog.ll"
python3 -I "$here/force_order.py" "$work/rt.c" "$work/forced.c"
flags=(-g -D_GNU_SOURCE -DASHE_IO_TESTING -O1 -fno-omit-frame-pointer -Wno-override-module -x ir "$work/prog.ll" -x c)
[ "$(uname)" != Darwin ] || flags=("${flags[@]/-D_GNU_SOURCE/-D_DARWIN_C_SOURCE}")
clang -fsanitize=address "${flags[@]}" "$work/forced.c" -pthread -o "$work/asan_forced"
clang -fsanitize=thread "${flags[@]}" "$work/rt.c" -pthread -o "$work/tsan"
uaf=0; clean=0
for _ in $(seq 1 20); do
  if "$work/asan_forced" >"$work/out.txt" 2>"$work/err.txt"; then clean=$((clean + 1)); fi
  if grep -q heap-use-after-free "$work/err.txt"; then uaf=$((uaf + 1)); fi
done
echo "forced order: clean=$clean/20 use-after-free=$uaf/20"
cd "$work" && python3 -I "$here/stress.py" ./tsan "$runs" 8
