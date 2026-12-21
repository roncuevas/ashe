# S2 — IR, LLVM y seguridad de memoria

## Alcance y conclusión

Auditoría finita del camino `AST → análisis semántico → typed IR → ownership lowering → LLVM IR → Clang → ejecutable`, sobre `main` en `78f3987b4d0663d6f8126065bdaad7ef45280c1d` (2026-12-21). No se cambiaron código, gramática, ABI, runtime ni semántica.

**Resultado:** no se confirmó un defecto nuevo de S2 que permita a un programa Ashe aceptado por el compilador acceder a memoria liberada, liberar dos veces, perder ownership, leer un valor sin inicializar o destruir prematuramente un frame dentro de las rutas ejercitadas. Esto es evidencia acotada, no una demostración general de memory safety.

**En el baseline inicial S2 no recibía GO end-to-end** porque `main` aún no contenía S1-001. Esa dependencia ya se revalidó tras la integración de #38; véase la sección «Revalidación después de integrar S1-001». La recomendación actual es GO técnico limitado para las rutas probadas y las fronteras explícitas de este informe.

## Contratos por etapa

| Etapa | Ubicación y mecanismo | Contrato revisado | Evidencia / límite |
|---|---|---|---|
| Análisis semántico | `crates/ashe-semantics/src/move_analysis.rs`; análisis de tipos y ownership en `crates/ashe-semantics/src/analyzer/` | Rechaza usos posteriores a move y movimientos incompatibles con préstamos según el subconjunto soportado; entrega spans de transferencia a lowering. | Las reglas dependen del análisis actual, no de una prueba general de lifetimes. S1-001 está corregido en #38 pero no está en este `main`. |
| Typed IR | `crates/ashe-ir/src/lib.rs` (`Expression.ownership`, `ExpressionKind::Move/Retain`, `Statement::Drop`, `DropBinding`) | Representa valores prestados/propietarios, transferencias, drops, tipos y rutas de error explícitas. | No contiene un estado general de inicialización ni lifetimes/loans como datos de flujo. |
| Ownership lowering | `crates/ashe-ir/src/lower.rs:20-194`; `crates/ashe-ir/src/ownership.rs:25-467`; `ownership/drop_helpers.rs:1-245`; `ownership/retains.rs:3-212` | Inserta drops en salida de scopes y rutas de `return`, `throw`, `break`, `continue`, ramas, bucles y `catch`; anota limpieza en propagación `try`; conserva el valor de retorno y emite cleanup después de evaluarlo. `insert_array_retains` retiene agregados prestados cuando pasan a un contexto propietario. | Es un pase estructural de lowering, no un verificador independiente que vuelva a demostrar cada propiedad después de transformar el IR. |
| Temporales y calls | `crates/ashe-codegen-llvm/src/function_temporaries.rs:28-193`; `function_calls.rs`; `function_expressions.rs` | Los temporales propietarios se marcan `Pending`, `Dropped` o `Transferred`; fin de scope reporta temporales pendientes y un segundo consumo. Las llamadas liberan o transfieren temporales de argumentos según el IR. | El chequeo detecta omisiones durante codegen; no prueba por sí solo que el IR de entrada sea semánticamente válido. |
| Destrucción de agregados | `crates/ashe-codegen-llvm/src/module_emitter.rs:156-298`; `function_core.rs:140-287` | Drop/retain glue recorre String, Array, Optional, Tuple, Struct y el payload activo de Enum. Los drops de bindings usan flags de vida para bindings movidos o destruidos en rutas distintas. | La revisión no prueba tipos o estructuras creados manualmente fuera del pipeline validado. |
| Arrays y tamaños | `function_arrays.rs:4-210`, `function_array_append.rs:4-374`, `function_array_access.rs:4-490`; `runtime.rs` | Longitudes y accesos se comprueban; asignaciones de arrays usan intrinsics de overflow para multiplicación y tamaño total; CoW retiene elementos gestionados al copiar almacenamiento compartido. | `malloc` fallido y tamaños imposibles siguen la ruta fatal `abort`; no son errores recuperables. GEPs examinados no usan `inbounds`. |
| Coroutines | `function_async.rs`, `function_async_taskgroup.rs`, `async_runtime.rs`, `function_move_tracking.rs` | Future/frame son almacenamiento gestionado. La raíz de ownership conserva y destruye frames por las rutas cubiertas; frames suspendidos mantienen valores vivos a través de suspensión. | Es el executor CPU-only existente. No valida proveedores externos, callbacks retenidos ni seguridad multihilo; IO1 no se incluye aquí. |
| LLVM / Clang | `crates/ashe-codegen-llvm/src/lib.rs:80-...`; `ashe build` y tests CLI | Codegen recibe typed IR y devuelve errores de codegen; Clang valida el LLVM emitido al compilar consumidores. | `emit(&Program)` es una API Rust pública del crate y no valida un IR arbitrario como un verificador. El contrato de seguridad de código fuente Ashe se apoya en `analyze` y `lower`; clientes Rust que construyan IR directamente quedan fuera de esa garantía. |

