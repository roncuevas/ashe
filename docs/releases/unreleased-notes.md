# Unreleased changes

Notes for the next release. They are not a release, a tag, or a validation record.

## Changed: unary `-` and `+` bind tighter than `*`, `/`, and `%`

`-a * b` now means `(-a) * b`, as in Swift and Rust. There is no compatibility mode or flag.

- Results change when a sign follows `*`, `/`, or `%` and another of them comes after it: `12 / -2 * 3` is now `-18`, not `-2`; `12 / -5 % 3` is `-2`, not `-6`; `7 % -5 * 3` is `6`, not `7`; `7 * -5 % 3` is `-2`, not `-14`. They also change for `~-a * b`.
- Overflow traps move: `-a * 2` no longer traps for `a = 2^62`, and `-a / 2` and `-a % 2` now trap for `a = Int.min`.
- `-128 * x`, `-128 % 3`, and `-9223372036854775808 / 2` are now accepted. `-128 % -1` with an `Int8` type now compiles and traps at run time, as `(-128) % -1` does.

To keep the old meaning, write the parentheses: `-(a * b)`, `-(a % b)`, `a / -(b * c)`.
