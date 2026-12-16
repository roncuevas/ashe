# Ashe — Engineering guidelines and preventive checklist

**Destinatario:** Codex y agentes de desarrollo de Ashe.  
**Propósito:** evitar problemas recurrentes de Swift, Rust, Ruby, Mojo, Julia y Python mediante decisiones verificables, sin sacrificar seguridad, legibilidad, rendimiento ni productividad.  
**Estado:** política de ingeniería incorporada por instrucción del propietario. No modifica por sí sola la gramática, ABI, alcance de una versión o decisiones ya confirmadas.
**Contexto revisado:** `main` de `roncuevas/Ashe`, commit `c3d647e6c96ea04cb9dccd0570437f31c8c488da`; v0.1 cerrada con GO, v0.2 en progreso. Verificar el checkout real antes de ejecutar tareas.

## 0. Instrucciones de integración (primera tarea)

- [x] Leer `AGENTS.md`, `docs/STATUS.md`, `docs/ROADMAP.md`, `docs/release-gates.md`, checklist y reporte de la versión activa.
- [x] Leer `docs/AGENT_OPTIMIZATION.md`, `docs/AI_NATIVE_DESIGN.md`, `docs/reuse-decisions.md`, `docs/OWNERSHIP_AUDIT.md` y los documentos técnicos pertinentes.
- [x] Contrastar este documento con decisiones confirmadas y código existente; el resultado está en [`ENGINEERING_GUIDELINES_AUDIT.md`](ENGINEERING_GUIDELINES_AUDIT.md).
- [x] Guardar la guía y su referencia permanente en `AGENTS.md`, integrando las reglas existentes.
- [x] Mantener una lista finita de acciones por versión sin copiar todos los objetivos futuros al checklist activo; ver el mapeo por etapa en [`ROADMAP.md`](ROADMAP.md).
- [x] Preservar el GO de v0.1 salvo defecto demostrado en un camino soportado o invalidación de evidencia. GO, etiqueta y publicación siguen siendo decisiones distintas.
- [x] No cambiar sintaxis, API pública, garantías, dependencias relevantes ni presupuesto de rendimiento.

## 1. Restricciones que deben preservarse

Ashe busca compilación nativa con Rust como implementación y LLVM como backend, frontend e IR independientes, soporte macOS ARM64 y Fedora, seguridad de memoria sin GC de trazado y experiencia de desarrollo clara. No prometer aún un borrow checker completo ni rendimiento superior a otros lenguajes.

- `const` y `var`, incluido `if const`; no reintroducir `let` como alias.
- Argument Labels: preservar la semántica vigente, incluidas las reglas confirmadas de etiquetas predeterminadas, `_`, nombres externos e internos. No asumir que son idénticas a Swift.
- Operadores simbólicos y textuales: característica intencional. Mantener equivalencia de precedencia, asociatividad, evaluación (incluido cortocircuito), diagnósticos y código generado. No eliminar variantes por redundancia. Nuevos nombres requieren aprobación.
- Aritmética ordinaria e indexación ordinaria seguras con trap en Debug y Release; constantes inválidas diagnosticadas en compilación. Operaciones `checkedAdd`, `checkedSubtract`, `checkedMultiply`, `checkedDivide` y `checkedAt` devuelven Result en su alcance soportado. Preservar distinción entre divisor cero y cociente no representable; wrapping/saturating explícitos para suma, resta y multiplicación. `try` no convierte traps en errores recuperables.
- Ownership: mantener las decisiones de diseño `own`, `borrow`, `borrow mutable`, `copy` según su alcance confirmado; no equiparar `copy` a CoW universal. La seguridad no se delega a LLVM ni a sanitizadores.
- El registro global de asignaciones es instrumentación de prueba, no respaldo en producción. No reintroducir barridos al terminar para ocultar fugas.
- No imponer complejidad al usuario simplemente para simplificar el compilador. No agregar magia que dificulte predecir el comportamiento.

## 2. Problemas de referencia y acciones concretas

Los problemas de referencia son tendencias cualitativas de la investigación previa; no son un ranking estadístico ni implican que cada versión actual de esos lenguajes conserve todos los problemas. Las propuestas técnicas de abajo deben validarse en Ashe, no copiarse automáticamente.

### 2.1. Compilación e inferencia — Swift y Rust

**Riesgo:** resolución combinatoria de restricciones, sobrecargas y genéricos; recompilación innecesaria; crecimiento de RAM, caché y tamaño de binarios.

