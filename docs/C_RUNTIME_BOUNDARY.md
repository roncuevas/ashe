# Generated C runtime boundary

This is an implementation boundary between generated LLVM IR and the host C runtime. It is not an exported Ashe ABI. The current supported hosts are 64-bit macOS ARM64 and Fedora/Linux ARM64 or x86_64; pointer and `size_t` values therefore use LLVM `ptr` and `i64`, while C `int` uses `i32`. Calls use the platform's default C calling convention.

## Calls and ownership

| C function | Generated use | Ownership and checks |
| --- | --- | --- |
| `malloc`, `free` | Array buffers, string data/descriptors, temporary formatting | Null allocation aborts. Array element layouts are computed for the supported 64-bit ABIs and rejected above `i64::MAX` before literal, append-growth, or copy-on-write allocation code is emitted; payload multiplication and header addition are then checked at runtime. Ashe tracks owned allocation base pointers and removes them before explicit frees; process cleanup releases any remaining tracked blocks. |
| `memcpy` | Copy NUL-terminated C text returned by `asprintf` | Copies `strlen(data) + 1` bytes into Ashe-owned storage. |
| `strlen` | Measure NUL-terminated C text before copying | Used only for C-produced strings; Ashe `String` values use explicit byte lengths and preserve embedded NUL. |
| `memcmp` | Compare common byte prefixes of Ashe strings | Lengths are explicit; it does not read beyond the shorter prefix. |
| `fwrite`, `putchar`, `printf`, `fflush`, `ferror` | Write strings, characters, integers, and floats; check stdout at program exit | String data is length-delimited. Variadic arguments use `i64` for `%lld` and `double` for `%.15g`. The generated entry point flushes and checks stdout after `ashe_main`; a write or flush error produces process status 1. This policy is provisional and does not produce a typed I/O error or diagnostic. |
| `asprintf` | Format integer and floating-point values as temporary C strings | Negative return aborts. Its allocated buffer is copied into an Ashe descriptor, then freed by the caller. |
| `open_memstream`, `fclose` | Build interpolated and formatted `String` values | Open/close failure aborts. Closing finalizes its buffer; ownership then transfers to the Ashe string descriptor. |
| `abort` | Fail fast on allocation failure, invalid refcounts, and formatting-stream failure | These conditions are not recoverable Ashe errors in the current runtime. |

The generated string descriptor is `{ i64 byte_length, ptr data, i64 reference_count }`. Static literals have reference count `-1`; dynamic descriptors start at `1`. Dynamic data and descriptors are tracked independently and freed when the count reaches zero. Array storage has a 16-byte header containing an `i64` reference count and capacity, followed by elements. Retain aborts on a nonpositive dynamic count and at `i64::MAX` before incrementing, so the signed count cannot wrap; release aborts on an invalid count. Array refcounts are non-atomic because cross-thread sharing is not supported.

LLVM signed overflow intrinsics feed explicit trap branches for ordinary integer arithmetic; they are compiler intrinsics, not C calls. No Rust `unsafe`, `extern "C"`, or linker declarations are involved. This runtime contract does not promise a stable object layout or calling convention for foreign callers.

## Verification and limits

The emitted code is compiled and run through Clang on macOS ARM64, Fedora 44 aarch64, and Fedora 44 x86_64 under Docker emulation. A Clang AddressSanitizer/UndefinedBehaviorSanitizer integration test covers representative generated heap paths and asserts that the allocation registry is empty before process cleanup. Its checked-access case evaluates `makeTexts().checkedAt(try failIndex())`, exercising `Result<String, BoundsError>` drop glue and cleanup of an owned array temporary when index evaluation propagates an error. This case caught and fixed duplicate LLVM SSA names across enum drop-glue case blocks by including the case index in each payload name; it passes on macOS ARM64 and both Fedora 44 Docker architectures. Codegen regression tests verify rejection of oversized array element layouts and that both emitted retain routines guard `i64::MAX`; a runtime integration probe compiles the generated module, sets each counter to `i64::MAX`, and verifies that both retain routines terminate through the abort/trap path. An integration test closes the stdout reader and verifies a nonzero program status after writes fail. These checks cover selected executions, not every possible ownership path. Linux-only hosted CI run 49594865626 passed the Fedora 44 validation script on commit ab73a45; it does not replace native Fedora hardware validation.
