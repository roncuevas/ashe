"""Tokenizers, and the encoding of one Ashe source in each form.

The compact forms are written from the token stream of the repository's lexer and
node index (`dump/`). No decoder exists, so nothing checks that they read back."""

import bisect
import collections
import functools
import hashlib
import json
import os
import subprocess
from pathlib import Path

import tiktoken
from tokenizers import Tokenizer

REPO = Path(__file__).resolve().parents[3]
LOCK = json.loads((REPO / "benchmarks/tokenizer-lock.json").read_text())["huggingface"]
QWEN = Path(os.environ.get("QWEN_TOKENIZER", Path.home() / ".cache/ashe/tokenizers/huggingface"
            / LOCK["model"].replace("/", "--") / LOCK["revision"] / "tokenizer.json"))


def tokenizers():
    assert hashlib.sha256(QWEN.read_bytes()).hexdigest() == LOCK["tokenizer_sha256"]
    qwen = Tokenizer.from_file(str(QWEN))
    cl, o2 = tiktoken.get_encoding("cl100k_base"), tiktoken.get_encoding("o200k_base")
    return {
        "cl100k": lambda t: len(cl.encode_ordinary(t)),
        "o200k": lambda t: len(o2.encode_ordinary(t)),
        "qwen": lambda t: len(qwen.encode(t, add_special_tokens=False).ids),
    }


def corpus():
    """The `.ashe` files of the measured commit, checked against `corpus.sha256`."""
    files = []
    for line in (Path(__file__).resolve().parent / "corpus.sha256").read_text().splitlines():
        digest, path = line.split("  ", 1)
        assert hashlib.sha256((REPO / path).read_bytes()).hexdigest() == digest, f"corpus file changed: {path}"
        files.append(path)
    return files


G1 = {"Fn": "f", "Enum": "E", "Throws": "!", "Arrow": ">", "If": "?", "Throw": "^",
      "Return": "<", "Do": "d", "Const": "c", "Try": "$", "Catch": "k"}
TOP = {"Function", "Enum", "Struct", "Protocol", "TypeAlias", "ForeignBlock"}
UNITS = set("""Import ForeignBlock ForeignFunction Function TypeAlias Protocol Requirement Enum EnumCase
Struct Field Binding Assignment Return Throw If IfLet While DoWhile ForRange ForCollection Break Continue
DoCatch TaskGroup Task Switch SwitchCase ExpressionStatement""".split())
OPERATORS = set("=<>!&|+-*/%?.^~")
LETTERS = "abeghijlmnopqrstuvwxyzABCDFGHIJKLMNOPQRSTUVWXYZ"
FORM_NAMES = ["human", "minimal", "g1", "g1-complete", "g1.1-a", "g1c+alias-bound", "g1c+alias-rule"]


def render(words):
    out, last = [], ""
    for w in words:
        if not w:
            continue
        if last and ((last[-1].isalnum() or last[-1] == "_") and (w[0].isalnum() or w[0] == "_")
                     or last[-1] in OPERATORS and w[0] in OPERATORS):
            out.append(" ")
        out.append(w)
        last = w
    return "".join(out)


def dump(paths, binary):
    out = subprocess.run([str(binary), *map(str, paths)], capture_output=True, text=True, check=True).stdout
    parsed, current = {}, None
    for line in out.splitlines():
        kind, *rest = line.split("\t")
        if kind == "F":
            current = parsed[rest[0]] = {"T": [], "N": [], "I": []}
        elif kind == "S":
            current = None
        elif current is not None and kind in ("T", "N", "I"):
            current[kind].append((int(rest[0]), int(rest[1]), *rest[2:]))
    return parsed


