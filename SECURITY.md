# Security Policy

## Supported Versions

Ashe is an experimental, pre-1.0 programming language. Formal versioned release lines with dedicated security backports do not exist yet.

| Version | Supported |
| --- | --- |
| `main` (development) | Yes (best effort) |
| Historical branches / snapshots | No |

Security fixes are applied on `main`. Once stable versioned releases begin, this table will be updated to reflect the supported release lines.

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues, pull requests, or discussions.**

Instead, report vulnerabilities privately using **GitHub Private Vulnerability Reporting** (Security Advisories):

- Submit a report at: [https://github.com/roncuevas/Ashe/security/advisories/new](https://github.com/roncuevas/Ashe/security/advisories/new)

### What to Include

To help reproduce and assess the issue quickly, please include:

- A clear description of the vulnerability and its potential impact
- Affected commit SHA, branch, or crate(s)
- Minimal reproduction steps or a proof-of-concept input (for example, an `.ashe` file, `Package.ashe`, or FFI snippet)
- Environment details (OS, architecture, Rust toolchain version, and Clang version)
- Any known workarounds or suggested fixes

## Scope

Security reports are welcome for:

- Memory safety bugs, undefined behavior, or soundness issues in the compiler, IR lowering, LLVM code generation, or C/Rust runtime boundary
- Crashes, panics, or denial-of-service inputs in the lexer, parser, semantic analyzer, formatter, or package/module loader (including issues found via fuzzing)
- Path traversal, symlink handling, or unsafe file/process operations in `ashe` CLI commands, package loading, or generated adapters
- Vulnerabilities in repository CI workflows or build scripts

### Known Pre-1.0 Context

Ashe is under active development and makes no production-security guarantees yet. In particular:

- Explicit `unsafe` foreign calls and raw FFI handle protocols rely on caller-enforced safety contracts.
- Ownership, borrowing, and concurrency features remain bounded by the scope documented in [`docs/STATUS.md`](docs/STATUS.md) and [`docs/MEMORY_MODEL.md`](docs/MEMORY_MODEL.md).
- Ordinary integer arithmetic and ordinary array subscripting are specified to trap safely on overflow or out-of-bounds access in Debug and Release; silent overflow or out-of-bounds access in safe code is considered a bug.

## Response and Disclosure Process

- Maintainers aim to acknowledge reports within a reasonable best-effort timeframe; because Ashe is currently an experimental project, there is no guaranteed SLA.
- Once confirmed, we will work on a fix privately where appropriate, add regression tests, and coordinate disclosure with the reporter.
- Ashe does not currently offer a paid bug bounty program.
