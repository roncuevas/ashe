"""Self-check of the simulated edits: every request really produces the target.
`python check.py WORK_DIR`, after `run.py` (same environment)."""

import collections
import sys

from run import *  # noqa: F403 - the same sources, forms and edits

bad, done = collections.Counter(), collections.Counter()
for size, blocks in projects.SIZES.items():
    text = (WORK / size / PATH).read_text()
    base = load({size: text})[size]
    sets = edit_sets(base, blocks)
    applied = {name: edits.apply(text, ops) for name, ops in sets.items()}
    news = load({f"{size}-{name}": new for name, (new, _) in applied.items()})
    for name, ops in sets.items():
        new = news[f"{size}-{name}"]
        for form in FORM_NAMES:
            current = old = base.whole(form)
            for search, replacement in edits.hunks(base, new, applied[name][1], form):
                done["blocks"] += 1
                if form == "human":
                    search, replacement = search.rstrip("\n"), replacement.rstrip("\n")
                if current.count(search) != 1:
                    bad[(size, name, form, "not unique")] += 1
                current = current.replace(search, replacement, 1)
            done["requests"] += 1
            if current.split() != new.whole(form).split():
                bad[(size, name, form, "exact" if current.replace(" ", "") == new.whole(form).replace(" ", "") else "differs")] += 1
print(dict(done), "failures", sum(bad.values()))
for key, n in list(bad.items())[:30]:
    print(key, n)