## Matriz finita existente y resultado

Se reutilizaron tests que cruzan compilador, codegen y consumidor nativo. No se añadió un duplicado porque no se observó una clase de ruta sin representación en esta matriz.

| Clase | Casos existentes revisados/ejecutados | Resultado |
|---|---|---|
| Borrow/own/copy y transferencias | `runtime_ownership`: retorno desde préstamo compartido, transferencia de parámetros `own`, argumentos que fallan posteriormente y agregados gestionados. | Pasa en el baseline salvo que S1-001 no está integrado; sus reproducciones pertenecen a #38, no se reinterpretan como S2. |
| Agregados gestionados | Tuplas, structs, enums, Optional, `Array<String>`, CoW, reemplazo de bindings/campos y elementos descartados. | Consumidores nativos y pruebas de lowering/codegen pasan. |
| Temporales y orden de evaluación | Temporales en argumentos, bases temporales de subscripts, temporales de impresión/interpolación y construcción de agregados seguida de error. | Pasa; pruebas de sanitizadores que usan `assert_sanitized_execution` validan salida y contador de allocations Ashe. |
| Control de flujo y errores | `return`, `throw`, `try`, `do/catch` anidados, `break`, `continue`, scopes de loops y cleanup tras error. | Pasa en tests existentes de ownership, arrays y errors. |
| Async y frames | Capturas CoW, `await`, retorno de resultado, cancelación cooperativa, cleanup de frames y propagación/captura de error hijo. | Pasa con Clang 22. No se extrapola a IO1 ni callbacks externos. |
| Bounds/layout | Accesos ordinarios inválidos, `checkedAt`, tipos de elemento demasiado grandes y tamaños de array comprobados. | Pasa; ninguna instrucción `inbounds`, `nsw` o `nuw` se encontró en las rutas revisadas. |
| Debug / Release | Helpers existentes compilan y ejecutan LLVM generado en `-O0` y `-O2` con ASan/UBSan. | Pasa en macOS ARM64 con Clang 22. El código Rust del compilador no está instrumentado por esos helpers. |

### Pruebas ejecutadas