class Source:
    """One parsed source. Offsets are bytes; the simulation's sources are ASCII."""

    def __init__(self, text, parsed, count_for_bound):
        self.text = text
        self.bytes = text.encode()
        self.tokens = [(a, b, k) for a, b, k in parsed["T"] if b > a]
        self.words = [self.bytes[a:b].decode() for a, b, _ in self.tokens]
        self.nodes = parsed["N"]
        self.roles = {a: r for a, _, r in parsed["I"]}
        self.units = sorted(((a, b, k) for a, b, k in self.nodes if k in UNITS), key=lambda n: (n[0], -n[1]))
        tops = [(a, b, k) for a, b, k in self.nodes if k in TOP]
        self.tops = [t for t in tops if not any(o != t and o[0] <= t[0] and t[1] <= o[1] for o in tops)]
        self.count_for_bound = count_for_bound
        self._forms, self._offsets, self._whole = {}, {}, {}

    def pieces(self, form):
        """`(word, byte offset of the token it came from)` for a compact form."""
        if form not in self._forms:
            self._forms[form] = self._encode(form)
        return self._forms[form]

    def _encode(self, form):
        minimal = [(w, a) for w, (a, _, _) in zip(self.words, self.tokens)]
        if form == "minimal":
            return minimal
        if form == "g1.1-a":
            return self._g11a()
        g1c = self._g1_complete()
        if form == "g1-complete":
            return g1c
        if form == "g1":
            return [p for p in g1c if p[0] not in (";", "`")]
        return self._aliased(g1c, form.endswith("bound"))

    @functools.cached_property
    def _enums(self):
        return [(x, y) for x, y, k in self.nodes if k == "Enum"]

    def _enum_case(self, at, kind):
        return kind == "Case" and any(x <= at < y for x, y in self._enums)

    def within(self, form, a, b):
        """Indexes of the pieces that come from the byte range."""
        if form not in self._offsets:
            self._offsets[form] = [at for _, at in self.pieces(form)]
        offsets = self._offsets[form]
        return bisect.bisect_left(offsets, a), bisect.bisect_left(offsets, b)

    def _g11a(self):
        kinds = [k for *_, k in self.tokens]

        def empty(j):
            return 2 <= j < len(kinds) - 1 and kinds[j] == "LeftParen" and kinds[j + 1] == "RightParen" and kinds[j - 2] == "Fn"

        return [(w, a) for i, (w, (a, _, k)) in enumerate(zip(self.words, self.tokens))
                if not (self._enum_case(a, k) or empty(i) or empty(i - 1))]

    def _g1_complete(self):
        """The five repairs of G1-complete: AI-5.2c design, section 3.2."""
        kinds = [k for *_, k in self.tokens]
        enums = [(x, y) for x, y, k in self.nodes if k == "Enum"]
        stmt = {x for x, _, k in self.nodes if k in ("Return", "Throw", "If", "IfLet", "Assignment", "ExpressionStatement")}
        bare = {x for x, y, k in self.nodes if k == "Return" and self.bytes[x:y] == b"return"}
        stack, unsafe_close, label_colon, pending = [], set(), set(), False
        for i, k in enumerate(kinds):
            at = self.tokens[i][0]
            if k == "LeftBrace":
                stack.append(i > 0 and kinds[i - 1] == "Unsafe")
            elif k == "RightBrace" and stack.pop():
                unsafe_close.add(at)
            elif (k == "Case" or self.words[i] == "default" and self.words[i + 1:i + 2] == [":"]) \
                    and not any(x <= at < y for x, y in enums):
                pending = True
            elif k == "Colon" and pending:
                label_colon.add(at)
                pending = False
        out, after_bare = [], False
        for i, (at, _, k) in enumerate(self.tokens):
            word = self.words[i]
            if after_bare and k not in ("RightBrace", "Case") and word != "default":
                out.append((";", at))
            elif k in ("If", "Throw", "Return") and at in stmt:
                prev, p = out[-1] if out else ("{", -1)
                if not (prev in ("{", ";") or prev == "}" and p not in unsafe_close or p in label_colon):
                    out.append((";", at))
            after_bare = at in bare
            if k == "Identifier" and word in ("c", "d") and at in stmt:
                out.append(("`", at))
            if not (k == "Case" and any(x <= at < y for x, y in enums)):
                out.append((G1.get(k, word), at))
        return out

    def _aliased(self, pieces, bound):
        """One table per top-level declaration. `bound` chooses aliases with a
        tokenizer in hand; otherwise: 8 or more characters, used 3 or more times."""
        out, done, heads = [], 0, 0
        for x, y, _ in sorted(self.tops):
            # Imports and modifiers stand between declarations.
            out += [p for p in pieces if done <= p[1] < x]
            done = y
            part = [p for p in pieces if x <= p[1] < y]
            if not part:
                continue
            named = [self.roles.get(a) not in (None, "Label") and w.isidentifier() for w, a in part]
            uses = collections.Counter(w for (w, _), n in zip(part, named) if n)
            used, table = {w for w, _ in part}, {}
            for word, n in uses.most_common():
                free = next((c for c in LETTERS if c not in used and c not in table.values()), None)
                if free is None:
                    break
                if bound:
                    cost = self.count_for_bound
                    keep = n * (cost(word) - cost(free)) - cost(word) - 1 > 0
                else:
                    keep = len(word) >= 8 and n >= 3
                if keep:
                    table[word] = free
            body = [(table.get(w, w) if n else w, a) for (w, a), n in zip(part, named)]
            if table:
                head = ("#[" + " ".join(f"{v}={k}" for k, v in table.items()) + "]", x)
                if bound and self.count_for_bound(render([head[0]] + [w for w, _ in body])) >= \
                        self.count_for_bound(render([w for w, _ in part])):
                    body = part
                else:
                    body = [head] + body
                    heads += 1
            out += body
        out += [p for p in pieces if p[1] >= done]
        assert len(out) - heads == len(pieces), "the aliased form lost or repeated a token"
        return out

    def whole(self, form):
        if form == "human":
            return self.text
        if form not in self._whole:
            self._whole[form] = render([w for w, _ in self.pieces(form)])
        return self._whole[form]

    def fragment(self, form, a, b):
        if form == "human":
            return self.bytes[a:b].decode()
        i, j = self.within(form, a, b)
        return render([w for w, _ in self.pieces(form)[i:j]])

    def with_ids(self, form, a=0, b=None):
        """The handle view of a range: `human` with a margin, `minimal` inline."""
        b = len(self.bytes) if b is None else b
        starts = collections.defaultdict(list)
        for n, (x, _, _) in enumerate(self.units, 1):
            starts[x].append(f"#{n}")
        if form == "minimal":
            words = []
            for w, at in self.pieces("minimal"):
                if a <= at < b:
                    words += starts.get(at, []) + [w]
            return render(words)
        lines, offset, out = self.text.splitlines(keepends=True), 0, []
        for line in lines:
            end = offset + len(line)
            if offset < b and end > a:
                ids = [i for x, v in starts.items() if offset <= x < end for i in v]
                out.append((" ".join(ids) + " " if ids else "") + line)
            offset = end
        return "".join(out)

    def outline(self, form, ids=False):
        """The first line of each top-level declaration; types whole."""
        out = []
        number = {(x, y): n for n, (x, y, _) in enumerate(self.units, 1)}
        for x, y, k in self.tops:
            end = y if k in ("Struct", "Enum") else self.bytes.index(b"{", x) if b"{" in self.bytes[x:y] else y
            text = self.fragment(form, x, end).rstrip()
            out.append((f"#{number[(x, y)]} " if ids else "") + text)
        return "\n".join(out) + "\n"

    def unit_id(self, a, b):
        return next(n for n, (x, y, _) in enumerate(self.units, 1) if (x, y) == (a, b))