**Qué hacer y cómo:**
1. Instrumentar tiempos y memoria del lexer, parser, semántica, lowering, emisión LLVM y Clang/linker por separado. Distinguir compilación de Ashe (Cargo) de compilación de programas Ashe.
2. Crear fixtures crecientes: expresiones profundas, cadenas de llamadas, tipos anidados, genéricos y protocolos. Cuando exista overload resolution, añadir candidatos ambiguos y combinaciones adversariales. Medir N, 2N, 4N con las mismas condiciones; identificar crecimiento anormal antes de optimizar.
3. Reutilizar tipos y resultados de consultas semánticas únicamente si las claves incluyen identidad y contexto necesarios. Evitar búsqueda ilimitada; si se agota un límite de trabajo documentado, emitir diagnóstico determinista y accionable, nunca seleccionar una solución arbitraria.
4. Canonicalizar instanciaciones genéricas por identidad de declaración y argumentos de tipo normalizados. Reutilizar instancias equivalentes; detectar ciclos y crecimiento estructural no acotado. Mantener monomorfización como diseño actual donde aplique, no imponer otra estrategia sin evidencia.
5. Cuando el roadmap autorice módulos e incrementalidad: construir grafo de dependencias, huellas de interfaces/implementaciones, claves con fuente, dependencias, versión del compilador, target, flags y opciones relevantes. Invalidar exactamente lo necesario, con estrategia conservadora cuando falte evidencia. Usar escrituras atómicas y recuperación de caché corrupta. Nunca aceptar un artefacto incompatible.
6. Paralelizar tareas independientes solo cuando las mediciones lo justifiquen; ordenar resultados y diagnósticos de forma estable, limitar jobs/RAM, conservar compilación reproducible. Reutilizar optimizaciones LLVM y no duplicar passes sin perfilado.

**Checklist de aceptación:**
- [ ] Medir baseline por fase, cold/warm/no-op y cambio local; registrar p50/p95, pico RSS, tamaño de binario y caché donde aplique.
- [ ] Fixtures crecientes y negativos reproducen resultados; no hay hangs ni pánicos por entrada inválida conocida.
- [ ] Instancias genéricas equivalentes se reutilizan; recursión inválida se rechaza con diagnóstico.
- [ ] Las optimizaciones preservan salida, diagnósticos y semántica Debug/Release.
- [ ] Cuando exista caché: cambio de cuerpo/interfaz/dependencia/flags/target invalida correctamente; corrupción provoca reconstrucción segura.
- [ ] Comparar con baseline de versión anterior en host/toolchain equivalente; explicar regresiones materiales. Umbrales numéricos son propuesta hasta aprobación.

### 2.2. Ownership y memoria — Rust, Swift, Mojo

**Riesgo:** anotaciones excesivas, use-after-free, double free, fugas, copias accidentales, ciclos de referencias compartidas, mensajes difíciles.

**Qué hacer y cómo:**
1. Preservar gestor central de temporales, verificador de invariantes y drop glue existentes. Auditar los cambios en typed IR y backend, no agregar liberaciones dispersas por intuición.
2. En v0.3 definir una tabla normativa: propietario, movimiento, préstamo compartido/exclusivo, reborrow, fin de préstamo, escape, retorno, copia y destrucción; aclarar defaults y lifetimes inferidos. Para cada operación indicar qué se acepta y qué se rechaza. No implementar reglas no aprobadas.
3. Diseñar análisis de flujo de control para seguir estados de valores y préstamos en ramas, merges y loops; estudiar análisis de movimientos y borrow checking de Rust y ownership de Swift SIL. Reutilizar IR actual; migrar por slices, no reescribir por defecto. Separar propiedad de exclusividad y mutabilidad. Inferir préstamos/lifetimes solo cuando sea demostrablemente correcto; no insertar copias o extends de lifetime silenciosos para silenciar errores.
4. Garantizar que cada valor administrado se libere exactamente una vez por obligación de propiedad o se transfiera a un propietario válido. Tratar error, return, break, continue, cortocircuito y construcción parcial. En traps documentar terminación y garantías; no exigir cleanup normal en un abort fatal.
5. Mantener CoW como optimización de semántica de valor donde corresponda: copia lógica independiente, detach antes de mutar si compartido, crecimiento seguro, aliasing y autoasignación. Medir retenciones, releases, allocations y bytes copiados. No usar reference counting para todo por defecto.
6. Antes de introducir clases, definir referencias fuertes/débiles, ciclos, destrucción y acceso concurrente. Antes de enviar valores a threads, definir qué tipos son transferibles o compartibles y cuándo los refcounts deben ser atómicos. No asumir que el conteo no atómico existente es thread-safe.
7. Aislar fronteras C/FFI; documentar propietario, allocator/deallocator, tamaño/alineación, lifetime, codificación, error y unwinding. Evitar `unsafe` Rust innecesario.