- `cargo test -p ashe-ir -p ashe-codegen-llvm`: 39 pasaron.
- `PATH=/opt/homebrew/opt/llvm@22/bin:$PATH cargo test -p ashe-cli --test runtime_ownership --test array_ownership --test async_capture_ownership --test async_frame_liveness --test async_frontend --test async_child_errors`: 77 pasaron en seis suites; consumidores Ashe reales.
- `PATH=/opt/homebrew/opt/llvm@22/bin:$PATH cargo test --workspace`: 505 pasaron en 46 suites.
- `PATH=/opt/homebrew/opt/llvm@22/bin:$PATH cargo clippy --workspace --all-targets -- -D warnings`: sin problemas.
- `cargo fmt --all -- --check` y `git diff --check`: pasan.
- CI de `main` en el SHA auditado: [Fedora 44 CI, run 50590261557](https://github.com/roncuevas/Ashe/actions/runs/50590261557) pasó; [lexer, parser y package-manifest fuzzers, run 50590261561](https://github.com/roncuevas/Ashe/actions/runs/50590261561) pasaron. Estos fuzzers no son fuzzing semántico de ownership.

Toolchain local: macOS ARM64, Apple Clang 21.0.0 (build `clang-2100.5.3.3`) por defecto; Clang 22 estaba instalado en `/opt/homebrew/opt/llvm@22/bin` y se seleccionó explícitamente. El intento con Apple Clang 21 falló al validar `llvm.coro.end` en la prueba async; no se atribuye a Ashe porque esa versión no está soportada. ASan/UBSan instrumentó LLVM generado y el consumidor nativo en los helpers indicados; el compilador Rust no quedó instrumentado. En macOS no se activa LeakSanitizer; las pruebas que usan el tracker de allocations comprueban las allocations registradas por Ashe, no todas las asignaciones del proceso.

No se midió rendimiento: no se cambió código y no hay comparación antes/después atribuible a una corrección S2. Los benchmark fixtures existentes no sustituyen una medición específica de memoria de estas rutas.

## Hallazgos y clasificación

| Clasificación | Hallazgo | Ubicación / evidencia | Impacto y acción |
|---|---|---|---|
| Garantía respaldada para rutas probadas | Los temporales gestionados no pueden salir de su scope de codegen pendientes sin un `OwnershipInvariant`; drop glue es recursivo por el tipo. | `function_temporaries.rs:88-...`, `module_emitter.rs:171-...`; workspace y consumidores nativos pasan. | Sin corrección requerida para esta evidencia. El chequeo es de temporales/codegen, no verificador completo de IR. |
| Riesgo potencial / frontera de API | Tipos `Program`/IR y `emit(&Program)` permiten que un cliente Rust cree IR sin pasar por análisis/lowering. | `ashe-ir/src/lib.rs`; `ashe-codegen-llvm/src/lib.rs:80-...`. No se reprodujo acceso inválido desde una fuente Ashe. | Mantener fuera del claim de seguridad de fuente Ashe. Si se promete una API segura de construcción/emisión de IR a terceros, definir y probar su precondición o añadir una validación específica antes de ampliar esa promesa. No implementar un verificador ahora sin ese contrato y un caso reproducible. |
| Limitación conocida | RC de String/Array no son atómicos; callbacks externos y múltiples hilos no están habilitados por este slice. | `MEMORY_MODEL.md`, runtime y estado de v0.9. | No compartir esos valores entre hilos. No se atribuye a S2 ni se propone atomizar RC globalmente. |
| Dependencia cerrada para este gate | S1-001 se integró antes de repetir la matriz S2. | PR #38 integrado en `388a264592b710f5ba1dccacaaf05d7987c2b43b`; las seis suites enfocadas y el workspace pasaron en ese SHA. | No se atribuye S1-001 como hallazgo nuevo de S2. |

No se confirmó un defecto S2. No se ejecutó TSan porque este baseline no contiene un camino de ejecución concurrente externo soportado por S2; no se ejecutó fuzzing semántico porque los fuzzers configurados cubren lexer/parser/manifiesto y no existe un generador de programas con oráculo de ownership validado.

## Evaluación de verificador IR

**A. Reforzar checks existentes:** ya hay validación de layout y tamaños, errores de lowering/codegen, ownership explícito en IR y disposición obligatoria de temporales. Extender assertions no añade coste al ejecutable y es la alternativa apropiada cuando aparece una clase concreta que pueda expresarse localmente.

**B. Añadir un verificador IR:** podría comprobar formas y obligaciones del IR después del lowering, pero el IR actual no representa estado de inicialización, lifetime ni flujo de ownership como un sistema de estados completo. Un verificador que intentara probar esas propiedades necesitaría una semántica de CFG nueva y duplicaría parte del analizador/lowering. No existe un fallo reproducible que justifique ese coste. **Recomendación: no implementar B en S2 actual.** Reabrir solo ante un reproducer donde IR producido por `analyze → lower` viole una invariante o ante una decisión explícita de soportar construcción segura de IR arbitrario desde Rust.

## Criterios para revisar GO técnico limitado de S2

1. Integrar S1-001 mediante su autorización de merge y confirmar el SHA nuevo de `main`.
2. Repetir el workspace, las seis suites enfocadas, Clippy, formato y validación Fedora en ese SHA; conservar consumidores nativos y Debug/Release ASan/UBSan sobre LLVM generado.
3. No tener regresiones reproducibles en transferencias, drops, errores, arrays, capturas o frames dentro del subconjunto soportado.
4. Mantener explícitos los límites: Rust-built malformed IR, FFI arbitrario, RC no atómico, callbacks externos y seguridad multihilo no quedan cubiertos por S2.

## Revalidación después de integrar S1-001

PR #38 se integró con squash en `main` como `388a264592b710f5ba1dccacaaf05d7987c2b43b`. Se repitió la evidencia sobre ese SHA:

- Las seis suites de consumidores Ashe (`runtime_ownership`, `array_ownership`, `async_capture_ownership`, `async_frame_liveness`, `async_frontend`, `async_child_errors`): **77 pasaron**.
- `cargo test --workspace`: **516 pasaron en 47 suites**.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` y `git diff --check`: pasaron.
- La suite ejecuta los helpers ASan/UBSan sobre LLVM generado en `-O0` y `-O2`; el Rust del compilador no está instrumentado.
- [Fedora 44 CI, run 50857038404](https://github.com/roncuevas/Ashe/actions/runs/50857038404) y [lexer, parser y package-manifest fuzzers, run 50857038448](https://github.com/roncuevas/Ashe/actions/runs/50857038448) pasaron sobre `388a264…`.

La actualización del branch de este PR cambia solo la base documental; no añade código ni cambia pruebas. Mantener las limitaciones registradas arriba.

**Recomendación: GO técnico limitado de S2** para el pipeline validado de fuentes Ashe, los tipos/rutas cubiertos y las plataformas/instrumentación indicadas. No equivale a seguridad general de Ashe ni cubre IR arbitrario construido desde Rust, FFI arbitraria, callbacks externos tardíos, reference counts entre hilos o todos los posibles estados de programa. No se midió rendimiento porque no hubo cambios funcionales.
