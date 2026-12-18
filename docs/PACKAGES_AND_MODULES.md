# Packages, modules, dependencies, and CLI

This document records long-term package-system direction. It is not a feature checklist. The finite v0.5 scope and approved public contracts are in [`V0.5_ECOSYSTEM_DESIGN.md`](V0.5_ECOSYSTEM_DESIGN.md) and [`releases/v0.5.0-checklist.md`](releases/v0.5.0-checklist.md).

## Module system
Ashe has an incremental module system. The approved v0.5 subset maps one `.ashe` source file to each logical module under `Sources/`; exact resolution and visibility rules are in [`V0.5_ECOSYSTEM_DESIGN.md`](V0.5_ECOSYSTEM_DESIGN.md).

Examples:

```ashe
import Networking.Client
import Foundation
import Foundation.Collections
```

An umbrella import such as `import Foundation` may expose public APIs made available by that library. The compiler must analyze every required interface even if it can omit unused code at link time.

Import aliases are a future design goal, explicitly deferred from v0.5:

```ashe
import Rust.Tokio as Tokio
import Swift.Foundation as Foundation
import C.OpenSSL as Crypto
```

Foreign imports may require generated bindings/adapters and are not automatic merely because an import statement exists.

## Visibility
Default visibility is private. Intended modifiers:
- `private`
- `package`
- `public`

`package` allows access from modules in the same package without exposing the item externally.

## Package structure

The layout below is illustrative. v0.5 uses a deterministic one-source-file-per-module mapping; see the approved design for exact rules.
A package may contain multiple independent modules and submodules. Illustrative layout:

```text
Foundation/
├── Package.ashe
├── Sources/
│   ├── Collections/
│   ├── Networking/
│   └── Concurrency/
└── Tests/
```

## Manifest
`Package.ashe` uses a declarative subset of Ashe syntax. The v0.5 manifest supports local path dependencies only; the grammar and validation rules are in the approved design.

```ashe
package "MyProject" {
    version "1.0.0"

    dependencies {
        package "Shared" path "../Shared"
    }
}
```

Desired file names:
- `Package.ashe`
- `Package.lock`

The v0.5 version field is an opaque non-empty string; version ranges and dependency source checksums are deferred. Remote registry, C, Swift, and Rust package sources are future interoperability work, not supported by this manifest.

## CLI

The command list is a long-term target. v0.5 includes `init`, package-mode `build`/`run`, and `test`; remote dependency management and publishing commands are deferred.

The bundled v0.5 source library is imported through `Std.Math`, `Std.Text`, and `Std.Collections`. These files are embedded into the CLI at build time and compiled as ordinary modules. A package named `Std` takes ownership of that namespace and replaces the bundled sources for that build.
Desired command surface:

```bash
ashe init
ashe add tokio
ashe remove tokio
ashe update
ashe build
ashe test
ashe run
ashe publish
```

Do not implement a full package manager before the compiler can compile and test a small source program.
