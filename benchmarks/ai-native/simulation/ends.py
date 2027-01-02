"""Token cost of explicit statement ends and named declaration closers on the corpus."""
import re, sys
from pathlib import Path
import reps
dump = Path(sys.argv[1])
files = reps.corpus()
parsed = reps.dump([reps.REPO / f for f in files], dump)
count = reps.tokenizers()
SIMPLE = {"Binding", "Assignment", "Return", "Throw", "Break", "Continue", "ExpressionStatement"}
totals = {}
used = 0
for path, data in parsed.items():
    text = Path(path).read_text()
    if not text.isascii():
        continue
    used += 1
    src = reps.Source(text, data, count['cl100k'])
    for form in ('minimal', 'g1-complete'):
        pieces = [p for p in src.pieces(form)]
        plain = [w for w, _ in pieces]
        ends = {b for a, b, k in src.units if k in SIMPLE}
        names = {}
        for a, b, k in src.tops:
            m = re.search(r'\b(?:fn|struct|enum|protocol|typealias)\s+(\w+)', src.bytes[a:b].decode())
            names[b] = m.group(1) if m else ''
        tok_end = {a: b for a, b, _ in src.tokens}
        out = []
        for i, (w, at) in enumerate(pieces):
            if w == ';':
                continue
            out.append(w)
            end = tok_end.get(at)
            nxt = pieces[i + 1][1] if i + 1 < len(pieces) else None
            if nxt != at and end in ends:
                out.append(';')
        named = []
        for i, (w, at) in enumerate(pieces):
            named.append(w)
            end = tok_end.get(at)
            nxt = pieces[i + 1][1] if i + 1 < len(pieces) else None
            if nxt != at and end in names and w == '}':
                named.append(names[end])
        for label, words in (('plain', plain), ('ends', out), ('closers', named)):
            for tok, f in count.items():
                key = (form, label, tok)
                totals[key] = totals.get(key, 0) + f(reps.render(words))
print('files', used, 'of', len(files))
for form in ('minimal', 'g1-complete'):
    for label in ('ends', 'closers'):
        print(form, label, ' '.join(f"{t} {100 * (totals[form, label, t] / totals[form, 'plain', t] - 1):+.1f}%" for t in count))
