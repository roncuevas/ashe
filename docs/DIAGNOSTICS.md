# Machine-Readable Diagnostics

Append `--diagnostics json` to `ashe check`, `ashe build`, or `ashe run`. Failed compiler commands write one JSON envelope to stderr; successful commands emit no diagnostic envelope. The process exit code remains authoritative for success or failure. `run` preserves the compiled program's stdout.

Schema version 1 has this shape:

```json
{
  "schemaVersion": 1,
  "command": "check",
  "success": false,
  "diagnostics": [
    {
      "severity": "error",
      "code": "semantic.unknown_name",
      "message": "...",
      "file": "main.ashe",
      "range": { "start": 28, "end": 35 },
      "location": { "line": 2, "column": 19 }
    }
  ]
}
```

Ranges are half-open UTF-8 byte offsets. Locations are one-based; columns count Unicode scalar values. Either location field is `null` when the failure has no source span. Diagnostic codes are the stable machine-facing contract; messages are for display and may change. Add new codes without reusing existing ones.

Entry-point validation reports `semantic.missing_entry_point` when no `fn main()` is present and `semantic.invalid_entry_point` when `main` has parameters, generic parameters, a return value, or a `throws` declaration.

Generic constructor diagnostics (CORE-3c-3.2): `semantic.conflicting_type_evidence` reports two fields that bind one type parameter to different types; it names the parameter, the field whose value disagrees, and the binding already established. The other diagnostics of a constructor are the existing field and inference codes.

Generic field read diagnostics (CORE-3c-3.3): `semantic.generic_field_unsupported` reports a read of a field of a generic struct instance that is not yet enabled: a managed, nested, composite, optional, tuple, or enum field, or any read from a template whose arguments are still type parameters. It names the instance type and the field. It is temporary and is removed with the instance layout and ownership (CORE-3c-4). A scalar field of a concrete instance is read at its substituted type and reports nothing of its own.

Generic position diagnostics (CORE-3c-3.4): `semantic.generic_position_unsupported` reports a generic struct instance in a position that is blocked temporarily: a parameter or return type of an `async` function, a local or construction inside an `async` function or a `task` body, or an expression statement whose value is an instance. It names the instance type and the position, and it is reported once per use. It is temporary and is retired when the blocked operation is supported by analysis and lowering, not when a later stage starts (design `docs/CORE_3C3_DESIGN.md` §16). Instances in signatures, locals and annotations outside those positions are validated and accepted by analysis.

Protocol constraint diagnostics: `semantic.unsupported_type_parameter_constraint` reports constraints not yet implemented, `semantic.duplicate_protocol_constraint` reports repeated entries in a composed constraint, `semantic.duplicate_protocol_property` reports repeated declarations, `semantic.unknown_protocol_property` reports a generic read with no matching requirement, `semantic.conflicting_protocol_property` reports incompatible same-name requirements, and `semantic.type_does_not_conform` reports a concrete type that fails a supported constraint. The v0.3 mutable-borrow diagnostics distinguish immutable/non-`var` sources (`semantic.mutable_borrow_requires_mutable_binding`), unsupported non-binding places (`semantic.mutable_borrow_requires_whole_binding`), and overlapping call arguments (`semantic.overlapping_mutable_borrow`). `semantic.move_while_borrowed` and `semantic.mutation_while_borrowed` reject later argument evaluation that invalidates an earlier call-scoped borrow.

## Provisional diagnostic directions

The owner approved a design direction for informative traps in Debug and Release, including a reason and source location when available. Trap format, source-path privacy, location policy, output flushing, concurrency behavior, and FFI/runtime reporting remain open; traps remain nonrecoverable and are not exceptions or typed recoverable errors. The owner also approved related locations in JSON diagnostics. Schema version 1 above is unchanged and has no related-location field today. Any extension must define primary/secondary locations, notes, source maps, compatibility, and LSP/AI-Native mapping before implementation.

## Approved, not implemented: warnings and schema version 2

