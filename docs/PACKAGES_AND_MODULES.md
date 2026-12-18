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
The manifest should be written in Ashe syntax rather than TOML, YAML, or JSON. v0.5 proposes local path dependencies only. The examples below show future registry and foreign-package aspirations and must not be treated as v0.5 syntax or supported behavior.

Illustrative example:

```ashe
package MyProject {
    version "1.0.0"

    dependencies {
        package "tokio" from Rust version "1.0"
        package "Foundation" from Swift
        package "openssl" from C version "3.0"
        package "http" version "2.0"
    }
}
```

Desired file names:
- `Package.ashe`
- `Package.lock`

Version declarations should support compatible/range-like declarations and exact versions:

```ashe
package "http" version "2.0"
package "http" version exact "2.0.5"
```

Exact compatibility/range semantics, registries, source resolution, checksums, and lockfile schema remain open.

## CLI

The command list is a long-term target. For v0.5, only `init`, package-mode `build`/`run`, and `test` are proposed; remote dependency management and publishing commands are deferred.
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