**Checklist de aceptación:**
- [ ] Matriz finita actualizada por tipo y clase de flujo afectada; reutilizar `docs/OWNERSHIP_AUDIT.md`.
- [ ] Verificador detecta temporales vivos sin liberación/transferencia, con pruebas negativas de IR/codegen.
- [ ] Pruebas de movimientos, préstamos compatibles/incompatibles, retornos y escapes (v0.3 según alcance).
- [ ] Pruebas de CoW: copia, detach, autoasignación, agregados anidados y mutación repetida.
- [ ] ASan/UBSan en código generado en Debug y Release para casos representativos; comprobación de allocations antes de cleanup; sin registro de producción. Complementar con LSan/Valgrind si plataforma y necesidad lo justifican.
- [ ] FFI/unsafe auditados cuando cambien; diagnósticos explican origen, uso conflictivo y posible corrección.
- [ ] No hay defecto conocido de memoria en el subconjunto prometido. No afirmar ausencia absoluta de bugs ni usar cobertura hipotética infinita como gate.

### 2.3. Semántica predecible — Ruby, Python, Swift

**Riesgo:** magia dinámica, conversiones implícitas, reglas contradictorias, comportamiento diferente según perfil, errores tardíos.

**Qué hacer y cómo:**
1. Mantener tabla normativa para operadores, precedencia, asociatividad, orden de evaluación, cortocircuito, conversiones, igualdad, aliasing y errores. Registrar qué comportamientos son estáticos, dinámicos, traps o recuperables.
2. Normalizar operadores textuales y simbólicos a tokens/IR equivalentes donde proceda, conservando lexema/span original para diagnósticos y formatter. Evitar que palabras reservadas coincidan parcialmente con identificadores. No cambiar nombres confirmados sin aprobación.
3. Conservar `Result`/throws según semántica vigente; verificar tipos de errores y sus payloads. No introducir conversiones silenciosas con pérdida ni fallback dinámico al fallar inferencia.
4. Definir reglas de overload, protocolos, genéricos y resolución de nombres antes de ampliarlas. Detectar ambigüedad en lugar de elegir según orden arbitrario. Evaluar el costo de cada nueva forma sintáctica; alias de operadores son excepción deliberada y no justifican multiplicar variantes en otras áreas.
5. No agregar monkey patching global, reflexión o macros con efectos ocultos sin diseño explícito. Cuando exista metaprogramación, exigir límites de expansión, higiene y reproducibilidad.

**Checklist de aceptación:**
- [ ] Cada regla nueva tiene ejemplos válidos e inválidos y una referencia normativa.
- [ ] Alias equivalentes pasan pruebas de precedencia, cortocircuito y evaluación de operandos exactamente una vez.
- [ ] Casos límite numéricos: min/max, cero, overflow, signed/unsigned cuando soportados, conversiones y bounds; traps equivalentes en perfiles.
- [ ] Pattern matching comprueba exhaustividad y payloads, índices de tuplas y mutabilidad; no leer payloads inactivos.
- [ ] `ashe check` y build comparten validación semántica/IR; no prometer que check valida linkeo externo.
- [ ] Ejemplos completos se ejecutan en CI; fragmentos y propuestas se identifican.

### 2.4. Concurrencia — Swift, Rust, Python, Ruby (v0.4)

**Riesgo:** runtimes incompatibles, bloqueo global, tareas huérfanas, carreras, deadlocks, cancelación impredecible y async que obliga a reorganizar toda la aplicación.