Decided on 2027-01-01 (#241). Warnings, related locations, notes, help and fixes are added to
the compiler and exposed by a new `--diagnostics json-v2`. Version 1 above does not change: it
keeps reporting errors only and writes nothing on success. Warnings of dependency packages are
hidden by default; their errors are always reported. Model, codes and strict mode:
[`CORE_EXPRESSIONS_DESIGN.md` §7](CORE_EXPRESSIONS_DESIGN.md#7-diagnostics-d5-d6).

## Code Registry

Type alias semantic errors use `semantic.duplicate_type_alias` for a type name collision and `semantic.recursive_type_alias` for an alias cycle. Unresolvable target names use the existing `semantic.unknown_type` code.

User-defined error type mismatches use `semantic.unhandled_error`; throwing a non-enum value uses `semantic.unsupported_thrown_type`.

- Lexer: `lexer.unexpected_character`, `lexer.unterminated_string`, `lexer.unterminated_character`.
- Parser: `parser.unexpected_token`, `parser.expected_expression`, `parser.invalid_string_escape`, `parser.invalid_character_literal`, `parser.invalid_interpolation`, `parser.nested_interpolation`, `parser.import_after_declaration`, `parser.visibility_without_declaration`.
- Modules: `module.invalid_identity`, `module.duplicate_module`, `module.case_insensitive_collision`, `module.duplicate_declaration` (a package module: two declarations of one name in one namespace, a `fn` and a `foreign fn` of one name, or a `protocol` and a `typealias` of one name in either order; a single file reports the `semantic.duplicate_*` code instead), `module.unknown_import`, `module.duplicate_import`, `module.import_cycle`, `module.ambiguous_import`, `module.inaccessible_symbol`, `module.private_type_in_public_interface`.
- Packages: `package.error` reports manifest, local dependency graph, and lockfile errors. Manifest errors include the source range and line/column when the manifest can be read.
- Semantics: `semantic.missing_entry_point`, `semantic.invalid_entry_point`, `semantic.await_outside_async_function`, `semantic.await_requires_future`, `semantic.async_borrowed_parameter`, `semantic.async_const_outside_taskgroup`, `semantic.async_const_requires_async_call`, `semantic.task_outside_taskgroup`, `semantic.task_mutable_capture`, `semantic.task_multiple_error_types`, `semantic.unknown_type`, `semantic.duplicate_function`, `semantic.duplicate_name`, `semantic.invalid_tuple_pattern`, `semantic.for_in_requires_iterable`, `semantic.unknown_name`, `semantic.unknown_function`, `semantic.unsupported_parameter_ownership`, `semantic.mutable_borrow_requires_mutable_binding`, `semantic.mutable_borrow_requires_whole_binding`, `semantic.overlapping_mutable_borrow`, `semantic.move_while_borrowed`, `semantic.mutation_while_borrowed`, `semantic.use_after_move`, `semantic.task_handle_escape`, `semantic.maybe_moved`, `semantic.partial_move_unsupported`, `semantic.cannot_move_borrowed`, `semantic.argument_count`, `semantic.argument_label`, `semantic.type_mismatch`, `semantic.immutable_assignment`, `semantic.invalid_assignment_target`, `semantic.invalid_operands`, `semantic.cannot_infer_nil`, `semantic.cannot_infer_array`, `semantic.expected_optional`, `semantic.return_type_required`, `semantic.cannot_infer_return_type`, `semantic.missing_return_value`, `semantic.missing_return`, `semantic.not_callable`, `semantic.integer_overflow`, `semantic.integer_division_by_zero`, `semantic.integer_literal_out_of_range`, `semantic.float_literal_out_of_range`, `semantic.unsupported_float_conversion`, `semantic.missing_try`, `semantic.unnecessary_try`, `semantic.unhandled_error`, `semantic.unsupported_thrown_type`, `semantic.duplicate_enum`, `semantic.duplicate_enum_case`, `semantic.unknown_enum_case`, `semantic.switch_requires_enum`, `semantic.duplicate_switch_case`, `semantic.wildcard_switch_case_must_be_last`, `semantic.missing_switch_cases`, `semantic.enum_payload_arity`, `semantic.recursive_value_type`, `semantic.duplicate_struct`, `semantic.duplicate_struct_field`, `semantic.unknown_struct`, `semantic.unknown_struct_field`, `semantic.duplicate_struct_initializer_field`, `semantic.missing_struct_fields`, `semantic.recursive_struct`, `semantic.duplicate_type_parameter`, `semantic.duplicate_protocol_constraint`, `semantic.duplicate_protocol_property`, `semantic.unknown_protocol_property`, `semantic.conflicting_protocol_property`, `semantic.unsupported_type_parameter_constraint`, `semantic.unsupported_protocol`, `semantic.unsupported_integer_conversion`, `semantic.duplicate_protocol_conformance`, `semantic.duplicate_protocol_declaration`, `semantic.type_does_not_conform`, `semantic.cannot_infer_type_parameter`, `semantic.recursive_generic_instantiation`, `semantic.specialization_name_collision` (internal compiler error, see `docs/CORE_3_GENERICS_DESIGN.md` §7.2), `semantic.generic_declaration_unsupported` (temporary CORE-3b boundary for generic `struct` and `enum`, see `docs/CORE_3_GENERICS_DESIGN.md` §11.4), `semantic.instantiation_limit_exceeded` (internal, deterministic instantiation budget for generic `struct` (argument depth, distinct instances per declaration, substitution work), see `docs/CORE_3C_GENERICS_DESIGN.md` §3; the limits are provisional), `semantic.loop_control_outside_loop`.
- IR and codegen: `ir.missing_expression_type`, `ir.unsupported_type`, `ir.unsupported_callee`, `codegen.unsupported_type`, `codegen.type_layout_too_large`, `codegen.unsupported_expression`, `codegen.unsupported_statement`, `codegen.invalid_literal`. The layout diagnostic rejects array element types whose ABI size exceeds the supported signed pointer-sized object range.
- Queries: `query.unknown_symbol` (`ashe references --symbol` names no top-level declaration, parameter or local, including a local id from an earlier version of the file), `query.no_symbol_at_position` (the file and offset name none), `query.ambiguous_position` (the offset names several declarations; an added `candidates` array lists their ids, sorted), `query.unknown_file` (`ashe types --file` names no source file of the root package), `query.no_type_at_position` (no typed expression holds the offset), `context.unsupported_target` (`ashe context --symbol` names a member, parameter or local), `context.no_declaration_at_position` (no declaration holds the offset), `context.budget_too_small` (the target alone exceeds `--budget`; the message states the bytes it needs).
- Source loading: `source.invalid_utf8` reports invalid source encoding with a byte range and one-based location; `io.source_file` reports other source-file read failures; `module.invalid_source_root` reports a missing, unresolvable, non-directory, or out-of-package `Sources/` root.
- Toolchain/runtime: `io.write_temporary_ir`, `io.create_staging_directory`, `io.move_compiled_output`, `native.clang_unavailable`, `native.clang_failed`, `native.dsymutil_unavailable`, `native.dsymutil_failed`, `runtime.launch_failed`.
