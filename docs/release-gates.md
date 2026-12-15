# Mandatory release gates

Apply to every release. N/A requires written justification; missing evidence is not a pass.

## Functionality

- [ ] All promised features implemented
- [ ] No advertised placeholders
- [ ] Documentation examples execute
- [ ] Previous features still work

## Code quality

- [ ] Build passes
- [ ] No unjustified warnings
- [ ] Clippy passes
- [ ] Formatting passes
- [ ] No unnecessary dead code or duplication
- [ ] No critical TODOs

## Testing

- [ ] Unit tests
- [ ] Integration tests
- [ ] End-to-end tests
- [ ] Regression tests
- [ ] Invalid inputs rejected
- [ ] Edge cases
- [ ] Relevant fuzzing

## Security

- [ ] No known critical vulnerabilities
- [ ] No known leaks or undefined behavior in safe code
- [ ] Audit unsafe code and FFI
- [ ] Audit dependencies

## Performance

- [ ] Compare previous release
- [ ] Justify regressions
- [ ] Measure compilation time
- [ ] Measure peak memory
- [ ] Measure native runtime and binary size
- [ ] Measure AI tokens when applicable

## Reuse

- [ ] Search existing code and open source
- [ ] Reuse LLVM optimizations
- [ ] Justify new dependencies
- [ ] Verify licenses
- [ ] No unjustified rewrites

## Distribution

- [ ] Update changelog and README
- [ ] Update specification
- [ ] Document breaking changes and limitations
- [ ] Clean install
- [ ] Verify version and Git tag
- [ ] Verify artifacts and checksums