**Qué hacer y cómo:**
1. Definir antes de implementar un modelo oficial de concurrencia estructurada: parent/child, join, propagación de errores, cancelación cooperativa, cleanup y reglas de tareas detached. Especificar qué bloquea, suspende o migra de thread.
2. Diseñar `async/await`, actores, threads y paralelismo como piezas coherentes, sin asumir que son intercambiables. Definir aislamiento, reentrancia de actores, transferibilidad de valores y préstamos a través de suspensión. Evitar préstamos mutables incompatibles; no prometer ausencia de deadlocks.
3. Investigar runtimes abiertos maduros (p. ej. Tokio, implementaciones Swift/Rust) y comprobar licencia, ABI, plataformas, costo y encaje; no obligar a proyectos a elegir runtime para tareas básicas. No importar directamente APIs de Rust a Ashe sin ABI/adaptación válida.
4. Definir backpressure, límites de cola, fairness y operaciones bloqueantes. Diseñar pruebas con scheduler controlado cuando sea viable; usar ThreadSanitizer en objetivos soportados y pruebas repetibles de cancelación/carreras.

**Checklist de aceptación de la etapa:**
- [ ] Especificación de aislamiento, tareas, cancelación, errores y límites de recursos aprobada.
- [ ] Casos aceptados/rechazados al cruzar threads y `await`.
- [ ] No se fugan tareas/recursos en success/error/cancel; comportamiento de tareas detached explícito.
- [ ] Estrés de actores, mensajes, backpressure y bloqueo documentado; sanitizadores aplicables.
- [ ] Benchmarks de throughput, latencia y memoria; no GIL de ejecución nativa por diseño, sin afirmar lock-free universal.

### 2.5. Latencia y rendimiento nativo — Julia, Mojo, Python, Rust

**Riesgo:** arranque costoso, precompilación opaca, rendimiento dependiente de anotaciones accidentales, optimización solo de microbenchmarks, artefactos enormes.

**Qué hacer y cómo:**
1. Mantener AOT nativo como camino principal y medir arranque del binario por separado de `ashe run` (aclarar si incluye build). Evitar JIT o precompilación oculta sin necesidad demostrada.
2. Medir programas equivalentes: aritmética checked, arrays/CoW, strings, agregados, genéricos y, en etapas futuras, JSON/HTTP, tareas y proyectos multifile. Verificar salida y política de overflow equivalentes; no comparar debug de uno con release de otro.
3. Perfilar primero (LLVM IR, herramientas del host, counters donde disponibles), luego optimizar allocations, copias, refcounts o layout. No sacrificar checks de seguridad; eliminar checks solo mediante prueba válida.
4. Medir binario con/sin símbolos por separado, no esconder dependencias dinámicas o costo de inicialización. LTO/PGO son opciones futuras con tradeoffs de tiempo de build y requieren evidencia.
5. Documentar configuración exacta (CPU, OS, nativo/emulado, compilador, flags, commit, inputs, hashes, muestras, warmups, caché, métrica). Reutilizar harness y scripts existentes, no crear otro sin necesidad.

**Checklist:**
- [ ] Check/build/run y Cargo build medidos por separado con definición explícita.
- [ ] p50/p95, RSS, tamaño binario y, si corresponde, cache/allocations.
- [ ] Baselines reproducibles por host; no mezclar Docker emulado y hardware físico.
- [ ] Comparaciones funcionalmente equivalentes y datos crudos disponibles.
- [ ] Regresiones medidas, explicadas y aceptadas si procede; no inventar objetivos absolutos de ms ni afirmar superioridad general.

### 2.6. Paquetes, herramientas y distribución — Python, Ruby, Julia, Rust (v0.5)

**Riesgo:** fragmentación, entornos no reproducibles, conflictos, lockfiles enormes, scripts inesperados, dificultad de instalación.

**Qué hacer y cómo:**
1. Definir manifiesto Ashe y lockfile determinista con fuentes/identidades inequívocas, versiones y hashes. Reutilizar algoritmos o librerías de resolución existentes (p. ej. PubGrub si encaja); documentar incompatibilidades y licencias antes de añadir dependencias. Evitar ejecutar código del manifiesto arbitrariamente.
2. Resolver dependencias con un comando oficial y diagnósticos de conflictos que expliquen la cadena de restricciones. Distinguir resolver, descargar, construir, instalar y publicar. Soportar offline/locked cuando esté especificado; no mutar lockfile en modo locked.
3. Diseñar caché compartida con aislamiento por versión/target, integridad y comandos de inspección/limpieza (p. ej. `ashe clean`, `ashe doctor`, nombres sujetos a aprobación). Evitar duplicar artefactos si no es necesario.
4. Evolucionar CLI existente de manera consistente (`check`, `build`, `run`; futuros `test`, `fmt`, `lint`, `doc`, `bench`, gestión de paquetes). Separar lógica reutilizable de interfaz. No crear todos los comandos como placeholders.
5. Desarrollar formatter idempotente que preserve estilo de operadores elegido, comentarios y semántica. LSP debe reutilizar frontend, diagnósticos e índices, aceptar documentos incompletos sin panic, soportar cancelación e invalidación.
6. Preparar artefactos por target con versionado, checksums, licencias y dependencias documentadas; instalación limpia y offline donde proceda. No confundir build de `.crate` locales con publicación en registro.

