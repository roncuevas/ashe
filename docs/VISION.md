# Ashe vision

## What Ashe is
Ashe is an experimental statically typed compiled general-purpose programming language. Its intended character is:
- Readable like Swift.
- Safe like Rust in ownership and borrowing.
- Fast through native compilation and LLVM optimization.
- Practical for application development, systems programming, backend services, CLI tools, and shared mobile logic.

## Primary strategic objectives
1. Native compilation and predictable performance.
2. Memory safety without a tracing garbage collector.
3. A readable language with explicit semantics.
4. Cross-platform compiler development.
5. Future native interoperability with Swift and Kotlin.

## Design principles
- Prefer clear syntax over symbolic cleverness.
- Make safe behavior the default.
- Make ownership transfer explicit.
- Prefer borrowing for ordinary function inputs.
- Prefer composition over class inheritance.
- Keep abstraction costs understandable.
- Make the frontend independent of LLVM.
- Keep platform-specific code at well-defined boundaries.
- Deliver features in small, verifiable increments.

## Long-term mobile interoperability
The long-term goal is to allow an Ashe library to expose selected APIs to:
- Swift on iOS, likely through a native library, stable C-compatible ABI where appropriate, Swift wrappers, and XCFramework packaging.
- Kotlin on Android, likely through native `.so` libraries, JNI, and Kotlin wrappers.

This is a strategic goal, not a v0.1 deliverable.

## Non-goals for the first milestone
- Implementing every advanced language feature.
- Completing Swift/Kotlin binding generation.
- Building a full standard library.
- Supporting every target architecture immediately.
- Defining all concurrency and memory-management edge cases before the lexer exists.
