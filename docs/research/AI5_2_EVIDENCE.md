# AI-5.2 evidence: scripts, output and sketches

Companion of [`AI_NATIVE_AI5_2_DESIGN.md`](../AI_NATIVE_AI5_2_DESIGN.md). Measured on 2026-12-31 on macOS ARM64 at `3d8c27c`, with the tokenizers of `benchmarks/tokenizer-lock.json` (tiktoken 0.14.0, tokenizers 0.23.3, no special tokens). They are proxies, not the counters of commercial models. The corpus is every tracked `.ashe` file the parser accepts.

## 1. Reproducing

`dump` is a throwaway Cargo binary with path dependencies on `ashe-lexer` and `ashe-parser`; `ashe` is a release build. Put `main.rs`, `measure.py` and `sketches.json` below in a directory outside the repository, then:

```text
measure.py REPO DUMP_BINARY QWEN_TOKENIZER_JSON OUTPUT_DIR
```

The output of section 2 came from one run.

## 2. Output

```text
parsed 94 rejected 9
tokens, current source: cl100k 14563, o200k 15073, qwen 17722
tokens, minimal layout: cl100k 12024, o200k 12487, qwen 15183
printer: files 94, identical 62, original lines 1624, lines recovered 1467
human 423 111 111 111
minimal 293 83 83 83
G1 224 76 76 76
A 281 81 81 81
B 342 116 116 116
C 281 80 80 80
```

The shares per redundancy are the table of section 3.1 of the design. Sketch lines are: bytes, then `cl100k`, `o200k`, Qwen tokens.

## 3. Sketches

The human source is `benchmarks/ai-native/corpus/single/errors_throws_do_catch.ashe`. None of these is parsed by anything.

### Base

```text
enum ParseError{case empty case negative(Int)}fn parse(value:Int)throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative(value)}return value*2}fn main(){do{const doubled=try parse(4)print(doubled)print(try parse(-3))}catch error{print("error \(error)")}}
```

### G1 (original)

```text
E ParseError{empty negative(Int)}f parse(value:Int)!ParseError>Int{?value==0{^ParseError.empty}?value<0{^ParseError.negative(value)}<value*2}f main(){d{c d=$parse(4)print(d)print($parse(-3))}k error{print("error \(error)")}}
```

### G1.1-A

```text
enum ParseError{empty negative(Int)}fn parse(value:Int)throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative(value)}return value*2}fn main{do{const doubled=try parse(4)print(doubled)print(try parse(-3))}catch error{print("error \(error)")}}
```

### G1.1-C

```text
enum ParseError{empty;negative Int}fn parse value:Int throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative value;}return value*2;}fn main{do{const doubled=try parse 4;print doubled;print(try parse -3);}catch error{print "error \(error)";}}
```

### G1.1-B

```text
enum ParseError 2 empty 0 negative 1 Int
fn parse 1 value Int throws ParseError Int 3
if == value 0 1
throw . ParseError empty
if < value 0 1
throw call . ParseError negative 1 value
return * value 2
fn main 0 1
do 3 error 1
const doubled try call parse 1 4
call print 1 doubled
call print 1 try call parse 1 - 3
call print 1 "error \(error)"
```

Rules of the variants: **A** drops `case` in an enum and the `()` of `fn main`. **C** also writes a call's arguments after its name, ends such a call with `;` where the next token would not end it, separates enum cases with `;`, and keeps parentheses only around a nested call. **B** writes every operator and call before its operands; `call f N` takes `N` arguments, and a declaration states how many members or statements follow.

## 4. Scripts

### `dump/src/main.rs`

```rust
use ashe_lexer::PieceKind;
use ashe_parser::NodeIndex;

fn main() {
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path).unwrap_or_default();
        let Ok((_, index)) = NodeIndex::parse(&source) else {
            println!("S\t{path}");
            continue;
        };
        println!("F\t{path}");
        for piece in index.view().pieces() {
            let (a, b) = (piece.span.start, piece.span.end);
            match piece.kind {
                PieceKind::Token(kind) => println!("T\t{a}\t{b}\t{kind:?}"),
                PieceKind::Comment => println!("C\t{a}\t{b}"),
                _ => {}
            }
        }
        for node in index.nodes() {
            println!("N\t{}\t{}\t{:?}", node.range.start, node.range.end, node.kind);
        }
        for name in index.names() {
            println!("I\t{}\t{}\t{:?}", name.span.start, name.span.end, name.role);
        }
    }
}
```

### `measure.py`

