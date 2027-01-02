#!/usr/bin/env bash
# Rebuild every figure from the measured commit and compare it with expected/.
# Usage: reproduce.sh WORK_DIR   (WORK_DIR must be empty or missing)
# PYTHON selects an interpreter with benchmarks/requirements-tokenizers.txt installed.
set -euo pipefail

MEASURED=5b661db8fcb3071e9cd635b896ec3312533d5361 # sources, corpus, compiler
LATER=b0bb09b9b2dd1f53808cebd9268573d104f283f6    # `apply`, and the corpus of ends.py

here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
python=${PYTHON:-python3}
mkdir -p "${1:?usage: reproduce.sh WORK_DIR}"
work=$(cd "$1" && pwd)
[ -z "$(ls -A "$work")" ] || { echo "WORK_DIR is not empty: $work" >&2; exit 2; }

export_commit() {
    mkdir "$2"
    git -C "$repo" archive "$1" | tar -x -C "$2"
}
export_commit "$MEASURED" "$work/source"
export_commit "$LATER" "$work/later"
scripts="$work/source/benchmarks/ai-native/simulation"
mkdir -p "$scripts"
cp -R "$here"/*.py "$here"/corpus.sha256 "$here"/dump "$scripts/"

build() { CARGO_TARGET_DIR="$work/target" cargo build --release --locked "$@"; }
(cd "$work/source" && build -p ashe-cli)
build --manifest-path "$scripts/dump/Cargo.toml"
build --manifest-path "$work/later/benchmarks/ai-native/representations/Cargo.toml"

export ASHE="$work/target/release/ashe"
export DUMP="$work/target/release/dump"
export TOOL="$work/target/release/ashe-representations"
export PYTHONDONTWRITEBYTECODE=1

cd "$scripts"
"$python" run.py "$work/run"
"$python" check.py "$work/run" >check.txt
"$python" report.py
"$python" context.py "$work/context"
later="$work/later/benchmarks/ai-native/simulation"
mkdir -p "$later"
cp "$here"/ends.py "$here"/reps.py "$later/"
cp "$here"/corpus-ends.sha256 "$later/corpus.sha256"
"$python" "$later/ends.py" "$DUMP" >ends.txt
"$python" apply_check.py "$work/apply" >apply_check.txt

status=0
for name in results.json tables.md context-tables.md check.txt ends.txt apply_check.txt; do
    if cmp -s "$name" "$here/expected/$name"; then
        echo "same      $name"
    else
        echo "DIFFERENT $name (new copy: $scripts/$name)"
        status=1
    fi
done
exit $status
