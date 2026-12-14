//! LLVM IR text emission for the initial native compilation slice.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use ashe_ir::Span;
use ashe_ir::{
    BinaryOperator, Expression, ExpressionKind, Function, Program, Statement, StringPart, Type,
    UnaryOperator,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodegenError {
    pub kind: CodegenErrorKind,
    pub span: Span,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CodegenErrorKind {
    UnsupportedType(Type),
    UnsupportedExpression(&'static str),
    UnsupportedStatement(&'static str),
    InvalidLiteral(&'static str),
}

/// Emits an LLVM module for the currently supported native subset.
pub fn emit(program: &Program) -> Result<String, Vec<CodegenError>> {
    let mut module = ModuleEmitter {
        functions: program
            .functions
            .iter()
            .map(|function| {
                (
                    function.name.clone(),
                    FunctionSignature {
                        parameters: function
                            .parameters
                            .iter()
                            .map(|parameter| parameter.type_.clone())
                            .collect(),
                        return_type: function.return_type.clone(),
                        throws_type: function.throws_type.clone(),
                    },
                )
            })
            .collect(),
        ..ModuleEmitter::default()
    };
    let mut functions = Vec::new();
    for function in &program.functions {
        functions.push(FunctionEmitter::new(function, &mut module).emit());
    }

    if !module.errors.is_empty() {
        return Err(module.errors);
    }

    let mut output = String::from("; Ashe LLVM IR\nsource_filename = \"ashe\"\n\n");
    output.push_str("declare i32 @printf(ptr, ...)\n\n");
    output.push_str("declare i32 @putchar(i32)\n\n");
    output.push_str("declare i32 @strcmp(ptr, ptr)\n\n");
    output.push_str("declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)\n");
    output.push_str("declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)\n");
    output.push_str("declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)\n\n");
    if module.uses_array_streams {
        output.push_str("declare ptr @open_memstream(ptr, ptr)\n");
        output.push_str("declare i32 @fprintf(ptr, ptr, ...)\n");
        output.push_str("declare i32 @fclose(ptr)\n\n");
    }
    for (bytes, name) in &module.strings {
        let _ = writeln!(
            output,
            "@{name} = private unnamed_addr constant [{} x i8] c\"{}\", align 1",
            bytes.len() + 1,
            llvm_bytes(bytes)
        );
    }
    if !module.strings.is_empty() {
        output.push('\n');
    }
    if module.uses_heap_strings {
        output.push_str(HEAP_STRING_RUNTIME);
    }
    if module.uses_char_strings {
        output.push_str(CHAR_STRING_RUNTIME);
    }
    for function in functions {
        output.push_str(&function);
        output.push('\n');
    }
    output.push_str(CHAR_PRINT_RUNTIME);
    output.push_str("define i32 @main() {\nentry:\n  call void @ashe_main()\n");
    if module.uses_heap_strings {
        output.push_str("  call void @ashe_cleanup_strings()\n");
    }
    output.push_str("  ret i32 0\n}\n");
    Ok(output)
}

#[derive(Default)]
struct ModuleEmitter {
    strings: BTreeMap<String, String>,
    functions: HashMap<String, FunctionSignature>,
    errors: Vec<CodegenError>,
    uses_heap_strings: bool,
    uses_char_strings: bool,
    uses_array_streams: bool,
}

#[derive(Clone)]
struct FunctionSignature {
    parameters: Vec<Type>,
    return_type: Type,
    throws_type: Option<Type>,
}

const CHAR_PRINT_RUNTIME: &str = "define internal void @ashe_print_char(i32 %scalar) {\nentry:\n  %one = icmp ule i32 %scalar, 127\n  br i1 %one, label %onebyte, label %check.two\nonebyte:\n  call i32 @putchar(i32 %scalar)\n  br label %done\ncheck.two:\n  %two = icmp ule i32 %scalar, 2047\n  br i1 %two, label %twobyte, label %check.three\ntwobyte:\n  %two.high = lshr i32 %scalar, 6\n  %two.first = or i32 %two.high, 192\n  call i32 @putchar(i32 %two.first)\n  %two.low = and i32 %scalar, 63\n  %two.second = or i32 %two.low, 128\n  call i32 @putchar(i32 %two.second)\n  br label %done\ncheck.three:\n  %three = icmp ule i32 %scalar, 65535\n  br i1 %three, label %threebyte, label %fourbyte\nthreebyte:\n  %three.high = lshr i32 %scalar, 12\n  %three.first = or i32 %three.high, 224\n  call i32 @putchar(i32 %three.first)\n  %three.mid.raw = lshr i32 %scalar, 6\n  %three.mid = and i32 %three.mid.raw, 63\n  %three.second = or i32 %three.mid, 128\n  call i32 @putchar(i32 %three.second)\n  %three.low = and i32 %scalar, 63\n  %three.third = or i32 %three.low, 128\n  call i32 @putchar(i32 %three.third)\n  br label %done\nfourbyte:\n  %four.high = lshr i32 %scalar, 18\n  %four.first = or i32 %four.high, 240\n  call i32 @putchar(i32 %four.first)\n  %four.high.mid.raw = lshr i32 %scalar, 12\n  %four.high.mid = and i32 %four.high.mid.raw, 63\n  %four.second = or i32 %four.high.mid, 128\n  call i32 @putchar(i32 %four.second)\n  %four.low.mid.raw = lshr i32 %scalar, 6\n  %four.low.mid = and i32 %four.low.mid.raw, 63\n  %four.third = or i32 %four.low.mid, 128\n  call i32 @putchar(i32 %four.third)\n  %four.low = and i32 %scalar, 63\n  %four.fourth = or i32 %four.low, 128\n  call i32 @putchar(i32 %four.fourth)\n  br label %done\ndone:\n  ret void\n}\n\n";

const HEAP_STRING_RUNTIME: &str = r#"declare ptr @malloc(i64)
declare void @free(ptr)
declare void @abort() noreturn
declare i32 @asprintf(ptr, ptr, ...)
@.ashe.allocations = internal global ptr null

define internal void @ashe_track_string(ptr %memory) {
entry:
  %node = call ptr @malloc(i64 16)
  %failed = icmp eq ptr %node, null
  br i1 %failed, label %allocation.failed, label %record
allocation.failed:
  call void @free(ptr %memory)
  call void @abort()
  unreachable
record:
  %string.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  store ptr %memory, ptr %string.slot
  %next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %old.head = load ptr, ptr @.ashe.allocations
  store ptr %old.head, ptr %next.slot
  store ptr %node, ptr @.ashe.allocations
  ret void
}

define internal void @ashe_cleanup_strings() {
entry:
  %head = load ptr, ptr @.ashe.allocations
  br label %loop
loop:
  %node = phi ptr [ %head, %entry ], [ %next, %release ]
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %done, label %release
release:
  %string.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 0
  %string = load ptr, ptr %string.slot
  %next.slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %next = load ptr, ptr %next.slot
  call void @free(ptr %string)
  call void @free(ptr %node)
  br label %loop
done:
  ret void
}
"#;

const CHAR_STRING_RUNTIME: &str = r#"define internal ptr @ashe_char_string(i32 %scalar) {
entry:
  %buffer = call ptr @malloc(i64 5)
  %failed = icmp eq ptr %buffer, null
  br i1 %failed, label %allocation.failed, label %check.one
allocation.failed:
  call void @abort()
  unreachable
check.one:
  %one = icmp ule i32 %scalar, 127
  br i1 %one, label %onebyte, label %check.two
onebyte:
  %one.byte = trunc i32 %scalar to i8
  %one.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %one.byte, ptr %one.slot
  %one.end = getelementptr i8, ptr %buffer, i64 1
  store i8 0, ptr %one.end
  br label %done
check.two:
  %two = icmp ule i32 %scalar, 2047
  br i1 %two, label %twobyte, label %check.three
twobyte:
  %two.high = lshr i32 %scalar, 6
  %two.first = or i32 %two.high, 192
  %two.first.byte = trunc i32 %two.first to i8
  %two.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %two.first.byte, ptr %two.first.slot
  %two.low = and i32 %scalar, 63
  %two.second = or i32 %two.low, 128
  %two.second.byte = trunc i32 %two.second to i8
  %two.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %two.second.byte, ptr %two.second.slot
  %two.end = getelementptr i8, ptr %buffer, i64 2
  store i8 0, ptr %two.end
  br label %done
check.three:
  %three = icmp ule i32 %scalar, 65535
  br i1 %three, label %threebyte, label %fourbyte
threebyte:
  %three.high = lshr i32 %scalar, 12
  %three.first = or i32 %three.high, 224
  %three.first.byte = trunc i32 %three.first to i8
  %three.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %three.first.byte, ptr %three.first.slot
  %three.mid.raw = lshr i32 %scalar, 6
  %three.mid = and i32 %three.mid.raw, 63
  %three.second = or i32 %three.mid, 128
  %three.second.byte = trunc i32 %three.second to i8
  %three.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %three.second.byte, ptr %three.second.slot
  %three.low = and i32 %scalar, 63
  %three.third = or i32 %three.low, 128
  %three.third.byte = trunc i32 %three.third to i8
  %three.third.slot = getelementptr i8, ptr %buffer, i64 2
  store i8 %three.third.byte, ptr %three.third.slot
  %three.end = getelementptr i8, ptr %buffer, i64 3
  store i8 0, ptr %three.end
  br label %done
fourbyte:
  %four.high = lshr i32 %scalar, 18
  %four.first = or i32 %four.high, 240
  %four.first.byte = trunc i32 %four.first to i8
  %four.first.slot = getelementptr i8, ptr %buffer, i64 0
  store i8 %four.first.byte, ptr %four.first.slot
  %four.high.mid.raw = lshr i32 %scalar, 12
  %four.high.mid = and i32 %four.high.mid.raw, 63
  %four.second = or i32 %four.high.mid, 128
  %four.second.byte = trunc i32 %four.second to i8
  %four.second.slot = getelementptr i8, ptr %buffer, i64 1
  store i8 %four.second.byte, ptr %four.second.slot
  %four.low.mid.raw = lshr i32 %scalar, 6
  %four.low.mid = and i32 %four.low.mid.raw, 63
  %four.third = or i32 %four.low.mid, 128
  %four.third.byte = trunc i32 %four.third to i8
  %four.third.slot = getelementptr i8, ptr %buffer, i64 2
  store i8 %four.third.byte, ptr %four.third.slot
  %four.low = and i32 %scalar, 63
  %four.fourth = or i32 %four.low, 128
  %four.fourth.byte = trunc i32 %four.fourth to i8
  %four.fourth.slot = getelementptr i8, ptr %buffer, i64 3
  store i8 %four.fourth.byte, ptr %four.fourth.slot
  %four.end = getelementptr i8, ptr %buffer, i64 4
  store i8 0, ptr %four.end
  br label %done
done:
  call void @ashe_track_string(ptr %buffer)
  ret ptr %buffer
}
"#;

impl ModuleEmitter {
    fn string_pointer(&mut self, value: &str) -> String {
        let name = if let Some(name) = self.strings.get(value) {
            name.clone()
        } else {
            let name = format!(".ashe.str.{}", self.strings.len());
            self.strings.insert(value.to_owned(), name.clone());
            name
        };
        format!("@{name}")
    }
}

#[derive(Clone)]
struct Local {
    type_: Type,
    pointer: String,
}

struct Value {
    type_: Type,
    operand: String,
}

#[derive(Clone)]
struct CatchTarget {
    label: String,
    error_slot: String,
}

struct FunctionEmitter<'a, 'module> {
    function: &'a Function,
    module: &'module mut ModuleEmitter,
    output: String,
    allocas: Vec<(String, String)>,
    locals: HashMap<String, Local>,
    next_value: usize,
    next_label: usize,
    current_label: String,
    terminated: bool,
    catch_targets: Vec<CatchTarget>,
}

impl<'a, 'module> FunctionEmitter<'a, 'module> {
    fn new(function: &'a Function, module: &'module mut ModuleEmitter) -> Self {
        Self {
            function,
            module,
            output: String::new(),
            allocas: Vec::new(),
            locals: HashMap::new(),
            next_value: 0,
            next_label: 0,
            current_label: "entry".to_owned(),
            terminated: false,
            catch_targets: Vec::new(),
        }
    }

    fn emit(mut self) -> String {
        let parameters = self
            .function
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                format!(
                    "{} %arg{index}",
                    llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = function_return_type(self.function);
        let _ = writeln!(
            self.output,
            "define {return_type} @ashe_{}({parameters}) {{\nentry:",
            self.function.name
        );

        for (index, parameter) in self.function.parameters.iter().enumerate() {
            let ty = llvm_type(&parameter.type_).unwrap_or_else(|| "i64".to_owned());
            let slot = self.stack_slot(&ty);
            let _ = writeln!(self.output, "  store {ty} %arg{index}, ptr {slot}");
            self.locals.insert(
                parameter.name.clone(),
                Local {
                    type_: parameter.type_.clone(),
                    pointer: slot,
                },
            );
        }

        for statement in &self.function.body {
            self.statement(statement);
        }

        if !self.terminated {
            if self.function.return_type == Type::Unit {
                self.emit_success_return(None);
            } else {
                self.report(
                    CodegenErrorKind::UnsupportedStatement(
                        "function can fall through without returning a value",
                    ),
                    self.function.span,
                );
            }
        }
        self.emit_entry_allocas();
        self.output.push_str("}\n");
        self.output
    }

    fn statement(&mut self, statement: &Statement) {
        if self.terminated {
            return;
        }
        match statement {
            Statement::Binding {
                name,
                type_,
                value,
                span,
                ..
            } => {
                let Some(ty) = llvm_type(type_) else {
                    self.report(CodegenErrorKind::UnsupportedType(type_.clone()), *span);
                    return;
                };
                let value = self.expression(value);
                let slot = self.stack_slot(&ty);
                let _ = writeln!(self.output, "  store {ty} {}, ptr {slot}", value.operand);
                self.locals.insert(
                    name.clone(),
                    Local {
                        type_: type_.clone(),
                        pointer: slot,
                    },
                );
            }
            Statement::Assignment { name, value, span } => {
                let Some(local) = self.locals.get(name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedStatement("assignment target is unavailable"),
                        *span,
                    );
                    return;
                };
                let value = self.expression(value);
                let value = match self.coerce(value, &local.type_, *span) {
                    Some(value) => value,
                    None => return,
                };
                if value.type_ != local.type_ {
                    self.report(CodegenErrorKind::UnsupportedType(value.type_), *span);
                    return;
                }
                let ty = llvm_type(&local.type_).expect("local type was checked on declaration");
                let _ = writeln!(
                    self.output,
                    "  store {ty} {}, ptr {}",
                    value.operand, local.pointer
                );
            }
            Statement::Return { value, span } => {
                if let Some(value) = value {
                    let value = self.expression(value);
                    let value = match self.coerce(value, &self.function.return_type.clone(), *span)
                    {
                        Some(value) => value,
                        None => return,
                    };
                    self.emit_success_return(Some(&value));
                } else {
                    self.emit_success_return(None);
                }
                self.terminated = true;
            }
            Statement::Expression(expression) => {
                self.expression(expression);
            }
            Statement::If {
                condition,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if(condition, then_body, else_body.as_deref(), *span);
            }
            Statement::IfLet {
                name,
                optional,
                then_body,
                else_body,
                span,
            } => {
                self.emit_if_let(name, optional, then_body, else_body.as_deref(), *span);
            }
            Statement::While {
                condition,
                body,
                span,
            } => self.emit_while(condition, body, *span),
            Statement::ForInRange {
                name,
                start,
                end,
                inclusive,
                body,
                span,
            } => self.emit_for_in_range(name, start, end, *inclusive, body, *span),
            Statement::DoCatch {
                body,
                error_name,
                catch_body,
                span,
            } => self.emit_do_catch(body, error_name, catch_body, *span),
        }
    }

    fn emit_success_return(&mut self, value: Option<&Value>) {
        if self.function.throws_type.is_none() {
            if let Some(value) = value {
                let ty = llvm_type(&value.type_).expect("return type was semantically checked");
                let _ = writeln!(self.output, "  ret {ty} {}", value.operand);
            } else {
                self.output.push_str("  ret void\n");
            }
            return;
        }

        let result_type = function_return_type(self.function);
        let value_type = abi_value_type(&self.function.return_type);
        let value_operand = value.map_or("0", |value| value.operand.as_str());
        let first = self.temp();
        let _ = writeln!(
            self.output,
            "  {first} = insertvalue {result_type} poison, i1 true, 0"
        );
        let second = self.temp();
        let _ = writeln!(
            self.output,
            "  {second} = insertvalue {result_type} {first}, ptr null, 1"
        );
        let third = self.temp();
        let _ = writeln!(
            self.output,
            "  {third} = insertvalue {result_type} {second}, {value_type} {value_operand}, 2"
        );
        let _ = writeln!(self.output, "  ret {result_type} {third}");
    }

    fn emit_failure_return(&mut self, error: &str) {
        let result_type = function_return_type(self.function);
        let value_type = abi_value_type(&self.function.return_type);
        let first = self.temp();
        let _ = writeln!(
            self.output,
            "  {first} = insertvalue {result_type} poison, i1 false, 0"
        );
        let second = self.temp();
        let _ = writeln!(
            self.output,
            "  {second} = insertvalue {result_type} {first}, ptr {error}, 1"
        );
        let third = self.temp();
        let _ = writeln!(
            self.output,
            "  {third} = insertvalue {result_type} {second}, {value_type} zeroinitializer, 2"
        );
        let _ = writeln!(self.output, "  ret {result_type} {third}");
        self.terminated = true;
    }

    fn route_error(&mut self, error: &str, span: Span) {
        if let Some(target) = self.catch_targets.last().cloned() {
            let _ = writeln!(
                self.output,
                "  store ptr {error}, ptr {}",
                target.error_slot
            );
            let _ = writeln!(self.output, "  br label %{}", target.label);
            self.terminated = true;
        } else if self.function.throws_type.is_some() {
            self.emit_failure_return(error);
        } else {
            self.report(
                CodegenErrorKind::UnsupportedStatement(
                    "throwing operation has no propagation or catch target",
                ),
                span,
            );
            self.output.push_str("  unreachable\n");
            self.terminated = true;
        }
    }

    fn emit_do_catch(
        &mut self,
        body: &[Statement],
        error_name: &str,
        catch_body: &[Statement],
        _span: Span,
    ) {
        let error_slot = self.stack_slot("ptr");
        let catch_label = self.label("catch.error");
        let end_label = self.label("catch.end");
        let outer_locals = self.locals.clone();

        self.catch_targets.push(CatchTarget {
            label: catch_label.clone(),
            error_slot: error_slot.clone(),
        });
        for statement in body {
            self.statement(statement);
        }
        self.catch_targets.pop();
        let body_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&catch_label);
        self.locals.insert(
            error_name.to_owned(),
            Local {
                type_: Type::Error,
                pointer: error_slot,
            },
        );
        for statement in catch_body {
            self.statement(statement);
        }
        let catch_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{end_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if body_terminated && catch_terminated {
            self.terminated = true;
        } else {
            self.start_block(&end_label);
        }
    }

    fn expression(&mut self, expression: &Expression) -> Value {
        match &expression.kind {
            ExpressionKind::Identifier(name) => {
                let Some(local) = self.locals.get(name).cloned() else {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("unresolved identifier"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                };
                let ty = llvm_type(&local.type_).expect("local type was checked on declaration");
                let result = self.temp();
                let _ = writeln!(self.output, "  {result} = load {ty}, ptr {}", local.pointer);
                Value {
                    type_: local.type_,
                    operand: result,
                }
            }
            ExpressionKind::IntegerLiteral(value) => match value.parse::<i64>() {
                Ok(value) => Value {
                    type_: expression.type_.clone(),
                    operand: value.to_string(),
                },
                Err(_) => {
                    self.report(
                        CodegenErrorKind::InvalidLiteral(
                            "integer literal is outside the initial i64 range",
                        ),
                        expression.span,
                    );
                    Value {
                        type_: Type::Int,
                        operand: "0".to_owned(),
                    }
                }
            },
            ExpressionKind::FloatLiteral(value) => match value.parse::<f64>() {
                Ok(value) if value.is_finite() => Value {
                    type_: expression.type_.clone(),
                    operand: format!("0x{:016X}", value.to_bits()),
                },
                _ => {
                    self.report(
                        CodegenErrorKind::InvalidLiteral(
                            "floating-point literal is not finite or valid",
                        ),
                        expression.span,
                    );
                    Value {
                        type_: Type::Float64,
                        operand: "0x0000000000000000".to_owned(),
                    }
                }
            },
            ExpressionKind::CharacterLiteral(value) => Value {
                type_: Type::Char,
                operand: (*value as u32).to_string(),
            },
            ExpressionKind::StringLiteral(raw) => match decode_string_literal(raw) {
                Some(value) => {
                    let pointer = self.module.string_pointer(&value);
                    Value {
                        type_: Type::String,
                        operand: pointer,
                    }
                }
                None => {
                    self.report(CodegenErrorKind::InvalidLiteral("string escapes or interpolation are not supported by this backend slice"), expression.span);
                    Value {
                        type_: Type::String,
                        operand: "null".to_owned(),
                    }
                }
            },
            ExpressionKind::StringInterpolation(parts) => {
                self.interpolation_value(parts, expression.span)
            }
            ExpressionKind::BooleanLiteral(value) => Value {
                type_: Type::Bool,
                operand: if *value { "true" } else { "false" }.to_owned(),
            },
            ExpressionKind::NilLiteral => Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            },
            ExpressionKind::OptionalSome(payload) => {
                let payload = self.expression(payload);
                self.optional_some(payload, &expression.type_)
            }
            ExpressionKind::NilCoalescing { optional, fallback } => {
                self.nil_coalescing(expression, optional, fallback)
            }
            ExpressionKind::Try(inner) => self.expression(inner),
            ExpressionKind::ArrayLiteral(elements) => self.array_literal(expression, elements),
            ExpressionKind::TupleLiteral(elements) => self.tuple_literal(expression, elements),
            ExpressionKind::Subscript { target, index } => {
                self.subscript(expression, target, index)
            }
            ExpressionKind::MemberAccess { target, member } => {
                let base = self.expression(target);
                match &base.type_ {
                    Type::Array(_) if member == "count" => {
                        let aggregate_type =
                            llvm_type(&base.type_).expect("array has an LLVM representation");
                        let count = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {count} = extractvalue {aggregate_type} {}, 1",
                            base.operand
                        );
                        Value {
                            type_: Type::Int,
                            operand: count,
                        }
                    }
                    Type::Tuple(elements) => {
                        let Some(index) = member
                            .parse::<usize>()
                            .ok()
                            .filter(|index| *index < elements.len())
                        else {
                            self.report(
                                CodegenErrorKind::UnsupportedExpression(
                                    "invalid tuple element index",
                                ),
                                expression.span,
                            );
                            return Value {
                                type_: expression.type_.clone(),
                                operand: "undef".to_owned(),
                            };
                        };
                        let aggregate_type =
                            llvm_type(&base.type_).expect("tuple has an LLVM representation");
                        let element = self.temp();
                        let _ = writeln!(
                            self.output,
                            "  {element} = extractvalue {aggregate_type} {}, {index}",
                            base.operand
                        );
                        Value {
                            type_: elements[index].clone(),
                            operand: element,
                        }
                    }
                    _ => {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("unsupported member access"),
                            expression.span,
                        );
                        Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        }
                    }
                }
            }
            ExpressionKind::Unary { operator, operand } => {
                if *operator == UnaryOperator::Negative
                    && expression.type_ == Type::Int
                    && let Some(value) = self.constant_negated_literal(operand, expression.span)
                {
                    return value;
                }
                let operand = self.expression(operand);
                let ty = llvm_type(&operand.type_).unwrap_or_else(|| "i64".to_owned());
                let result = self.temp();
                let opcode = match (operator, &operand.type_) {
                    (UnaryOperator::Positive, _) => return operand,
                    (UnaryOperator::Negative, Type::Int) => {
                        return self.checked_integer_operation(
                            "llvm.ssub.with.overflow.i64",
                            "0",
                            &operand.operand,
                            expression.span,
                        );
                    }
                    (UnaryOperator::Negative, Type::Float64) => "fneg",
                    _ => {
                        self.report(
                            CodegenErrorKind::UnsupportedExpression("unary operand type"),
                            expression.span,
                        );
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                };
                if opcode == "sub" {
                    let _ = writeln!(self.output, "  {result} = sub {ty} 0, {}", operand.operand);
                } else {
                    let _ = writeln!(self.output, "  {result} = fneg {ty} {}", operand.operand);
                }
                Value {
                    type_: expression.type_.clone(),
                    operand: result,
                }
            }
            ExpressionKind::Binary {
                left,
                operator,
                right,
            } => self.binary(expression, left, *operator, right),
            ExpressionKind::Call {
                function,
                arguments,
            } => self.call(expression, function, arguments),
        }
    }

    fn array_literal(&mut self, expression: &Expression, elements: &[Expression]) -> Value {
        let Type::Array(element_type) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("array literal has no element type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "zeroinitializer".to_owned(),
            };
        };
        let element_llvm = llvm_type(element_type).expect("validated array element type");
        let storage_type = format!("[{} x {element_llvm}]", elements.len());
        let storage = self.stack_slot(&storage_type);
        for (index, element) in elements.iter().enumerate() {
            let value = self.expression(element);
            if value.type_ != **element_type {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), element.span);
                continue;
            }
            let slot = self.temp();
            let _ = writeln!(
                self.output,
                "  {slot} = getelementptr {storage_type}, ptr {storage}, i64 0, i64 {index}"
            );
            let _ = writeln!(
                self.output,
                "  store {element_llvm} {}, ptr {slot}",
                value.operand
            );
        }
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = getelementptr {storage_type}, ptr {storage}, i64 0, i64 0"
        );
        let aggregate_type = llvm_type(&expression.type_).expect("array has LLVM representation");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = insertvalue {aggregate_type} poison, ptr {data}, 0"
        );
        let aggregate = self.temp();
        let _ = writeln!(
            self.output,
            "  {aggregate} = insertvalue {aggregate_type} {pointer}, i64 {}, 1",
            elements.len()
        );
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    fn tuple_literal(&mut self, expression: &Expression, elements: &[Expression]) -> Value {
        let Type::Tuple(element_types) = &expression.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has no tuple type"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        if element_types.len() != elements.len() {
            self.report(
                CodegenErrorKind::UnsupportedExpression("tuple literal has an invalid arity"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        let aggregate_type = llvm_type(&expression.type_).expect("tuple has an LLVM type");
        let mut aggregate = "poison".to_owned();
        for (index, (element, element_type)) in elements.iter().zip(element_types).enumerate() {
            let value = self.expression(element);
            if &value.type_ != element_type {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), element.span);
                continue;
            }
            let next = self.temp();
            let element_llvm_type = llvm_type(element_type).expect("tuple element has LLVM type");
            let _ = writeln!(
                self.output,
                "  {next} = insertvalue {aggregate_type} {aggregate}, {element_llvm_type} {}, {index}",
                value.operand
            );
            aggregate = next;
        }
        Value {
            type_: expression.type_.clone(),
            operand: aggregate,
        }
    }

    fn subscript(
        &mut self,
        expression: &Expression,
        target: &Expression,
        index: &Expression,
    ) -> Value {
        let array = self.expression(target);
        let subscript = self.expression(index);
        let Type::Array(element_type) = &array.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("subscript target is not an array"),
                target.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let aggregate_type = llvm_type(&array.type_).expect("array has LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {aggregate_type} {}, 0",
            array.operand
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {aggregate_type} {}, 1",
            array.operand
        );
        let nonnegative = self.temp();
        let _ = writeln!(
            self.output,
            "  {nonnegative} = icmp sge i64 {}, 0",
            subscript.operand
        );
        let below_end = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_end} = icmp slt i64 {}, {length}",
            subscript.operand
        );
        let in_bounds = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_bounds} = and i1 {nonnegative}, {below_end}"
        );
        let error_label = self.label("bounds.error");
        let success_label = self.label("bounds.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {in_bounds}, label %{success_label}, label %{error_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        let error = self.module.string_pointer("array index out of bounds");
        self.route_error(&error, expression.span);
        self.start_block(&success_label);
        let element_llvm = llvm_type(element_type).expect("array element has LLVM representation");
        let slot = self.temp();
        let _ = writeln!(
            self.output,
            "  {slot} = getelementptr {element_llvm}, ptr {data}, i64 {}",
            subscript.operand
        );
        let value = self.temp();
        let _ = writeln!(self.output, "  {value} = load {element_llvm}, ptr {slot}");
        Value {
            type_: (**element_type).clone(),
            operand: value,
        }
    }

    fn binary(
        &mut self,
        expression: &Expression,
        left: &Expression,
        operator: BinaryOperator,
        right: &Expression,
    ) -> Value {
        let left_value = self.expression(left);
        let right_value = self.expression(right);
        if left_value.type_ != right_value.type_ {
            self.report(
                CodegenErrorKind::UnsupportedExpression("mixed-type arithmetic"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        }
        if matches!(
            operator,
            BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
        ) {
            return self.comparison(expression, operator, left_value, right_value);
        }
        if left_value.type_ == Type::Int {
            let intrinsic = match operator {
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual => unreachable!("comparisons returned above"),
                BinaryOperator::Add => "llvm.sadd.with.overflow.i64",
                BinaryOperator::Subtract => "llvm.ssub.with.overflow.i64",
                BinaryOperator::Multiply => "llvm.smul.with.overflow.i64",
                BinaryOperator::Divide => {
                    return self.checked_integer_division(
                        &left_value.operand,
                        &right_value.operand,
                        expression.span,
                    );
                }
            };
            return self.checked_integer_operation(
                intrinsic,
                &left_value.operand,
                &right_value.operand,
                expression.span,
            );
        }
        let (ty, opcode) = match (&left_value.type_, operator) {
            (Type::Float64, BinaryOperator::Add) => ("double", "fadd"),
            (Type::Float64, BinaryOperator::Subtract) => ("double", "fsub"),
            (Type::Float64, BinaryOperator::Multiply) => ("double", "fmul"),
            (Type::Float64, BinaryOperator::Divide) => ("double", "fdiv"),
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("arithmetic operand type"),
                    expression.span,
                );
                return Value {
                    type_: expression.type_.clone(),
                    operand: "undef".to_owned(),
                };
            }
        };
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = {opcode} {ty} {}, {}",
            left_value.operand, right_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    fn comparison(
        &mut self,
        expression: &Expression,
        operator: BinaryOperator,
        left: Value,
        right: Value,
    ) -> Value {
        let predicate = match operator {
            BinaryOperator::Equal => "eq",
            BinaryOperator::NotEqual => "ne",
            BinaryOperator::Less => "slt",
            BinaryOperator::LessEqual => "sle",
            BinaryOperator::Greater => "sgt",
            BinaryOperator::GreaterEqual => "sge",
            _ => unreachable!("only comparison operators reach this function"),
        };
        let result = self.temp();
        match left.type_ {
            Type::Int | Type::Bool | Type::Char => {
                let ty = llvm_type(&left.type_).expect("comparable primitive type");
                let _ = writeln!(
                    self.output,
                    "  {result} = icmp {predicate} {ty} {}, {}",
                    left.operand, right.operand
                );
            }
            Type::Float64 => {
                let float_predicate = match operator {
                    BinaryOperator::Equal => "oeq",
                    BinaryOperator::NotEqual => "une",
                    BinaryOperator::Less => "olt",
                    BinaryOperator::LessEqual => "ole",
                    BinaryOperator::Greater => "ogt",
                    BinaryOperator::GreaterEqual => "oge",
                    _ => unreachable!("only comparison operators reach this function"),
                };
                let _ = writeln!(
                    self.output,
                    "  {result} = fcmp {float_predicate} double {}, {}",
                    left.operand, right.operand
                );
            }
            Type::String
                if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) =>
            {
                let comparison = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {comparison} = call i32 @strcmp(ptr {}, ptr {})",
                    left.operand, right.operand
                );
                let predicate = if operator == BinaryOperator::Equal {
                    "eq"
                } else {
                    "ne"
                };
                let _ = writeln!(
                    self.output,
                    "  {result} = icmp {predicate} i32 {comparison}, 0"
                );
            }
            _ => {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("comparison operand type"),
                    expression.span,
                );
                return Value {
                    type_: Type::Bool,
                    operand: "false".to_owned(),
                };
            }
        }
        Value {
            type_: Type::Bool,
            operand: result,
        }
    }

    fn constant_negated_literal(&mut self, operand: &Expression, span: Span) -> Option<Value> {
        let ExpressionKind::IntegerLiteral(value) = &operand.kind else {
            return None;
        };
        let value = value.parse::<i128>().ok()?.checked_neg()?;
        let value = i64::try_from(value).ok()?;
        let _ = span;
        Some(Value {
            type_: Type::Int,
            operand: value.to_string(),
        })
    }

    fn checked_integer_operation(
        &mut self,
        intrinsic: &str,
        left: &str,
        right: &str,
        span: Span,
    ) -> Value {
        let pair = self.temp();
        let _ = writeln!(
            self.output,
            "  {pair} = call {{ i64, i1 }} @{intrinsic}(i64 {left}, i64 {right})"
        );
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = extractvalue {{ i64, i1 }} {pair}, 0"
        );
        let overflow = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflow} = extractvalue {{ i64, i1 }} {pair}, 1"
        );
        let error_label = self.label("overflow.error");
        let success_label = self.label("overflow.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {overflow}, label %{error_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&error_label);
        let error_pointer = self.module.string_pointer("integer overflow");
        self.route_error(&error_pointer, span);
        self.start_block(&success_label);
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    fn checked_integer_division(&mut self, left: &str, right: &str, span: Span) -> Value {
        let divisor_is_zero = self.temp();
        let _ = writeln!(self.output, "  {divisor_is_zero} = icmp eq i64 {right}, 0");
        let division_by_zero_label = self.label("division.zero");
        let check_overflow_label = self.label("division.check.overflow");
        let overflow_label = self.label("division.overflow");
        let success_label = self.label("division.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {divisor_is_zero}, label %{division_by_zero_label}, label %{check_overflow_label}"
        );
        self.terminated = true;

        self.start_block(&division_by_zero_label);
        let error = self.module.string_pointer("division by zero");
        self.route_error(&error, span);

        self.start_block(&check_overflow_label);
        let numerator_is_min = self.temp();
        let _ = writeln!(
            self.output,
            "  {numerator_is_min} = icmp eq i64 {left}, -9223372036854775808"
        );
        let divisor_is_negative_one = self.temp();
        let _ = writeln!(
            self.output,
            "  {divisor_is_negative_one} = icmp eq i64 {right}, -1"
        );
        let overflows = self.temp();
        let _ = writeln!(
            self.output,
            "  {overflows} = and i1 {numerator_is_min}, {divisor_is_negative_one}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {overflows}, label %{overflow_label}, label %{success_label}"
        );
        self.terminated = true;

        self.start_block(&overflow_label);
        let error = self.module.string_pointer("integer division overflow");
        self.route_error(&error, span);

        self.start_block(&success_label);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = sdiv i64 {left}, {right}");
        Value {
            type_: Type::Int,
            operand: result,
        }
    }

    fn checked_float_to_integer(&mut self, value: Value, span: Span) -> Value {
        let at_or_above_minimum = self.temp();
        let _ = writeln!(
            self.output,
            "  {at_or_above_minimum} = fcmp oge double {}, 0xC3E0000000000000",
            value.operand
        );
        let below_maximum = self.temp();
        let _ = writeln!(
            self.output,
            "  {below_maximum} = fcmp olt double {}, 0x43E0000000000000",
            value.operand
        );
        let in_range = self.temp();
        let _ = writeln!(
            self.output,
            "  {in_range} = and i1 {at_or_above_minimum}, {below_maximum}"
        );
        let range_error = self.label("conversion.range.error");
        let in_range_label = self.label("conversion.in.range");
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{in_range_label}, label %{range_error}"
        );
        self.terminated = true;
        self.start_block(&range_error);
        let error_pointer = self.module.string_pointer("conversion error");
        self.route_error(&error_pointer, span);

        self.start_block(&in_range_label);
        let truncated = self.temp();
        let _ = writeln!(
            self.output,
            "  {truncated} = fptosi double {} to i64",
            value.operand
        );
        let round_trip = self.temp();
        let _ = writeln!(
            self.output,
            "  {round_trip} = sitofp i64 {truncated} to double"
        );
        let integral = self.temp();
        let _ = writeln!(
            self.output,
            "  {integral} = fcmp oeq double {}, {round_trip}",
            value.operand
        );
        let fraction_error = self.label("conversion.fraction.error");
        let success = self.label("conversion.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {integral}, label %{success}, label %{fraction_error}"
        );
        self.terminated = true;
        self.start_block(&fraction_error);
        let error_pointer = self.module.string_pointer("conversion error");
        self.route_error(&error_pointer, span);
        self.start_block(&success);
        Value {
            type_: Type::Int,
            operand: truncated,
        }
    }

    fn call(&mut self, expression: &Expression, function: &str, arguments: &[Expression]) -> Value {
        if matches!(function, "Int" | "Float64") && arguments.len() == 1 {
            let value = self.expression(&arguments[0]);
            match (function, &value.type_) {
                ("Int", Type::Float64) => {
                    return self.checked_float_to_integer(value, expression.span);
                }
                ("Float64", Type::Int) => {
                    let result = self.temp();
                    let _ = writeln!(
                        self.output,
                        "  {result} = sitofp i64 {} to double",
                        value.operand
                    );
                    return Value {
                        type_: Type::Float64,
                        operand: result,
                    };
                }
                (_, Type::Int | Type::Float64) => return value,
                _ => {
                    self.report(
                        CodegenErrorKind::UnsupportedExpression("numeric conversion operand"),
                        expression.span,
                    );
                    return Value {
                        type_: expression.type_.clone(),
                        operand: "undef".to_owned(),
                    };
                }
            }
        }
        if function == "print" {
            if let [argument] = arguments {
                if let ExpressionKind::StringInterpolation(parts) = &argument.kind {
                    self.emit_interpolation_print(parts, expression.span);
                } else {
                    self.emit_print(argument, expression.span);
                }
            } else {
                self.report(
                    CodegenErrorKind::UnsupportedExpression("print requires exactly one argument"),
                    expression.span,
                );
            }
            return Value {
                type_: Type::Unit,
                operand: String::new(),
            };
        }

        let signature = self.module.functions.get(function).cloned();
        let Some(signature) = signature else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("function signature is unavailable"),
                expression.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let mut values = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let value = self.expression(argument);
            let value = match signature.parameters.get(index) {
                Some(expected) => match self.coerce(value, expected, argument.span) {
                    Some(value) => value,
                    None => {
                        return Value {
                            type_: expression.type_.clone(),
                            operand: "undef".to_owned(),
                        };
                    }
                },
                None => value,
            };
            values.push(value);
        }
        let args = values
            .iter()
            .map(|value| {
                format!(
                    "{} {}",
                    llvm_type(&value.type_).unwrap_or_else(|| "i64".to_owned()),
                    value.operand
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let return_type = callable_return_type(&signature.return_type, &signature.throws_type);
        if signature.throws_type.is_some() {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = call {return_type} @ashe_{function}({args})"
            );
            let succeeded = self.temp();
            let _ = writeln!(
                self.output,
                "  {succeeded} = extractvalue {return_type} {result}, 0"
            );
            let error = self.temp();
            let _ = writeln!(
                self.output,
                "  {error} = extractvalue {return_type} {result}, 1"
            );
            let error_label = self.label("call.error");
            let success_label = self.label("call.ok");
            let _ = writeln!(
                self.output,
                "  br i1 {succeeded}, label %{success_label}, label %{error_label}"
            );
            self.terminated = true;
            self.start_block(&error_label);
            self.route_error(&error, expression.span);
            self.start_block(&success_label);
            if signature.return_type == Type::Unit {
                return Value {
                    type_: Type::Unit,
                    operand: "0".to_owned(),
                };
            }
            let value = self.temp();
            let _ = writeln!(
                self.output,
                "  {value} = extractvalue {return_type} {result}, 2"
            );
            Value {
                type_: expression.type_.clone(),
                operand: value,
            }
        } else if signature.return_type == Type::Unit {
            let _ = writeln!(self.output, "  call void @ashe_{function}({args})");
            Value {
                type_: Type::Unit,
                operand: String::new(),
            }
        } else {
            let result = self.temp();
            let _ = writeln!(
                self.output,
                "  {result} = call {return_type} @ashe_{function}({args})"
            );
            Value {
                type_: expression.type_.clone(),
                operand: result,
            }
        }
    }

    fn emit_print(&mut self, argument: &Expression, span: Span) {
        let value = self.expression(argument);
        if matches!(
            &value.type_,
            Type::Array(_) | Type::Tuple(_) | Type::Optional(_)
        ) {
            if let Some(string) = self.string_value(value, span) {
                self.emit_printf("%s\n", "ptr", &string);
            }
            return;
        }
        let (format, ty, operand) = match value.type_ {
            Type::String
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::BoundsError
            | Type::Error => ("%s\n", "ptr", value.operand),
            Type::Int => ("%lld\n", "i64", value.operand),
            Type::Float64 => ("%.15g\n", "double", value.operand),
            Type::Bool => {
                let string = self.boolean_string_pointer(&value.operand);
                ("%s\n", "ptr", string)
            }
            Type::Char => {
                let _ = writeln!(
                    self.output,
                    "  call void @ashe_print_char(i32 {})",
                    value.operand
                );
                let newline = self.module.string_pointer("\n");
                let _ = writeln!(self.output, "  call i32 (ptr, ...) @printf(ptr {newline})");
                return;
            }
            _ => {
                self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
                return;
            }
        };
        let format_pointer = self.module.string_pointer(format);
        let _ = writeln!(
            self.output,
            "  call i32 (ptr, ...) @printf(ptr {format_pointer}, {ty} {operand})"
        );
    }

    fn coerce(&mut self, value: Value, expected: &Type, span: Span) -> Option<Value> {
        if &value.type_ == expected {
            return Some(value);
        }
        if let Type::Optional(inner) = expected
            && inner.as_ref() == &value.type_
        {
            return Some(self.optional_some(value, expected));
        }
        self.report(CodegenErrorKind::UnsupportedType(value.type_), span);
        None
    }

    fn optional_some(&mut self, payload: Value, optional_type: &Type) -> Value {
        let optional_llvm_type =
            llvm_type(optional_type).expect("optional has an LLVM representation");
        let payload_llvm_type =
            llvm_type(&payload.type_).expect("optional payload has an LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = insertvalue {optional_llvm_type} zeroinitializer, i1 true, 0"
        );
        let value = self.temp();
        let _ = writeln!(
            self.output,
            "  {value} = insertvalue {optional_llvm_type} {has_value}, {payload_llvm_type} {}, 1",
            payload.operand
        );
        Value {
            type_: optional_type.clone(),
            operand: value,
        }
    }

    fn emit_interpolation_print(&mut self, parts: &[StringPart], span: Span) {
        for part in parts {
            match part {
                StringPart::Text(text) => {
                    let pointer = self.module.string_pointer(text);
                    self.emit_printf("%s", "ptr", &pointer);
                }
                StringPart::Interpolation(expression) => {
                    let value = self.expression(expression);
                    if matches!(value.type_, Type::Char | Type::Array(_) | Type::Optional(_)) {
                        if let Some(string) = self.string_value(value, expression.span) {
                            self.emit_printf("%s", "ptr", &string);
                        }
                    } else {
                        let (format, type_, operand) = match value.type_ {
                            Type::String => ("%s", "ptr", value.operand),
                            Type::Int => ("%lld", "i64", value.operand),
                            Type::Float64 => ("%.15g", "double", value.operand),
                            Type::Bool => {
                                let string = self.boolean_string_pointer(&value.operand);
                                ("%s", "ptr", string)
                            }
                            unsupported => {
                                self.report(
                                    CodegenErrorKind::UnsupportedType(unsupported),
                                    expression.span,
                                );
                                return;
                            }
                        };
                        self.emit_printf(format, type_, &operand);
                    }
                }
            }
        }
        let newline = self.module.string_pointer("\n");
        self.emit_printf("%s", "ptr", &newline);
        let _ = span;
    }

    fn interpolation_value(&mut self, parts: &[StringPart], span: Span) -> Value {
        let mut pieces = Vec::new();
        for part in parts {
            match part {
                StringPart::Text(text) => pieces.push(self.module.string_pointer(text)),
                StringPart::Interpolation(expression) => {
                    let value = self.expression(expression);
                    if let Some(string) = self.string_value(value, expression.span) {
                        pieces.push(string);
                    }
                }
            }
        }
        if pieces.is_empty() {
            return Value {
                type_: Type::String,
                operand: self.module.string_pointer(""),
            };
        }
        let operand = if pieces.len() == 1 {
            pieces[0].clone()
        } else {
            let format = "%s".repeat(pieces.len());
            let arguments = pieces
                .iter()
                .map(|piece| ("ptr".to_owned(), piece.clone()))
                .collect::<Vec<_>>();
            self.emit_asprintf(&format, &arguments)
        };
        let _ = span;
        Value {
            type_: Type::String,
            operand,
        }
    }

    fn string_value(&mut self, value: Value, span: Span) -> Option<String> {
        match value.type_ {
            Type::String
            | Type::OverflowError
            | Type::DivisionError
            | Type::ConversionError
            | Type::BoundsError
            | Type::Error => Some(value.operand),
            Type::Int => Some(self.emit_asprintf("%lld", &[("i64".to_owned(), value.operand)])),
            Type::Float64 => {
                Some(self.emit_asprintf("%.15g", &[("double".to_owned(), value.operand)]))
            }
            Type::Bool => {
                let string = self.boolean_string_pointer(&value.operand);
                Some(self.emit_asprintf("%s", &[("ptr".to_owned(), string)]))
            }
            Type::Char => {
                self.module.uses_heap_strings = true;
                self.module.uses_char_strings = true;
                let string = self.temp();
                let _ = writeln!(
                    self.output,
                    "  {string} = call ptr @ashe_char_string(i32 {})",
                    value.operand
                );
                Some(string)
            }
            Type::Tuple(elements) => self.tuple_string_value(value.operand, &elements, span),
            Type::Array(inner) => self.array_string_value(value.operand, &inner, span),
            Type::Optional(inner) => self.optional_string_value(value.operand, &inner, span),
            unsupported => {
                self.report(CodegenErrorKind::UnsupportedType(unsupported), span);
                None
            }
        }
    }

    fn tuple_string_value(
        &mut self,
        tuple: String,
        element_types: &[Type],
        span: Span,
    ) -> Option<String> {
        let tuple_type = Type::Tuple(element_types.to_vec());
        let llvm_tuple_type = llvm_type(&tuple_type).expect("tuple has an LLVM representation");
        let mut format = String::from("(");
        let mut arguments = Vec::with_capacity(element_types.len());
        for (index, element_type) in element_types.iter().enumerate() {
            if index > 0 {
                format.push_str(", ");
            }
            let element = self.temp();
            let _ = writeln!(
                self.output,
                "  {element} = extractvalue {llvm_tuple_type} {tuple}, {index}"
            );
            let string = self.string_value(
                Value {
                    type_: element_type.clone(),
                    operand: element,
                },
                span,
            )?;
            format.push_str("%s");
            arguments.push(("ptr".to_owned(), string));
        }
        format.push(')');
        Some(self.emit_asprintf(&format, &arguments))
    }

    fn array_string_value(
        &mut self,
        array: String,
        element_type: &Type,
        span: Span,
    ) -> Option<String> {
        let array_type = Type::Array(Box::new(element_type.clone()));
        let llvm_array_type = llvm_type(&array_type).expect("array has an LLVM representation");
        let data = self.temp();
        let _ = writeln!(
            self.output,
            "  {data} = extractvalue {llvm_array_type} {array}, 0"
        );
        let length = self.temp();
        let _ = writeln!(
            self.output,
            "  {length} = extractvalue {llvm_array_type} {array}, 1"
        );

        self.module.uses_array_streams = true;
        self.module.uses_heap_strings = true;
        let buffer_slot = self.stack_slot("ptr");
        let size_slot = self.stack_slot("i64");
        let _ = writeln!(self.output, "  store ptr null, ptr {buffer_slot}");
        let _ = writeln!(self.output, "  store i64 0, ptr {size_slot}");
        let stream = self.temp();
        let _ = writeln!(
            self.output,
            "  {stream} = call ptr @open_memstream(ptr {buffer_slot}, ptr {size_slot})"
        );
        let stream_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {stream_failed} = icmp eq ptr {stream}, null"
        );
        let open_failed = self.label("interpolation.array.stream.failed");
        let opened = self.label("interpolation.array.stream.opened");
        let _ = writeln!(
            self.output,
            "  br i1 {stream_failed}, label %{open_failed}, label %{opened}"
        );
        self.terminated = true;
        self.start_block(&open_failed);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&opened);
        let opening = self.module.string_pointer("[");
        self.emit_array_stream_write(&stream, "%s", &[("ptr".to_owned(), opening)]);

        let preheader = self.current_label.clone();
        let condition_label = self.label("interpolation.array.condition");
        let body_label = self.label("interpolation.array.body");
        let end_label = self.label("interpolation.array.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let index = self.temp();
        let phi_insertion = self.output.len();
        let has_element = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_element} = icmp ult i64 {index}, {length}"
        );
        let _ = writeln!(
            self.output,
            "  br i1 {has_element}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        self.start_block(&body_label);
        let element_llvm_type = llvm_type(element_type).expect("array element has LLVM type");
        let element_pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_pointer} = getelementptr {element_llvm_type}, ptr {data}, i64 {index}"
        );
        let element_operand = self.temp();
        let _ = writeln!(
            self.output,
            "  {element_operand} = load {element_llvm_type}, ptr {element_pointer}"
        );
        let element = self.string_value(
            Value {
                type_: element_type.clone(),
                operand: element_operand,
            },
            span,
        )?;
        let first_element = self.temp();
        let _ = writeln!(self.output, "  {first_element} = icmp eq i64 {index}, 0");
        let separator = self.temp();
        let empty = self.module.string_pointer("");
        let comma = self.module.string_pointer(", ");
        let _ = writeln!(
            self.output,
            "  {separator} = select i1 {first_element}, ptr {empty}, ptr {comma}"
        );
        self.emit_array_stream_write(
            &stream,
            "%s%s",
            &[("ptr".to_owned(), separator), ("ptr".to_owned(), element)],
        );
        let index_next = self.temp();
        let _ = writeln!(self.output, "  {index_next} = add i64 {index}, 1");
        let body_end = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        let phis =
            format!("  {index} = phi i64 [ 0, %{preheader} ], [ {index_next}, %{body_end} ]\n");
        self.output.insert_str(phi_insertion, &phis);

        self.start_block(&end_label);
        let closing = self.module.string_pointer("]");
        self.emit_array_stream_write(&stream, "%s", &[("ptr".to_owned(), closing)]);
        let close_status = self.temp();
        let _ = writeln!(
            self.output,
            "  {close_status} = call i32 @fclose(ptr {stream})"
        );
        let close_failed = self.temp();
        let _ = writeln!(
            self.output,
            "  {close_failed} = icmp ne i32 {close_status}, 0"
        );
        let close_failure = self.label("interpolation.array.close.failed");
        let closed = self.label("interpolation.array.closed");
        let _ = writeln!(
            self.output,
            "  br i1 {close_failed}, label %{close_failure}, label %{closed}"
        );
        self.terminated = true;
        self.start_block(&close_failure);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&closed);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = load ptr, ptr {buffer_slot}");
        self.output
            .push_str(&format!("  call void @ashe_track_string(ptr {result})\n"));
        Some(result)
    }

    fn emit_array_stream_write(
        &mut self,
        stream: &str,
        format: &str,
        arguments: &[(String, String)],
    ) {
        let format_pointer = self.module.string_pointer(format);
        let arguments = arguments
            .iter()
            .map(|(type_, operand)| format!("{type_} {operand}"))
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if arguments.is_empty() {
            String::new()
        } else {
            format!(", {arguments}")
        };
        let status = self.temp();
        let _ = writeln!(
            self.output,
            "  {status} = call i32 (ptr, ptr, ...) @fprintf(ptr {stream}, ptr {format_pointer}{suffix})"
        );
        let failed = self.temp();
        let _ = writeln!(self.output, "  {failed} = icmp slt i32 {status}, 0");
        let failure = self.label("interpolation.array.write.failed");
        let success = self.label("interpolation.array.write.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure}, label %{success}"
        );
        self.terminated = true;
        self.start_block(&failure);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success);
    }

    fn optional_string_value(
        &mut self,
        optional: String,
        inner: &Type,
        span: Span,
    ) -> Option<String> {
        let optional_type = Type::Optional(Box::new(inner.clone()));
        let llvm_optional = llvm_type(&optional_type).expect("optional value has LLVM type");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {llvm_optional} {optional}, 0"
        );
        let some_label = self.label("interpolation.some");
        let none_label = self.label("interpolation.none");
        let merge_label = self.label("interpolation.optional.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;
        self.start_block(&some_label);
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {llvm_optional} {optional}, 1"
        );
        let some = self.string_value(
            Value {
                type_: inner.clone(),
                operand: payload,
            },
            span,
        )?;
        let some_block = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        self.start_block(&none_label);
        let nil = self.module.string_pointer("nil");
        let none_block = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;
        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi ptr [ {some}, %{some_block} ], [ {nil}, %{none_block} ]"
        );
        Some(result)
    }

    fn emit_asprintf(&mut self, format: &str, arguments: &[(String, String)]) -> String {
        self.module.uses_heap_strings = true;
        let format_pointer = self.module.string_pointer(format);
        let output_slot = self.stack_slot("ptr");
        let status = self.temp();
        let arguments = arguments
            .iter()
            .map(|(type_, operand)| format!("{type_} {operand}"))
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if arguments.is_empty() {
            String::new()
        } else {
            format!(", {arguments}")
        };
        let _ = writeln!(
            self.output,
            "  {status} = call i32 (ptr, ptr, ...) @asprintf(ptr {output_slot}, ptr {format_pointer}{suffix})"
        );
        let failed = self.temp();
        let _ = writeln!(self.output, "  {failed} = icmp slt i32 {status}, 0");
        let failure_label = self.label("string.allocation.failed");
        let success_label = self.label("string.allocation.ok");
        let _ = writeln!(
            self.output,
            "  br i1 {failed}, label %{failure_label}, label %{success_label}"
        );
        self.terminated = true;
        self.start_block(&failure_label);
        self.output
            .push_str("  call void @abort()\n  unreachable\n");
        self.terminated = true;
        self.start_block(&success_label);
        let result = self.temp();
        let _ = writeln!(self.output, "  {result} = load ptr, ptr {output_slot}");
        let _ = writeln!(self.output, "  call void @ashe_track_string(ptr {result})");
        result
    }

    fn emit_printf(&mut self, format: &str, type_: &str, operand: &str) {
        let format_pointer = self.module.string_pointer(format);
        let _ = writeln!(
            self.output,
            "  call i32 (ptr, ...) @printf(ptr {format_pointer}, {type_} {operand})"
        );
    }

    fn boolean_string_pointer(&mut self, value: &str) -> String {
        let true_pointer = self.module.string_pointer("true");
        let false_pointer = self.module.string_pointer("false");
        let pointer = self.temp();
        let _ = writeln!(
            self.output,
            "  {pointer} = select i1 {value}, ptr {true_pointer}, ptr {false_pointer}"
        );
        pointer
    }

    fn emit_if(
        &mut self,
        condition: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let condition_value = self.expression(condition);
        if condition_value.type_ != Type::Bool {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if condition must be Bool"),
                span,
            );
            return;
        }
        let then_label = self.label("if.then");
        let else_label = self.label("if.else");
        let merge_label = self.label("if.end");
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{then_label}, label %{else_label}",
            condition_value.operand
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    fn emit_if_let(
        &mut self,
        name: &str,
        optional: &Expression,
        then_body: &[Statement],
        else_body: Option<&[Statement]>,
        span: Span,
    ) {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("if let source is not optional"),
                span,
            );
            return;
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );
        let payload = self.temp();
        let _ = writeln!(
            self.output,
            "  {payload} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );

        let then_label = self.label("iflet.then");
        let else_label = self.label("iflet.else");
        let merge_label = self.label("iflet.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{then_label}, label %{else_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&then_label);
        let slot = self.stack_slot(&inner_llvm_type);
        let _ = writeln!(
            self.output,
            "  store {inner_llvm_type} {payload}, ptr {slot}"
        );
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: *inner_type.clone(),
                pointer: slot,
            },
        );
        for statement in then_body {
            self.statement(statement);
        }
        let then_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }

        self.locals = outer_locals.clone();
        self.start_block(&else_label);
        if let Some(else_body) = else_body {
            for statement in else_body {
                self.statement(statement);
            }
        }
        let else_terminated = self.terminated;
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{merge_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        if then_terminated && else_terminated {
            self.terminated = true;
        } else {
            self.start_block(&merge_label);
        }
    }

    fn nil_coalescing(
        &mut self,
        expression: &Expression,
        optional: &Expression,
        fallback: &Expression,
    ) -> Value {
        let optional_value = self.expression(optional);
        let Type::Optional(inner_type) = &optional_value.type_ else {
            self.report(
                CodegenErrorKind::UnsupportedExpression("nil coalescing source is not optional"),
                optional.span,
            );
            return Value {
                type_: expression.type_.clone(),
                operand: "undef".to_owned(),
            };
        };
        let optional_type =
            llvm_type(&optional_value.type_).expect("optional types have LLVM representation");
        let inner_llvm_type =
            llvm_type(inner_type).expect("optional payload type has LLVM representation");
        let has_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {has_value} = extractvalue {optional_type} {}, 0",
            optional_value.operand
        );

        let some_label = self.label("coalesce.some");
        let none_label = self.label("coalesce.none");
        let merge_label = self.label("coalesce.end");
        let _ = writeln!(
            self.output,
            "  br i1 {has_value}, label %{some_label}, label %{none_label}"
        );
        self.terminated = true;

        self.start_block(&some_label);
        let some_value = self.temp();
        let _ = writeln!(
            self.output,
            "  {some_value} = extractvalue {optional_type} {}, 1",
            optional_value.operand
        );
        let some_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&none_label);
        let fallback_value = self.expression(fallback);
        let fallback_predecessor = self.current_label.clone();
        let _ = writeln!(self.output, "  br label %{merge_label}");
        self.terminated = true;

        self.start_block(&merge_label);
        let result = self.temp();
        let _ = writeln!(
            self.output,
            "  {result} = phi {inner_llvm_type} [ {some_value}, %{some_predecessor} ], [ {}, %{fallback_predecessor} ]",
            fallback_value.operand
        );
        Value {
            type_: expression.type_.clone(),
            operand: result,
        }
    }

    fn emit_while(&mut self, condition: &Expression, body: &[Statement], _span: Span) {
        let condition_label = self.label("while.cond");
        let body_label = self.label("while.body");
        let end_label = self.label("while.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;
        self.start_block(&condition_label);
        let condition_value = self.expression(condition);
        let _ = writeln!(
            self.output,
            "  br i1 {}, label %{body_label}, label %{end_label}",
            condition_value.operand
        );
        self.terminated = true;
        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        for statement in body {
            self.statement(statement);
        }
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{condition_label}");
            self.terminated = true;
        }
        self.locals = outer_locals;
        self.start_block(&end_label);
    }

    fn emit_for_in_range(
        &mut self,
        name: &str,
        start: &Expression,
        end: &Expression,
        inclusive: bool,
        body: &[Statement],
        span: Span,
    ) {
        let start_value = self.expression(start);
        let end_value = self.expression(end);
        if start_value.type_ != Type::Int || end_value.type_ != Type::Int {
            self.report(
                CodegenErrorKind::UnsupportedExpression("range endpoints must be Int"),
                span,
            );
            return;
        }

        let induction_slot = self.stack_slot("i64");
        let _ = writeln!(
            self.output,
            "  store i64 {}, ptr {induction_slot}",
            start_value.operand
        );
        let condition_label = self.label("for.cond");
        let body_label = self.label("for.body");
        let next_label = self.label("for.next");
        let increment_label = self.label("for.increment");
        let end_label = self.label("for.end");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.start_block(&condition_label);
        let current = self.temp();
        let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
        let in_range = self.temp();
        let predicate = if inclusive { "sle" } else { "slt" };
        let _ = writeln!(
            self.output,
            "  {in_range} = icmp {predicate} i64 {current}, {}",
            end_value.operand
        );
        let _ = writeln!(
            self.output,
            "  br i1 {in_range}, label %{body_label}, label %{end_label}"
        );
        self.terminated = true;

        let outer_locals = self.locals.clone();
        self.start_block(&body_label);
        self.locals.insert(
            name.to_owned(),
            Local {
                type_: Type::Int,
                pointer: induction_slot.clone(),
            },
        );
        for statement in body {
            self.statement(statement);
        }
        if !self.terminated {
            let _ = writeln!(self.output, "  br label %{next_label}");
            self.terminated = true;
        }

        self.start_block(&next_label);
        if inclusive {
            let current = self.temp();
            let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
            let reached_end = self.temp();
            let _ = writeln!(
                self.output,
                "  {reached_end} = icmp eq i64 {current}, {}",
                end_value.operand
            );
            let _ = writeln!(
                self.output,
                "  br i1 {reached_end}, label %{end_label}, label %{increment_label}"
            );
            self.terminated = true;
        } else {
            let _ = writeln!(self.output, "  br label %{increment_label}");
            self.terminated = true;
        }

        self.start_block(&increment_label);
        let current = self.temp();
        let _ = writeln!(self.output, "  {current} = load i64, ptr {induction_slot}");
        let next = self.temp();
        let _ = writeln!(self.output, "  {next} = add i64 {current}, 1");
        let _ = writeln!(self.output, "  store i64 {next}, ptr {induction_slot}");
        let _ = writeln!(self.output, "  br label %{condition_label}");
        self.terminated = true;

        self.locals = outer_locals;
        self.start_block(&end_label);
    }

    fn temp(&mut self) -> String {
        let name = format!("%v{}", self.next_value);
        self.next_value += 1;
        name
    }

    fn stack_slot(&mut self, type_: &str) -> String {
        let slot = self.temp();
        self.allocas.push((slot.clone(), type_.to_owned()));
        slot
    }

    fn emit_entry_allocas(&mut self) {
        if self.allocas.is_empty() {
            return;
        }
        let insertion = self
            .output
            .find("entry:\n")
            .expect("function entry block is emitted")
            + "entry:\n".len();
        let mut declarations = String::new();
        for (slot, type_) in &self.allocas {
            let _ = writeln!(declarations, "  {slot} = alloca {type_}");
        }
        self.output.insert_str(insertion, &declarations);
    }

    fn label(&mut self, prefix: &str) -> String {
        let name = format!("{prefix}.{}", self.next_label);
        self.next_label += 1;
        name
    }

    fn start_block(&mut self, label: &str) {
        let _ = writeln!(self.output, "{label}:");
        self.current_label = label.to_owned();
        self.terminated = false;
    }

    fn report(&mut self, kind: CodegenErrorKind, span: Span) {
        self.module.errors.push(CodegenError { kind, span });
    }
}