```python
"""AI-5.2 probes. Usage: measure.py REPO DUMP QWEN_TOKENIZER_JSON OUTPUT_DIR"""
import collections, difflib, hashlib, json, re, subprocess, sys
from pathlib import Path
import tiktoken
from tokenizers import Tokenizer

repo, dumper, qwen_path, out = (Path(a).resolve() for a in sys.argv[1:5])
lock = json.loads((repo / "benchmarks/tokenizer-lock.json").read_text())
assert hashlib.sha256(qwen_path.read_bytes()).hexdigest() == lock["huggingface"]["tokenizer_sha256"]
qwen = Tokenizer.from_file(str(qwen_path))
cl, o2 = tiktoken.get_encoding("cl100k_base"), tiktoken.get_encoding("o200k_base")
COUNT = {"cl100k": lambda t: len(cl.encode_ordinary(t)), "o200k": lambda t: len(o2.encode_ordinary(t)),
         "qwen": lambda t: len(qwen.encode(t, add_special_tokens=False).ids)}
ASHE = str(repo / "target/release/ashe")
OPERATORS = set("=<>!&|+-*/%?.^~")
DECLARATION_WORDS = {"fn", "enum", "struct", "protocol", "typealias", "case", "const", "var"}
STARTS = set("Import ForeignBlock ForeignFunction ExportAttribute Function TypeAlias Protocol Requirement Enum "
             "EnumCase Struct Field Binding Assignment Return Throw If IfLet While DoWhile ForRange ForCollection "
             "Break Continue DoCatch TaskGroup Task Switch SwitchCase ExpressionStatement".split())


def render(words):
    """The words with only the spaces that keep them apart."""
    text, last = [], ""
    for word in filter(None, words):
        if last and ((last[-1].isalnum() or last[-1] == "_") and (word[0].isalnum() or word[0] == "_")
                     or last[-1] in OPERATORS and word[0] in OPERATORS):
            text.append(" ")
        text.append(word)
        last = word
    return "".join(text)


def load():
    files = sorted(subprocess.run(["git", "-C", str(repo), "ls-files", "*.ashe"],
                                  capture_output=True, text=True, check=True).stdout.split())
    dump = subprocess.run([str(dumper), *[str(repo / f) for f in files]],
                          capture_output=True, text=True, check=True).stdout
    parsed, rejected = [], 0
    for line in dump.splitlines():
        kind, *rest = line.split("\t")
        if kind == "F":
            parsed.append({"path": rest[0], "T": [], "C": [], "N": [], "I": []})
        elif kind == "S":
            rejected += 1
        else:
            parsed[-1][kind].append((int(rest[0]), int(rest[1]), *rest[2:]))
    return parsed, rejected


def bounds(parsed):
    totals = collections.defaultdict(collections.Counter)
    for f in parsed:
        source = Path(f["path"]).read_bytes()
        tokens = [(a, source[a:b].decode()) for a, b, _ in f["T"] if b > a]
        words = [w for _, w in tokens]
        names = {a: role for a, _, role in f["I"]}
        named = [a in names for a, _ in tokens]
        enums = {w for i, (a, w) in enumerate(tokens) if names.get(a) == "Declaration" and i and words[i - 1] == "enum"}
        types = [(a, b) for a, b, kind in f["N"] if kind == "Type"]
        labels = {i for i, (a, _) in enumerate(tokens) if names.get(a) == "Label" and words[i + 1:i + 2] == [":"]}
        qualifiers = {i for i in range(len(words) - 1) if words[i] in enums and words[i + 1] == "."}

        def without(drop):
            return ["" if drop(i, w) else w for i, w in enumerate(words)]

        def repeated(select):
            seen, result = set(), list(words)
            for i, (a, w) in enumerate(tokens):
                if named[i] and select(a):
                    if w in seen:
                        result[i] = "x"
                    seen.add(w)
            return result

        keyword = lambda i, w: w in DECLARATION_WORDS and not named[i]
        qualifier = lambda i, w: i in qualifiers or i - 1 in qualifiers
        structure = without(lambda i, w: w in ("{", "}", "(", ")", ",", ":") or keyword(i, w) or qualifier(i, w))
        repeats = repeated(lambda a: True)
        variants = {
            "minimal layout": words,
            "braces": without(lambda i, w: w in ("{", "}")),
            "closing braces": without(lambda i, w: w == "}"),
            "parentheses": without(lambda i, w: w in ("(", ")")),
            "commas": without(lambda i, w: w == ","),
            "colons": without(lambda i, w: w == ":"),
            "declaration keywords": without(keyword),
            "enum qualifiers": without(qualifier),
            "argument labels": without(lambda i, w: i in labels or i - 1 in labels),
            "repeated type names": repeated(lambda a: any(x <= a < y for x, y in types)),
            "repeated names": repeats,
            "every name one letter": ["x" if named[i] else w for i, w in enumerate(words)],
            "ceiling: structure": structure,
            "ceiling: structure and repeated names": [s and r for s, r in zip(structure, repeats)],
        }
        for tok, count in COUNT.items():
            for name, variant in variants.items():
                totals[name][tok] += count(render(variant))
            totals["current source"][tok] += count(source.decode())
            totals["string and number literals"][tok] += sum(count(w) for w in words if w[0] == '"' or w[0].isdigit())
            # A name table per file that a printer could write, its header included.
            uses = collections.Counter(w for i, w in enumerate(words) if named[i] and i not in labels)
            pool = [c for c in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ" if c not in set(words)]
            table = {}
            for word, n in uses.most_common():
                if len(table) < len(pool) and (n - 1) * (count(word) - 1) > 2:
                    table[word] = pool[len(table)]
            body = render([table.get(w, w) if named[i] and i not in labels else w for i, w in enumerate(words)])
            header = "".join(f"{alias}={word};" for word, alias in table.items())
            totals["realizable name table"][tok] += min(count(header + body), count(render(words)))
    base, current = totals["minimal layout"], totals["current source"]
    print("tokens, current source:", dict(current))
    print("tokens, minimal layout:", dict(base), {k: f"{1 - base[k] / current[k]:.1%}" for k in base})
    for name, value in totals.items():
        if name in ("current source", "minimal layout"):
            continue
        share = (lambda k: value[k] / base[k]) if name.startswith("string") else (lambda k: 1 - value[k] / base[k])
        print(f"{name:40}" + "  ".join(f"{share(k):6.1%}" for k in COUNT))


def printer(parsed):
    """Tokens, one break where a node starts and around braces, then `ashe fmt`."""
    def formatted(text, name):
        path = out / name
        path.write_text(text)
        done = subprocess.run([ASHE, "fmt", str(path)], capture_output=True)
        return path.read_text() if done.returncode == 0 else None

    def lines_of(text):
        return [l.rstrip() for l in re.sub(r"(?m)^\s*//.*\n", "", text).splitlines() if l.strip()]

    result = collections.Counter()
    for number, f in enumerate(parsed):
        source = Path(f["path"]).read_bytes()
        tokens = [(a, source[a:b].decode()) for a, b, _ in f["T"] if b > a]
        breaks = {a for a, _, kind in f["N"] if kind in STARTS}
        lines = [[]]
        for i, (a, word) in enumerate(tokens):
            previous = tokens[i - 1][1] if i else ""
            after_block = previous == "}" and word not in ("else", "catch", "while", ")", ",", ".")
            if i and (a in breaks or word == "}" or previous == "{" or after_block):
                lines.append([])
            lines[-1].append(word)
        printed = formatted("\n".join(map(render, lines)) + "\n", f"printed{number}.ashe")
        original = formatted(source.decode(), f"original{number}.ashe")
        if printed is None or original is None:
            result["refused by fmt"] += 1
            continue
        a, b = lines_of(original), lines_of(printed)
        result["files"] += 1
        result["identical"] += a == b
        result["original lines"] += len(a)
        result["lines recovered"] += sum(m.size for m in difflib.SequenceMatcher(a=a, b=b, autojunk=False).get_matching_blocks())
    print("printer:", dict(result))


def sketches():
    human = (repo / "benchmarks/ai-native/corpus/single/errors_throws_do_catch.ashe").read_text()
    for name, text in [("human", human), *json.loads((Path(__file__).parent / "sketches.json").read_text()).items()]:
        text = text.rstrip("\n")
        print(name, len(text.encode()), *(count(text) for count in COUNT.values()))


parsed, rejected = load()
out.mkdir(parents=True, exist_ok=True)
print("parsed", len(parsed), "rejected", rejected)
bounds(parsed)
printer(parsed)
sketches()
```

