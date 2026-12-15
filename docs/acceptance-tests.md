# Acceptance tests

- [x] Hello World — `ashe run` compiles through LLVM/Clang and checks native output in `runs_a_native_program_through_llvm_and_clang` (`crates/ashe-cli/tests/build_and_execution.rs`).
- [ ] CLI calculator
- [ ] Contact manager
- [ ] CSV/JSON processor
- [ ] REST client
- [ ] HTTP server
- [ ] Multithreaded application
- [ ] SQLite client
- [ ] Shared native library
- [ ] iOS app with Swift bindings
- [ ] Android app with Kotlin bindings
- [ ] Shared mobile SDK
- [ ] Multi-dependency project
- [ ] Large project scalability

Use deterministic fixtures and local HTTP servers in CI. Verify exit codes, outputs, error paths and cleanup. Test supported target architectures; do not claim untested platforms.