fn llvm_type(type_: &Type) -> Option<String> {
    match type_ {
        Type::Int => Some("i64".to_owned()),
        Type::Float64 => Some("double".to_owned()),
        Type::Bool => Some("i1".to_owned()),
        Type::Char => Some("i32".to_owned()),
        Type::String => Some("ptr".to_owned()),
        Type::OverflowError
        | Type::DivisionError
        | Type::ConversionError
        | Type::BoundsError
        | Type::Error => Some("ptr".to_owned()),
        Type::Array(_) => Some("{ ptr, i64 }".to_owned()),
        Type::Tuple(elements) => Some(format!(
            "{{ {} }}",
            elements
                .iter()
                .map(llvm_type)
                .collect::<Option<Vec<_>>>()?
                .join(", ")
        )),
        Type::Unit => Some("void".to_owned()),
        Type::Optional(inner) => Some(format!("{{ i1, {} }}", llvm_type(inner)?)),
    }
}

fn function_return_type(function: &Function) -> String {
    callable_return_type(&function.return_type, &function.throws_type)
}

fn callable_return_type(return_type: &Type, throws_type: &Option<Type>) -> String {
    if throws_type.is_some() {
        format!("{{ i1, ptr, {} }}", abi_value_type(return_type))
    } else {
        llvm_type(return_type).unwrap_or_else(|| "void".to_owned())
    }
}

