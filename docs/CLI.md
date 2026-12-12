# Ashe CLI

The current executable provides a frontend-only validation command:

```sh
cargo run -p ashe-cli -- check path/to/program.ashe
```

`ashe check <path>` reads UTF-8 source, parses it, and runs the semantic checker. It prints a success line when the source is valid and path/line/column diagnostics otherwise. Exit status is `0` for a valid program, `1` for source or file errors, and `2` for invalid command usage. The path does not need a particular extension.

This command does not execute programs or generate native code. Interpreter and LLVM code generation remain future decisions.