### `sketches.json`

```json
{
 "minimal": "enum ParseError{case empty case negative(Int)}fn parse(value:Int)throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative(value)}return value*2}fn main(){do{const doubled=try parse(4)print(doubled)print(try parse(-3))}catch error{print(\"error \\(error)\")}}",
 "G1": "E ParseError{empty negative(Int)}f parse(value:Int)!ParseError>Int{?value==0{^ParseError.empty}?value<0{^ParseError.negative(value)}<value*2}f main(){d{c d=$parse(4)print(d)print($parse(-3))}k error{print(\"error \\(error)\")}}",
 "A": "enum ParseError{empty negative(Int)}fn parse(value:Int)throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative(value)}return value*2}fn main{do{const doubled=try parse(4)print(doubled)print(try parse(-3))}catch error{print(\"error \\(error)\")}}",
 "B": "enum ParseError 2 empty 0 negative 1 Int\nfn parse 1 value Int throws ParseError Int 3\nif == value 0 1\nthrow . ParseError empty\nif < value 0 1\nthrow call . ParseError negative 1 value\nreturn * value 2\nfn main 0 1\ndo 3 error 1\nconst doubled try call parse 1 4\ncall print 1 doubled\ncall print 1 try call parse 1 - 3\ncall print 1 \"error \\(error)\"\n",
 "C": "enum ParseError{empty;negative Int}fn parse value:Int throws ParseError->Int{if value==0{throw ParseError.empty}if value<0{throw ParseError.negative value;}return value*2;}fn main{do{const doubled=try parse 4;print doubled;print(try parse -3);}catch error{print \"error \\(error)\";}}"
}
```
