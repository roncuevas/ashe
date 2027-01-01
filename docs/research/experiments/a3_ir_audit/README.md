# IR comparison scripts and results

Used by [`../../A3_IR_AUDIT.md`](../../A3_IR_AUDIT.md).

```sh
REPO=<checkout> OUT=<evidence dir> WORK=<scratch dir> ./compare.sh <pr> <baseline> <candidate>
```

`results/<pr>/` holds the rerun: commits and toolchain (`compiler-*.txt`), input and
output hashes, and the verdict (`result.txt`). Build logs are not committed.

`compare.sh` differs from the script that produced the results only in taking its
paths from `REPO`, `OUT` and `WORK`, and reading `harness.rs` and `controls/` from
its own directory. That parametrized form was syntax-checked, not rerun.
