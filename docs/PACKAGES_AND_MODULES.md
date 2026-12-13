# Packages, modules, dependencies, and CLI

## Module system
Ashe will have its own module system.

Examples:

```ashe
import Networking.Client
import Foundation
import Foundation.Collections
```

An umbrella import such as `import Foundation` should expose public APIs made available by that library. The compiler should analyze interfaces and link only what is required where possible; do not imply that it can skip all module analysis.

Aliases are desired:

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
The manifest should be written in Ashe syntax rather than TOML, YAML, or JSON.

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