**Checklist:**
- [ ] Resolución y lock reproducibles; conflictos y ciclos diagnosticados; prueba de offline/locked y checksum inválido.
- [ ] Caché con límites/limpieza y reconstrucción segura.
- [ ] `fmt(fmt(x)) == fmt(x)` y código antes/después tiene semántica equivalente; no imponer alias textuales o simbólicos.
- [ ] LSP reutiliza compilador y maneja cambios incrementales/cancelación; pruebas de diagnósticos y completado en alcance.
- [ ] Instalación limpia, versión, ejecución y desinstalación documentadas; licencias/avisos y artefactos comprobados.
- [ ] No publicar ni etiquetar sin autorización explícita.

### 2.7. Estabilidad, depuración e interoperabilidad — Mojo, Swift, Julia

**Riesgo:** APIs cambiantes, tooling desactualizado, promesas de compatibilidad irreales, errores de ABI y ownership.

**Qué hacer y cómo:**
1. Separar experimental/provisional/confirmado/estable. Anotar cambios de gramática y API, pruebas de compatibilidad y guía de migración según etapa. No congelar ABI interna tempranamente.
2. Ampliar diagnósticos con códigos estables, span exacto, etiquetas secundarias, causa y sugerencia aplicable. Versionar JSON. No sugerir `copy` o `borrow` si no es semánticamente correcto. Separar error de usuario de error interno del compilador.
3. Evolucionar DWARF existente (líneas, luego variables/tipos y scopes) y probar depuración con herramientas compatibles por plataforma; no inventar soporte Windows/Android si no está validado.
4. En v0.6 diseñar primero ABI C explícita, no inferir interoperabilidad binaria por usar LLVM. Definir layouts/alineación, strings UTF-8, structs, errores, handles, transferencia/destrucción, callbacks, threads, async y prohibición o manejo explícito de unwinding. Derivar target triple/data layout y validar sysroot/linker.
5. Crear wrappers Swift y Kotlin/JNI después de ABI C; mapear etiquetas externas, tipos, errores, memoria y cancelación sin fugas. Integrar XCFramework y bibliotecas Android para arquitecturas realmente probadas; test desde consumidores reales. Rust/Swift/C como dependencias requieren adaptadores/FFI y no mera sintaxis `import`.

**Checklist:**
- [ ] Diagnósticos positivos/negativos y JSON con códigos/spans estables.
- [ ] Cambios públicos documentados, migraciones y pruebas de compatibilidad pertinentes.
- [ ] Pruebas de debug symbols y breakpoints/variables cuando estén soportados.
- [ ] ABI C probada desde consumidor C y sanitizer en frontera; layouts/ownership/error documentados.
- [ ] Swift/Kotlin llaman un ejemplo real y liberan recursos correctamente; arquitecturas y límites explícitos.
- [ ] No anunciar soporte de lenguaje, plataforma o ABI que no tenga evidencia.

### 2.8. IA, mantenibilidad y reutilización (transversal)

**Riesgo:** código monolítico, contexto excesivo, reimplementaciones, benchmarks de tokens engañosos y agentes que cambian decisiones sin permiso.

