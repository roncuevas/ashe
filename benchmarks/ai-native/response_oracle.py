"""What each query response must be, derived only from the base binary's JSON.

An independent implementation of the three formats and of the response budget
(`docs/AI_NATIVE_AI5_1_DESIGN.md`, sections 3 and 4). `verify` compares a
response of the candidate byte for byte with it, so a response that is fast
because it is wrong does not pass.
"""

from __future__ import annotations

import json
import unicodedata

UNIT = "utf8ResponseBytes"
ARRAYS = {"symbols": "symbols", "context": "items"}


def _control(text: str) -> bool:
    return any(unicodedata.category(c) == "Cc" for c in text)


def _quoted(text: str) -> str:
    return json.dumps(text, ensure_ascii=False)


def _tail(value) -> str:
    if value is None:
        return "-"
    if value in ("", "-") or value.startswith('"') or _control(value):
        return _quoted(value)
    return value


def _word(value) -> str:
    if value is None:
        return "-"
    if _tail(value) != value or any(c.isspace() or c in '"\\' for c in value):
        return _quoted(value)
    return value


def _flag(value: bool) -> str:
    return "true" if value else "false"


def _span(span: dict) -> str:
    return f"{span['start']} {span['end']}"


def _spot(entry: dict) -> str:
    return f"{_span(entry['range'])} {entry['location']['line']} {entry['location']['column']}"


def _files(document: dict, places: list[dict]) -> tuple[list[str], dict[str, str]]:
    known = {entry["file"]: entry["sha256"] for entry in document.get("files", [])}
    for place in places:
        known.setdefault(place["file"], None)
    lines = [f"F{i} {_word(digest)} {_tail(path)}" for i, (path, digest) in enumerate(known.items())]
    return lines, {path: f"F{i}" for i, path in enumerate(known)}


def text(document: dict) -> str:
    command = document["command"]
    out = [f"ashe-text 1 {command} {document['schemaVersion']}"]
    if "responseBudget" in document:
        budget = document["responseBudget"]
        out.append(f"response {budget['unit']} {budget['limit']} "
                   f"{_flag(document['truncated'])} {document['omittedCount']}")
    blocks = "".join(line + "\n" for line in out)
    lines: list[str] = []
    if command == "symbols":
        group = None
        for record in document["symbols"]:
            here = (record["package"], record["module"], record["file"])
            if here != group:
                group = here
                lines.append(f"@ {_word(here[0])} {_word(here[1])} {_tail(here[2])}")
            foreign = (f"{_word(record['abi'])} {_word(record['library'])} "
                       if record["kind"] == "foreign_function" else "")
            lines.append(f"{record['kind']} {_word(record['name'])} {_word(record['visibility'])} "
                         f"{foreign}{_spot(record)} {_tail(record['signature'])}")
    elif command == "context":
        budget = document["budget"]
        lines.append(f"target {_tail(document['target'])}")
        lines.append(f"budget {budget['unit']} {budget['limit']} {budget['used']} {_flag(document['truncated'])}")
        table, number = _files(document, document["items"])
        lines += table
        for item in document["items"]:
            uses = ",".join(f"{u['start']}-{u['end']}" for u in item["uses"]) or "-"
            lines.append(f"item {item['tier']} {item['form']} {number[item['file']]} {_span(item['range'])} "
                         f"{item['origin']} {_word(item['visibility'])} {uses} "
                         f"{len(item['text'].encode())} {_tail(item['id'])}")
            lines.append(item["text"])
        lines += [f"omitted {o['tier']} {o['bytes']} {_tail(o['id'])}" for o in document["omitted"]]
    elif command == "references":
        related = document.get("relatedTo")
        table, number = _files(document, [document["target"], *(related or []), *document["references"]])
        place = lambda p: f"{p['origin']} {number[p['file']]} {_spot(p)}"
        declaration = lambda label, e: f"{label} {e['kind']} {_word(e['name'])} {place(e)} {_tail(e['id'])}"
        lines += table
        lines.append(declaration("target", document["target"]))
        if related is not None:
            lines.append(f"relatedTo {len(related)}")
            lines += [declaration(e["relation"], e) for e in related]
        lines += [f"use {place(p)}" for p in document["references"]]
    elif command == "types":
        lines.append(f"total {document['total']} {_flag(document['truncated'])}")
        lines += _files(document, [])[0]
        for entry in document["types"]:
            symbols = "".join(f"{_word(s)} " for s in entry["symbols"])
            lines.append(f"{_spot(entry)} {len(entry['symbols'])} {symbols}{_tail(entry['type'])}")
    else:
        raise ValueError(command)
    return blocks + "".join(line + "\n" for line in lines)


def render(fmt: str, document: dict) -> bytes:
    """The exact stdout of `document` in `fmt`."""
    if fmt == "text":
        return text(document).encode()
    layout = {"indent": 2} if fmt == "json" else {"separators": (",", ":")}
    return (json.dumps(document, sort_keys=True, ensure_ascii=False, **layout) + "\n").encode()


def budgeted(full: dict, limit: int, count: int, listed: int = 0) -> dict:
    """The document with the first `count` records and `listed` omitted ids."""
    if full["command"] == "symbols":
        omitted = len(full["symbols"]) - count
        return {**full, "symbols": full["symbols"][:count], "truncated": omitted > 0,
                "omittedCount": omitted, "responseBudget": {"unit": UNIT, "limit": limit}}
    items = full["items"][:count]
    dropped = [{"id": i["id"], "tier": i["tier"], "bytes": len(i["text"].encode())}
               for i in full["items"][count:]] + full["omitted"]
    return {**full, "items": items, "omitted": dropped[:listed], "truncated": bool(dropped),
            "omittedCount": len(dropped), "responseBudget": {"unit": UNIT, "limit": limit},
            "budget": {**full["budget"], "used": sum(len(i["text"].encode()) for i in items)},
            "files": [f for f in full["files"] if any(i["file"] == f["file"] for i in items)]}


def verify(fmt: str, full: dict, output: bytes, limit: int | None = None) -> None:
    """`output` must be the whole document, or under `limit` the largest one that fits."""
    if limit is None:
        if output != render(fmt, full):
            raise AssertionError(f"{full['command']} {fmt}: not the base document")
        return
    command = full["command"]
    records = full[ARRAYS[command]]
    omitted_total = lambda n: len(records) - n + len(full.get("omitted", []))
    # The size grows with the records, so the largest that fits is found by halves.
    largest = lambda high, size: _largest(high, limit, size)
    count = largest(len(records), lambda n: len(render(fmt, budgeted(full, limit, n))))
    listed = 0
    if command == "context":
        listed = largest(omitted_total(count), lambda m: len(render(fmt, budgeted(full, limit, count, m))))
    if output != render(fmt, budgeted(full, limit, count, listed)) or len(output) > limit:
        raise AssertionError(f"{command} {fmt}: not the largest response within {limit} bytes")


def _largest(high: int, limit: int, size) -> int:
    low, beyond = 0, high + 1
    while beyond - low > 1:
        middle = (low + beyond) // 2
        if size(middle) <= limit:
            low = middle
        else:
            beyond = middle
    return low
