#!/usr/bin/env bash
# compare.sh <pr> <baseline commit> <candidate commit>
#   REPO  an Ashe checkout that holds both commits
#   OUT   where the evidence goes (one directory per <pr>)
#   WORK  scratch space; only $WORK/audit/<pr> is created and removed
# Each side is built into its own target directory.
set -euo pipefail
pr=$1; base=$2; cand=$3
HERE=$(cd "$(dirname "$0")" && pwd)
: "${REPO:?}" "${OUT:?}" "${WORK:?}"
S=$WORK; O=$OUT; R=$REPO
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
D=$S/audit/$pr; E=$O/$pr
[ ! -e "$E" ] || { echo "$E exists"; exit 1; }
rm -rf "$D"; mkdir -p "$D/inputs" "$E"
git -C "$R" merge-base --is-ancestor "$base" "$cand"
# One input tree for both compilers: the candidate's sources, plus the control.
git -C "$R" archive "$cand" | tar -x -C "$D/inputs"
git -C "$R" ls-tree -r --name-only "$cand" | grep '\.ashe$' > "$E/sources.list"
cp "$HERE/controls/$pr.ashe" "$D/inputs/zz_control.ashe"; echo zz_control.ashe >> "$E/sources.list"
(cd "$D/inputs" && tr '\n' '\0' < "$E/sources.list" | xargs -0 shasum -a 256) > "$E/inputs.sha256"
for side in baseline candidate; do
  commit=$base; [ $side = candidate ] && commit=$cand
  git -C "$R" worktree add -q --detach "$D/$side" "$commit"
  cp "$HERE/harness.rs" "$D/$side/crates/ashe-cli/tests/zz_tmp_ir.rs"
  mkdir -p "$D/out-$side"
  (cd "$D/$side" && IR_ROOT="$D/inputs" IR_OUT="$D/out-$side" IR_LIST="$E/sources.list" CARGO_TARGET_DIR="$D/target-$side" \
    cargo test --locked -p ashe-cli --test zz_tmp_ir > "$E/build-$side.log" 2>&1)
  bin=$(ls -t "$D/target-$side"/debug/deps/zz_tmp_ir-* | grep -v '\.d$' | head -1)
  { echo "commit $(git -C "$D/$side" rev-parse HEAD)"; echo "crates tree $(git -C "$D/$side" rev-parse HEAD:crates)"
    echo "tracked changes: $(git -C "$D/$side" status --porcelain --untracked-files=no | wc -l | tr -d ' ')"
    echo "compiler binary sha256 $(shasum -a 256 "$bin" | cut -d' ' -f1)"; rustc -Vv | tr '\n' ' '; echo; cargo -V
    echo "profile test, CARGO_INCREMENTAL=0, debug symbols off"; } > "$E/compiler-$side.txt"
  (cd "$D/out-$side" && shasum -a 256 * ) > "$E/outputs-$side.sha256"
  git -C "$R" worktree remove --force "$D/$side"
done
fail() { echo "INVALID: $*" | tee "$E/result.txt"; exit 1; }
want=$(wc -l < "$E/sources.list" | tr -d ' ')
for side in baseline candidate; do
  [ "$(ls "$D/out-$side" | wc -l | tr -d ' ')" = "$want" ] || fail "$side is missing outputs"
  [ -z "$(find "$D/out-$side" -type f -empty)" ] || fail "$side has empty outputs"
  n=$(ls "$D/out-$side" | grep -v '^zz_control' | grep -c '\.ll$')
  [ "$n" = 76 ] || fail "$side emitted $n modules, expected 76"
done
b=$(cd "$D/out-baseline" && cat zz_control.ashe.*); c=$(cd "$D/out-candidate" && cat zz_control.ashe.*)
[ "$(ls "$D/out-baseline" | grep '^zz_control')" != "$(ls "$D/out-candidate" | grep '^zz_control')" ] || [ "$b" != "$c" ] || fail "the control is equal"
diff -rq "$D/out-baseline" "$D/out-candidate" | grep -v zz_control > "$E/differences.txt" || true
{ echo "inputs $want (76 modules, $((want - 77)) refused, 1 control)"
  echo "control: $(ls "$D/out-baseline" | grep '^zz_control') -> $(ls "$D/out-candidate" | grep '^zz_control')"
  echo "differences beyond the control: $(wc -l < "$E/differences.txt" | tr -d ' ')"; } | tee "$E/result.txt"
rm -rf "$D"
