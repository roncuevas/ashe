#!/usr/bin/env python3
"""Differential check of `lex` between two revisions of `ashe-lexer`.

Takes the sources of the crate at both revisions from git, builds one program
that lexes the same seeded inputs with each, and stops at the first difference
in tokens or errors. Only the summary is recorded: the inputs follow from the
seed, the count and the fragments below.

Usage:

    lex_equivalence.py OUTPUT --baseline REV --candidate REV --toolchain 1.100.1
"""
import argparse, io, json, os, pathlib, re, subprocess, tarfile, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
SEED = 0x123456789ABCDEF1
COUNT = 3_000_000

PROGRAM = r'''fn main() {
    const F: [&str; 40] = [
        " ", "\t", "\n", "\r", "\r\n", "//", "/", "\"", "\"\"\"", "'", "\\", "\\(", "(", ")", "{",
        "}", "[", "]", "<", ">", "=", "!", "&", "|", ".", "..<", "...", "-", "?", "a", "fn", "or",
        "1", "0.5", "é", "§", "\u{a0}", "\u{2028}", "\u{feff}", "😀",
    ];
    let mut arguments = std::env::args().skip(1);
    let mut state: u64 = arguments.next().expect("seed").parse().expect("a number");
    let count: u64 = arguments.next().expect("count").parse().expect("a number");
    let mut next = move |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % bound as u64) as usize
    };
    let (mut valid, mut invalid) = (0u64, 0u64);
    for _ in 0..count {
        let source: String = (0..next(32)).map(|_| F[next(F.len())]).collect();
        let new = candidate_lexer::lex(&source);
        let old = baseline_lexer::lex(&source);
        assert_eq!(format!("{new:?}"), format!("{old:?}"), "{source:?}");
        if new.is_ok() { valid += 1 } else { invalid += 1 }
    }
    println!("identical: {valid} valid, {invalid} invalid");
}
'''


def output(*command):
    return subprocess.run(
        command, cwd=ROOT, check=True, capture_output=True, text=True
    ).stdout.strip()


def summary(text, count):
    """The two totals of the program's only line, which must add up to `count`."""
    match = re.fullmatch(r"identical: (\d+) valid, (\d+) invalid\n", text)
    if not match or sum(map(int, match.groups())) != count:
        raise RuntimeError(f"unexpected output for {count} inputs: {text!r}")
    return {"valid": int(match[1]), "invalid": int(match[2])}


def write_crate(directory, name, revision):
    sources = subprocess.run(
        ["git", "archive", revision, "crates/ashe-lexer/src"],
        cwd=ROOT, check=True, capture_output=True,
    ).stdout
    with tarfile.open(fileobj=io.BytesIO(sources)) as archive:
        archive.extractall(directory / name, filter="data")
    (directory / name / "Cargo.toml").write_text(
        f'[package]\nname = "{name}"\nversion = "0.0.0"\nedition = "2024"\n'
        '[lib]\npath = "crates/ashe-lexer/src/lib.rs"\n'
    )


def compare(baseline, candidate, toolchain, seed, count):
    revisions = {
        side: output("git", "rev-parse", "--verify", f"{name}^{{commit}}")
        for side, name in (("baseline", baseline), ("candidate", candidate))
    }
    with tempfile.TemporaryDirectory() as temporary:
        directory = pathlib.Path(temporary)
        for side, revision in revisions.items():
            write_crate(directory, f"{side}-lexer", revision)
        (directory / "src").mkdir()
        (directory / "src/main.rs").write_text(PROGRAM)
        (directory / "Cargo.toml").write_text(
            '[package]\nname = "lex-equivalence"\nversion = "0.0.0"\nedition = "2024"\n'
            '[workspace]\nmembers = ["baseline-lexer", "candidate-lexer"]\n'
            '[dependencies]\nbaseline-lexer = { path = "baseline-lexer" }\n'
            'candidate-lexer = { path = "candidate-lexer" }\n'
        )
        run = subprocess.run(
            ["cargo", f"+{toolchain}", "run", "--quiet", "--release", "--offline",
             "--", str(seed), str(count)],
            cwd=directory, check=True, capture_output=True, text=True,
            env={**os.environ, "CARGO_TARGET_DIR": str(directory / "target")},
        )
    if run.stderr:
        raise RuntimeError(f"diagnostics from the comparison: {run.stderr}")
    return {
        "revisions": revisions,
        "rustc": output("rustc", f"+{toolchain}", "-vV"),
        "seed": seed,
        "count": count,
        "identical": summary(run.stdout, count),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output")
    parser.add_argument("--baseline", required=True)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--toolchain", required=True)
    parser.add_argument("--seed", type=int, default=SEED)
    parser.add_argument("--count", type=int, default=COUNT)
    arguments = parser.parse_args()
    report = compare(
        arguments.baseline, arguments.candidate, arguments.toolchain,
        arguments.seed, arguments.count,
    )
    pathlib.Path(arguments.output).write_text(json.dumps(report, indent=2) + "\n")
    print(report["identical"])


if __name__ == "__main__":
    main()
