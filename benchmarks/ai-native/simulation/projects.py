"""Deterministic synthetic Ashe programs, one file each, that pass `ashe check`."""

ADJECTIVES = "Daily Local Remote Cached Pending Closed Primary Backup Shared Draft Active Final".split()
NOUNS = "Invoice Sensor Route Ledger Session Shipment Order Report Batch Channel".split()
FIELDS = [("amount", "retries"), ("reading", "offset"), ("distance", "stops"), ("balance", "entries"),
          ("duration", "requests"), ("weight", "parcels")]

# blocks per project size
SIZES = {"S": 1, "M": 6, "L": 30, "XL": 96}


def name(i):
    return ADJECTIVES[i % len(ADJECTIVES)] + NOUNS[(i + i // len(ADJECTIVES)) % len(NOUNS)]


def block(i):
    n, (a, b) = name(i), FIELDS[i % len(FIELDS)]
    return f"""enum {n}Error {{
    case missingValue
    case invalidValue(Int)
}}

struct {n} {{
    {a}: Int,
    {b}: Int,
}}

fn check{n}(candidate: Int) throws {n}Error -> Int {{
    if candidate < 0 {{
        throw {n}Error.invalidValue(candidate)
    }}
    return bounded(candidate * 2, 500)
}}

fn total{n}(record: borrow {n}, limit: Int) -> Int {{
    var runningTotal = record.{a}
    for index in 0..<limit {{
        runningTotal = runningTotal + record.{b} + index
        if runningTotal > 100 {{
            break
        }}
    }}
    return bounded(runningTotal, 1000)
}}

fn describe{n}(failure: {n}Error) -> Int {{
    switch failure {{
    case .missingValue:
        return 0
    case .invalidValue(detail):
        return detail
    }}
}}

fn unused{n}(seed: Int) -> Int {{
    var remaining = seed
    while remaining > 10 {{
        remaining = remaining - 3
    }}
    return remaining
}}

async fn double{n}(value: own Int) -> Int = value * 2

fn report{n}(count: Int) {{
    const record = {n}({a}: count, {b}: 2)
    const result = total{n}(record, 3)
    print(result)
    do {{
        const checked = try check{n}(result)
        print(checked)
    }} catch failure {{
        print("{n} failed \\(failure)")
    }}
}}

async fn gather{n}(count: own Int) -> Int {{
    const doubled = await double{n}(count)
    return doubled
}}
"""


def generate(blocks):
    head = """fn bounded(value: Int, ceiling: Int) -> Int {
    if value > ceiling {
        return ceiling
    }
    return value
}
"""
    calls = "".join(f"    report{name(i)}({i})\n" for i in range(blocks))
    calls += "    taskgroup {\n" + "".join(f"        async const task{name(i)} = gather{name(i)}({i})\n        print(await task{name(i)})\n" for i in range(blocks)) + "    }\n"
    return "\n".join([head] + [block(i) for i in range(blocks)] + [f"fn main() {{\n{calls}}}\n"])