**Qué hacer y cómo:**
1. Usar módulos cohesivos; objetivo orientativo 200–500 líneas, revisar >1000. Separar refactor de comportamiento, preservar APIs, evitar wrappers vacíos. No segmentar por tamaño exclusivamente.
2. Antes de componente no trivial, buscar en repo y referencias abiertas, registrar alternativas/licencia/compatibilidad/medición en `docs/reuse-decisions.md`. Reutilizar LLVM y librerías maduras si cumplen requisitos; rechazar dependencia con razón concreta. No copiar código incompatible con MIT/Apache-2.0.
3. Ampliar benchmark de tokens existente con tareas equivalentes (incluyendo símbolos/texto, etiquetas, genéricos, errores, ownership y después módulos/async). Registrar tokenizer y versión, prompts/comentarios, output correcto, tokens de entrada/salida y correcciones cuando se mida un agente. Separar longitud del código de costo total de resolver tareas. No diseñar sintaxis para un tokenizer particular.
4. Mantener `AGENTS.md` corto: reglas obligatorias y enlaces a documentos de detalle. No leer todo el repo por rutina; localizar símbolos y cargar módulos relevantes. Consolidar evidencia por bloque, no reescribir cada documento por cada test. Respetar commits atómicos, no push/tag/publicación sin autorización exigida.

**Checklist:**
- [ ] Se evaluó reutilización antes de implementar y se verificaron licencias.
- [ ] Módulos con responsabilidad clara; revisión de archivos grandes justificada.
- [ ] Pruebas de equivalencia y benchmarks con versiones/fixtures fijados; no extrapolar microbenchmarks.
- [ ] No se modificaron principios confirmados ni scope sin aprobación.
- [ ] `AGENTS.md` referencia esta guía y no duplica su contenido.

## 3. Plan por etapas — sin inflar el alcance

El roadmap y checklist activos tienen precedencia. Las siguientes son asignaciones recomendadas; no nuevos requisitos retroactivos.

| Etapa | Aplicar | No exigir todavía |
| --- | --- | --- |
| v0.1 (GO) | Conservar baseline y regresiones; arreglar defectos demostrados en paths soportados | Reauditar indefinidamente o implementar borrow checker |
| v0.2 (activa) | Validar structs, tuplas, enums/switch, arrays e iteración, genéricos/protocolos del subset, errores y control de flujo; invariantes ownership existentes; mediciones comparables | Generic structs, dynamic dispatch, nuevas colecciones, overload amplio, clases, incrementalidad completa o runtime async sin decisión explícita |
| v0.3 | Modelo normativo de ownership, move/borrow/lifetimes, exclusividad, Copyable, diseño de referencias y seguridad | Concurrencia completa o FFI móvil estable |
| v0.4 | Runtime/concurrencia estructurada, aislamiento, cancelación, threads, paralelismo y métricas | Ecosistema completo o bindings estables |
| v0.5 | Stdlib/paquetes, herramientas oficiales, formatter/LSP y estrategia incremental cuando roadmap lo autorice | Estabilidad ABI universal |
| v0.6 | ABI C y wrappers Swift/Kotlin según alcance, pruebas reales | Compatibilidad automática con todas las librerías LLVM |
| v0.7–v0.9 / RC | Seguir checklists y roadmap reconciliados; endurecer compatibilidad, tooling, rendimiento y distribución | Inventar objetivos de etapa no confirmados |
| v1.0 | Especificación, garantías probadas del subset estable, política de compatibilidad, distribución, migración y criterios de soporte | Prometer ausencia absoluta de bugs |

## 4. Checklist inmediato de v0.2

No duplicar ni sustituir `docs/releases/v0.2.0-checklist.md`; conciliar los checks con él. La evidencia enfocada de tuplas está registrada en `docs/releases/v0.2.0-report.md`; antes de marcar un gate de plataforma, confirmar que el resultado identifica el commit validado.

- [ ] Revisar alcance congelado y clasificar cada característica provisional ya presente.
- [ ] Structs: identidad nominal, campos completos/sin duplicados, evaluación en orden, mutabilidad por raíz, argumentos/retornos, igualdad/formatting, cleanup parcial.
- [ ] Tuplas: identidad estructural, acceso por índice constante válido, destructuración anidada, wildcard si soportado, mutabilidad, errores negativos y transferencia de temporales.
- [ ] Enums y switch: identidad nominal, payloads/aridad/tipos, exhaustividad, wildcard final, bindings inmutables, igualdad del caso activo, formatting, cleanup en return/error y construcciones parciales; probar casos duplicados e inalcanzables según gramática vigente.
- [ ] Arrays y String: crecimiento, detach CoW, checkedAt, trap de índices ordinarios, iteración/snapshot, `break`/`continue`/return/error; conservar semántica Unicode documentada.
- [ ] Genéricos/protocolos: inferencia, restricciones, composición, monomorfización y get-only properties; casos negativos y llamadas etiquetadas en ejecución nativa.
- [ ] Errores propios: `throws`/`try`/`throw`/`do/catch`, payloads y cleanup en rutas recuperables. No confundir con traps de aritmética/indexación.
- [ ] Control de flujo: do-while, break/continue y salidas de loops según alcance.
- [ ] Preservar v0.1: diagnósticos, aritmética y aliases existentes, compilación nativa y pruebas ownership finitas; revisar riesgos que hayan cambiado.
- [ ] Sample nativo determinista combina funcionalidades de v0.2; output y error esperados exactos en macOS y Fedora.
- [ ] Baseline comparable con v0.1, mismos hosts/toolchains/workloads cuando sea posible; explicar diferencias y limitaciones.
- [ ] Validar gates aplicables, reportar limitaciones, obtener GO solo con evidencia. No tag/publicación sin autorización.

