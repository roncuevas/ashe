# AI-native token and protocol simulation

Counts the tokens a coding agent would read and write in scripted tasks, per code form and edit protocol. **No model is called**: nothing here measures success, accuracy or how often a model errs. These are the figures cited by [`AI_NATIVE_AI5_2C_DESIGN.md`](../../../docs/AI_NATIVE_AI5_2C_DESIGN.md).

## Reproduce

Needs Rust (Edition 2024), Git with the repository's history, and Python 3 (the published run used 3.14.7). No model weights, inference runtime or paid service. The tokenizer packages and the Qwen `tokenizer.json` are downloaded once.

```sh
python3 -m venv /tmp/ashe-tokenizers
/tmp/ashe-tokenizers/bin/pip install --require-hashes -r benchmarks/requirements-tokenizers.txt
# Downloads the pinned Qwen tokenizer into ~/.cache/ashe/tokenizers and checks its hash.
/tmp/ashe-tokenizers/bin/python benchmarks/count_tokens.py --no-cache \
    --output-json /tmp/ashe-counts.json --output-csv /tmp/ashe-counts.csv
PYTHON=/tmp/ashe-tokenizers/bin/python benchmarks/ai-native/simulation/reproduce.sh /tmp/ashe-simulation
```

`reproduce.sh` exports the two commits below into the work directory, builds there (release, `--locked`), runs every script and compares each output byte for byte with [`expected/`](expected/). It exits with 1 if any differs. It changes nothing in the checkout.

| Input | Pin |
|---|---|
| Compiler, corpus and `dump` | `5b661db8fcb3071e9cd635b896ec3312533d5361` |
| `ashe-representations apply`, for `apply_check.py` | `b0bb09b9b2dd1f53808cebd9268573d104f283f6` |
| Corpus of `ends.py` | the 107 `.ashe` files of `b0bb09b`, in [`corpus-ends.sha256`](corpus-ends.sha256) |
| Corpus of `run.py` | the 104 `.ashe` files of the measured commit, with their SHA-256 in [`corpus.sha256`](corpus.sha256) |
| Tokenizers | `cl100k_base` and `o200k_base` of `tiktoken` 0.14.0; Qwen2.5-Coder with `tokenizers` 0.23.3, pinned in [`tokenizer-lock.json`](../../tokenizer-lock.json) |

To measure another commit, change `MEASURED` and write a new `corpus.sha256`; the results then differ and are a new measurement, not a reproduction.

## Parameters

| Parameter | Value | Where |
|---|---|---|
| Generated projects | 1, 6, 30 and 96 blocks (S, M, L, XL) | `projects.py` |
| Forms | `human`, `minimal`, `g1`, `g1-complete`, `g1.1-a`, two alias rules | `reps.py` |
| Protocols | full file, search/replace, unified diff, handle JSON | `run.py`, `edits.py` |
| Instructions of each form and protocol, and task statements | the complete text that is counted | `prompts.py` |
| Fixed alias rule | name of 8 or more characters, used 3 or more times | `reps.py` |

## Files

| File | Does | Writes |
|---|---|---|
| `run.py` | Tasks, reading policies, failure scenarios, corpus sizes, cost accounting | `results.json` |
| `report.py` | Tables from `results.json` | `tables.md` |
| `context.py` | Handle updates, rename, context, repetition | `context-tables.md` |
| `check.py` | Every search/replace request rebuilds its target | `check.txt` |
| `ends.py` | Cost of explicit statement ends and named declaration closers | `ends.txt` |
| `apply_check.py` | Every simulated edit goes through `apply` | `apply_check.txt` |
| `dump/` | Tokens, nodes and names from the repository's lexer and node index | |

## Results

On the corpus of `run.py` (95 parsed files), `o200k` tokens against human source: minimal layout −17.9 %, G1 −18.6 %, G1-complete −18.5 %, G1.1-A −18.1 %, aliases −23.3 % (chosen with the tokenizer) and −20.3 % (fixed rule). On the corpus of `ends.py` (96 parsed ASCII files), explicit ends add 1.4 to 1.7 % and named closers 1.6 to 2.0 % to G1-complete. The two rows were measured on different corpora and are not one series.

The first local run reported −23.4 % and −20.4 % for aliases: the aliased forms dropped everything between declarations, imports included. `reps.py` now keeps it and asserts that no token is lost.

## Accounting

- **total** (`unique`): instructions, task, everything read, everything written and replies, each once.
- **output**: what the model would write.
- **processed**: the whole history counted again at every turn, with no prompt cache.
- Instructions on how to write Ashe itself are equal for every arm and left out.

## Limits

- The generated projects are **repetitive**: equal lines in many blocks force long search anchors, which penalizes search/replace.
- One file per project; no navigation between files, reasoning tokens or tool-call wrappers.
- The compact forms have no decoder: nothing checks that they read back.
- Handle ids in `run.py` are ordinals, not `NodeId`s, and its replies are written after the handle protocol of the AI-5 design. `context.py` uses `NodeId`s.
- Diagnostics are `ashe check` output on the human layout, whatever form the arm uses.
- The scripted agent always picks the right place and writes the right code first time, except in the scripted failures.
- `check.py` compares ignoring whitespace. In `run.py`, unified diff and handle requests are counted and never executed.
- `apply_check.py` has 38 edits: 37 give the expected text and one, with 193 operations, is rejected by the 64-operation limit.
- Compiler queries are counted, not checked to contain the answer.
- `report.py` labels some views as estimates; they do not exist in the tool.
