# Interoperability and bindings

## Strategic priority
Ashe should eventually be able to serve as a shared logic layer for:
- iOS applications using Swift.
- Android applications using Kotlin.

Other desired interoperability targets include C, C++, and Rust, with room for additional language adapters over time.

## Architecture
LLVM is a code-generation backend; it does not automatically make an Ashe API callable from Swift or Kotlin. Interoperability needs:
1. A documented ABI.
2. Stable exported symbols and calling conventions.
3. Type representation and conversion rules.
4. Error mapping.
5. Memory ownership/lifetime rules at boundaries.
6. Async/callback adaptation.
7. Generated or hand-authored wrappers.
8. Platform packaging and build integration.

## iOS / Swift direction
Likely path:
- Compile Ashe library to native Apple target.
- Export a carefully defined ABI, often C-compatible for a stable boundary.
- Generate Swift wrappers.
- Package binaries and module metadata as an XCFramework.

## Android / Kotlin direction
Likely path:
- Compile Ashe library to Android native targets.
- Produce `.so` libraries.
- Provide JNI bridge and Kotlin wrappers.
- Later evaluate Kotlin Multiplatform integration.

## Export policy
The selected direction is hybrid:
- Public APIs that are representable by the foreign ABI should be eligible for automatic binding generation.
- Explicit annotations/configuration should allow renaming, excluding, or customizing exports.
- Do not promise every public Ashe API can be exported automatically. Complex generics, closures, actors, async APIs, and ownership-heavy types may need wrappers or restrictions.

Illustrative annotation syntax only:

```ashe
@Export
public fn login() throws User {
    // ...
}

@Export(
    swift: "authenticate",
    kotlin: "login"
)
public fn authenticateUser() throws User {
    // ...
}
```

This annotation grammar is not finalized.

Confirmed argument labels are source-level call conventions. Swift wrappers can preserve them directly. Kotlin wrappers may expose internal parameter names and translate calls to the positional native ABI; overloads that collide after JVM type erasure need distinct generated bridge names or a binding diagnostic. See [`ARGUMENT_LABELS.md`](ARGUMENT_LABELS.md).

## Incremental plan
- v0.1: no generated Swift/Kotlin bindings required.
- Later: define stable C ABI and primitive/string/record mapping.
- Later: Swift wrapper generation and XCFramework packaging.
- Later: JNI and Kotlin wrapper generation.
- Later: async, callbacks, generic APIs, and richer type mappings.