## 5. Checklist operativo para cada cambio

### Antes de programar
- [ ] Identificar requisito, etapa, archivos/símbolos y test de aceptación. Leer regla vigente.
- [ ] Clasificar como bug, mejora interna, feature confirmada, propuesta o trabajo fuera de alcance.
- [ ] Buscar implementación existente y referencias abiertas si es no trivial.
- [ ] Para cambio público: aprobación o delegación previa explícita; definir semántica y casos negativos.
- [ ] Si es optimización: medir baseline antes de modificar; definir métrica y workload.

### Durante
- [ ] Implementar slice vertical mínimo que compile: lexer/parser -> semántica -> IR -> codegen -> ejecución, solo capas afectadas.
- [ ] Conservar independencia del frontend de LLVM, orden de evaluación, seguridad y portabilidad.
- [ ] Añadir pruebas relevantes positivas, negativas y de regresión; usar sanitizers si hay memoria/FFI; fuzzing acotado si cambia frontend.
- [ ] Revisar invariantes de temporales si se agrega expresión o camino de control.
- [ ] No introducir abstracciones/dependencias innecesarias ni mezclar refactor con feature.

### Al terminar un bloque significativo
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --workspace --locked`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `git diff --check`
- [ ] Harness actual de benchmarks (ver `benchmarks/README.md`; no asumir que un comando antiguo sigue vigente).
- [ ] Fuzz targets y sanitizer fixtures relevantes según documentación actual; si hay cambio de plataforma, empaquetado, CLI o código generado, ejecutar validaciones aplicables.
- [ ] Para cierre de versión, usar scripts existentes de Fedora y baselines nativos exigidos por gate; registrar commit exacto, toolchain y plataforma.
- [ ] Revisar diff, documentar resultado y limitaciones; hacer commits atómicos solo según autorización. No repetir suite completa por cada prueba aislada; sí al cerrar bloque y candidato cuando corresponda.

## 6. Criterios finitos de finalización y evidencia

Para cada item registrar: ID, requisito, etapa, estado (PASS/FAIL/PENDING/N/A), criterio, comando, commit, plataforma, resultado y evidencia. N/A requiere justificación. No usar 'no está al 100%' como bloqueo sin identificar un requisito incumplido.

| ID | Criterio | Evidencia | Estado |
| --- | --- | --- | --- |
| CORE-01 | Ejemplo de enum exhaustivo compila y produce output esperado; caso faltante rechazado | test y commit | PENDING hasta verificar |
| MEM-01 | Caminos modificados registrados en matriz; cada obligación liberada/transferida; probe vacío antes de cleanup | IR tests + ASan/UBSan | PENDING hasta verificar |
| PERF-01 | Workload equivalente, p50/p95/RSS medidos y comparación con v0.1 explicada | JSON y host/toolchain | PENDING hasta verificar |

No inventar estados PASS ni timestamps, no confundir pruebas locales con CI ni emulación con hardware físico. Si falta hardware o autorización, declarar bloqueo externo, dejar comando reproducible y no repetir búsquedas sin avance. Cuando un gate cierre, actualizar reporte/checklist/status/roadmap pertinentes de manera consolidada.

**GO:** requisitos prometidos implementados y validados; sin defectos bloqueantes conocidos; evidencia obligatoria presente; limitaciones futuras explícitas. **NO-GO:** defecto reproducible o evidencia requerida ausente; indicar acción concreta para cerrar. La cobertura finita debe ser adecuada a los cambios, no una demostración de ausencia de todo bug posible.

## 7. Referencias técnicas para investigar antes de diseñar (no son evidencia de implementación en Ashe)

- Swift compiler y design: https://github.com/swiftlang/swift ; https://www.swift.org/swift-evolution/ ; https://forums.swift.org/
- Rust compiler development guide (MIR, borrow checking, incremental): https://rustc-dev-guide.rust-lang.org/ ; https://github.com/rust-lang/rust
- Ruby: https://github.com/ruby/ruby ; https://bugs.ruby-lang.org/
- Mojo: https://docs.modular.com/mojo/ ; https://forum.modular.com/
- Julia performance: https://docs.julialang.org/en/v1/manual/performance-tips/ ; https://discourse.julialang.org/
- Python packaging: https://packaging.python.org/ ; https://peps.python.org/ ; https://discuss.python.org/
- LLVM: https://llvm.org/docs/ ; https://clang.llvm.org/docs/AddressSanitizer.html ; https://clang.llvm.org/docs/UndefinedBehaviorSanitizer.html
- LSP: https://microsoft.github.io/language-server-protocol/
- PubGrub Rust: https://github.com/pubgrub-rs/pubgrub

Consultar los docs oficiales y código de referencia vigentes cuando se ejecute cada tarea; revisar licencias antes de reutilizar código. Las discusiones comunitarias son señales de riesgo, no especificaciones. No copiar arquitecturas completas ni añadir dependencias por moda.

## Apéndice A — Sección permanente para AGENTS.md (integrar y adaptar, no reemplazar el archivo)

```markdown
## Preventive engineering and language evolution