fn abi_value_type(type_: &Type) -> String {
    if type_ == &Type::Unit {
        "i8".to_owned()
    } else {
        llvm_type(type_).unwrap_or_else(|| "i8".to_owned())
    }
}

fn decode_string_literal(raw: &str) -> Option<String> {
    if !raw.starts_with('"') {
        return Some(raw.to_owned());
    }
    let content = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut output = String::new();
    let mut chars = content.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match chars.next()? {
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            '\\' => output.push('\\'),
            '"' => output.push('"'),
            // Interpolation must be parsed and type-checked before it can be emitted.
            '(' => return None,
            _ => return None,
        }
    }
    Some(output)
}

fn llvm_bytes(bytes: &str) -> String {
    let mut output = String::new();
    for byte in bytes.bytes().chain(std::iter::once(0)) {
        if (0x20..=0x7e).contains(&byte) && byte != b'"' && byte != b'\\' {
            output.push(byte as char);
        } else {
            let _ = write!(output, "\\{byte:02X}");
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use ashe_ir::{Expression, ExpressionKind, Function, Program, Statement, Type};

    use super::emit;
    use ashe_ir::Span;

    fn span() -> Span {
        Span { start: 0, end: 0 }
    }

    #[test]
    fn emits_printable_strings_and_float_literals() {
        let program = Program {
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![
                    Statement::Expression(Expression {
                        kind: ExpressionKind::Call {
                            function: "print".to_owned(),
                            arguments: vec![Expression {
                                kind: ExpressionKind::StringLiteral("\"Hello, Ashe!\"".to_owned()),
                                type_: Type::String,
                                span: span(),
                            }],
                        },
                        type_: Type::Unit,
                        span: span(),
                    }),
                    Statement::Expression(Expression {
                        kind: ExpressionKind::Call {
                            function: "print".to_owned(),
                            arguments: vec![Expression {
                                kind: ExpressionKind::FloatLiteral("0.1".to_owned()),
                                type_: Type::Float64,
                                span: span(),
                            }],
                        },
                        type_: Type::Unit,
                        span: span(),
                    }),
                ],
                span: span(),
            }],
        };
        let llvm = emit(&program).expect("valid module emits");
        assert_eq!(emit(&program).expect("same module emits again"), llvm);
        assert!(llvm.contains("@printf(ptr @.ashe.str."));
        assert!(llvm.contains("0x3FB999999999999A"));
        assert!(llvm.contains("define i32 @main()"));
    }

    #[test]
    fn hoists_loop_body_slots_into_the_function_entry_block() {
        let program = Program {
            functions: vec![Function {
                name: "main".to_owned(),
                parameters: vec![],
                return_type: Type::Unit,
                throws_type: None,
                body: vec![Statement::While {
                    condition: Expression {
                        kind: ExpressionKind::BooleanLiteral(true),
                        type_: Type::Bool,
                        span: span(),
                    },
                    body: vec![Statement::Binding {
                        name: "iterationValue".to_owned(),
                        mutable: false,
                        type_: Type::Int,
                        value: Expression {
                            kind: ExpressionKind::IntegerLiteral("1".to_owned()),
                            type_: Type::Int,
                            span: span(),
                        },
                        span: span(),
                    }],
                    span: span(),
                }],
                span: span(),
            }],
        };
        let llvm = emit(&program).expect("valid loop emits");
        let entry_alloca = llvm.find("entry:\n  %v0 = alloca i64").unwrap();
        let loop_body = llvm.find("while.body.1:").unwrap();
        assert!(entry_alloca < loop_body);
        assert!(llvm[loop_body..].contains("store i64 1, ptr %v0"));
    }
}