Read [`docs/ENGINEERING_GUIDELINES.md`](docs/ENGINEERING_GUIDELINES.md) before designing a new feature, modifying compiler architecture, ownership, concurrency, performance, tooling, or interoperability, and before closing each roadmap stage. Apply the relevant checklists, not all future-stage checklists at once. Reconcile this guide with confirmed language decisions and the active release scope.

- Keep ordinary Ashe code readable, predictable, statically checked and memory-safe. Preserve `const`/`var`, `if const`, confirmed argument-label rules, symbolic/textual operator equivalence, checked APIs, and trap semantics. Do not silently change public language design.
- Prevent combinatorial type inference, uncontrolled specialization and unnecessary recompilation. Profile before optimizing; measure compilation phases, RSS, artifact/cache size, native runtime and AI-token metrics with reproducible workloads when applicable. Do not remove safety checks without proof.
- Centralize ownership obligations in the existing IR/backend machinery. Verify every affected owned temporary is correctly released or transferred; keep the global allocation registry test-only. Use finite coverage matrices, negative tests and generated-code sanitizers. Never insert hidden copies merely to silence ownership errors.
- Prefer structured concurrency, explicit isolation/cancellation and a coherent runtime when that stage begins. Do not assume non-atomic refcounts are thread-safe.
- Favor one coherent CLI/package workflow, reproducible dependency resolution and tooling that shares compiler logic. Preserve author-selected operator style in the formatter. Treat LLVM as codegen, not automatic ABI compatibility.
- Reuse existing repo code and established open-source components after correctness, license, platform and cost review. Keep modules cohesive; aim for 200–500 lines when appropriate and review files over 1,000 lines.
- For each change, identify the relevant requirement, expected behavior, negative tests, impacted invariants and evidence. Run focused checks first, full applicable checks at block/release boundaries, and record reproducible results. Do not add speculative features to pass a gate.
- Scope release gates to the current roadmap stage. Preserve the v0.1 GO unless a demonstrated supported-path defect or invalid evidence requires reopening. Do not keep a version NO-GO for unbounded hypothetical coverage; do not mark GO with a known blocking defect or missing mandatory evidence.
- Never claim unimplemented guarantees, benchmark superiority or unsupported interoperability. Document provisional behavior and limitations. Respect explicit authorization for public design changes, commits/pushes where required, tags and publication.

When a recurring pitfall is discovered, update the detailed guide or a linked design document, not a duplicated long policy in AGENTS.md. Keep these rules active across context compaction and future coding sessions.
```

## Apéndice B — Entregable inicial esperado del agente

Una tabla breve: regla/recomendación, evidencia actual, gap, etapa, acción, aceptación. Integrar la guía y AGENTS.md, ajustar solamente checklists pertinentes sin reabrir gates cerrados, y continuar v0.2. No implementar toda la guía de una vez. Si se encuentran inconsistencias, describirlas y proponer resolución antes de cambiar decisiones confirmadas.
