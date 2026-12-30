# CORE-3c — investigación comparativa y diseño propuesto (para revisión; no implementado)

Estado: propuesta para aprobación. No hay código de producción modificado. No hay PR funcional abierto.
Base de auditoría: `origin/main` = `acd6fc535451bc41e891c61475a835e4608cb268` (CORE-3b integrado; PR #170 fusionado sobre `f8b00c8`).
Documentación CORE-3b: PR #173 (`docs(core-3): record CORE-3b integration`), fusionado en `main` como `7ddd30c` tras CI verde (CI y fuzzing post-merge en verde).

Convención: **[V]** verificado en fuente primaria en esta sesión (SHA indicado); **[P]** previo, verificado por la investigación anterior en `docs/research/` (no re-verificado aquí); **[S]** fuente secundaria o afirmación de un tercero; **[N]** no verificado.

---

## 1. Resumen ejecutivo

1. **Recomendación:** mantener la monomorfización completa, la identidad canónica de CORE-3a y el límite temporal de CORE-3b. Para CORE-3c, implementar solo **structs genéricos** en cuatro slices, con validación de la declaración genérica una vez (parámetros opacos) y una instanciación en *worklist* por clave canónica.
2. **Lo que la investigación confirma:** Rust (identidad `DefId + argumentos` con genéricos planos por padre) y Nim (caché de instanciación por argumentos concretos) respaldan el modelo de identidad. Rattle y Go confirman que compartir código exige metadatos o diccionarios en tiempo de ejecución, lo que Ashe no debe introducir sin GC ni boxing.
3. **Lo que la investigación contradice:**
   - La ventaja de rendimiento de Goose descansa en benchmarks del propio autor, con selección de la "mejor fila Rust" por benchmark, y una anotación `checkfree` que elimina comprobaciones de límites que Ashe sí mantiene. No es una comparación equivalente.
   - Rattle, pese a ser una opción híbrida atractiva, resuelve tipos grandes con tablas en tiempo de ejecución y **aborta en tiempo de ejecución** si un tipo genérico es demasiado grande o demasiado profundo. Ashe debe detectar esos casos en compilación.
4. **Decisiones que requieren tu aprobación:** sección 9. La más importante es la representación de instancias en `Type` (variante estructural sin interning general), porque AGENTS.md prohíbe añadir interning general sin evidencia.

---

## 2. Identidad de Rattle (aclaración solicitada)

- **Repositorio identificado:** `anthropics/rattle`, commit `3237c1496bb7566637d2bacf51c67d8c984d4e56` [V]. Fuente del código en `rattle/` (no en la raíz del repositorio).
- **Coincidencia con las referencias de CORE-3:** `docs/CORE_3_GENERICS_DESIGN.md` (§7.4 y la tabla de modelos) y `docs/research/RATTLE_COMPARATIVE_RESEARCH.md` citan este mismo SHA y las mismas rutas. #149 y `docs/research/core-3/` no contienen Rattle; `core-3/` solo tiene scripts de simulación de reglas y escalado, sin referencias a lenguajes [V].
- **Consistencia con tu descripción:** `rattle/docs/REFERENCE.md` (sección "Generic code is compiled once", líneas 442–448 [V]) describe código genérico compilado una vez con tamaños y métodos en tiempo de ejecución; `rattle/compiler/backend/passes/quick-specialize/README.md` [V] describe especialización opcional controlada por "fuel". Esto coincide con "código compartido con monomorfización opcional".
- **Matiz:** "inspirado en Swift" es tu caracterización; las fuentes de Rattle no la declaran. Lo que sí declara es el modelo de tablas de tamaño, desplazamiento y métodos (`rattle/compiler/backend/abi/tables/README.md` [V]).
- **Limitación:** el propio documento de investigación previo advierte que el repositorio es una *research preview* no mantenida, sin auditoría de seguridad, y que podría haber homónimos. Lo identifiqué como el mismo proyecto por SHA y rutas coincidentes, no por el nombre solo.

---

## 3. Auditoría de main (SHA `acd6fc5`)

Mapa de capas verificado con `rg` (no hay `.codegraph/` en el worktree):

| Capa | Ubicación | Invariante relevante |
|---|---|---|
| Sintaxis | `crates/ashe-ast/src/lib.rs` (`StructDecl.type_parameters`, `EnumDecl.type_parameters`) | Lista vacía para no genéricos; spans desplazados |
| Parser | `crates/ashe-parser/src/declarations.rs` (`generic_type_parameters`) | Mismo helper para funciones, structs y enums |
| Resolver | `crates/ashe-modules/src/resolver.rs`, `resolver/rewrite.rs` | Parámetros sombrean símbolos solo dentro de su declaración |
| Límite temporal | `crates/ashe-semantics/src/analyzer/mod.rs` (`run_recording`) → `declarations.rs` (`reject_generic_declarations`) | Análisis se detiene antes de resolver tipos |
| Tipos | `crates/ashe-semantics/src/lib.rs:117` `enum Type` | `Struct(String)` y `Enum(String)`: identidad por nombre, sin argumentos |
| Identidad CORE-3a | `crates/ashe-semantics/src/analyzer/specialization_identity.rs:47` `canonical_key` | Clave injectiva por argumentos normalizados; prueba de colisión por concatenación |
| Recursión de struct | `analyzer/declarations.rs:366` `RecursiveStruct` | Ciclo inline ya detectado para tipos no genéricos |
| Result sintético | `analyzer/calls.rs:270,594,645` | `Result` y errores como `Type::Enum` con nombre fijo |

**Consecuencia:** un `Type::Struct(String)` no puede representar `Box<Int>` y `Box<Float32>` a la vez. La identidad de CORE-3a está diseñada para especializaciones de funciones. Para tipos nominales falta un tipo con argumentos. Esto es un cambio interno, no de gramática.

---

## 4. Fichas por lenguaje

Formato compacto. Cada ficha indica fuentes, evidencia, pain points y decisión para Ashe.

### 4.1 Goose — `aardappel/goose` @ `55c1b442f617f9d57e5a05b0d0d897b94e636b23` [V]

- **Arquitectura:** sin heap, sin GC, sin conteo de referencias, sin destructores. Las "data stacks" las asigna el compilador de forma estática; liberar una estructura es una escritura. Compila a C y luego usa el toolchain (MSVC o clang) [V README y `bench/results.md`].
- **Genéricos:** no encontré en esta sesión evidencia de monomorfización ni de parámetros inferidos. **[N]**.
- **Benchmarks** (`bench/results.md`, ejecución del 16 de octubre de 2026): media geométrica de 16 benchmarks, 3.51x/3.54x frente a C++ idiomático, 1.13x/1.19x frente a "la mejor fila Rust segura" [V].
- **Limitaciones de la evidencia** [V]:
  - Un solo host (AMD Ryzen 9950X3D), MSVC 19.51 y clang-cl 22.1.3 en Windows, rustc 1.98.0 con `-O -C codegen-units=1`. Sin LTO ni `target-cpu` documentados para Rust.
  - La fila Rust es "la mejor fila segura para ese benchmark, sea cual sea la implementación": selección del autor.
  - Usa `checkfree fn bfs`, que verifica que no quedan comprobaciones de límites en el recorrido. Ashe **sí** comprueba límites en subíndices (AGENTS.md). La comparación no es equivalente en seguridad.
  - Tiempos: mejor de 3 ejecuciones tras dos calentamientos.
- **Pain points** [S]: críticas en Hacker News sobre microbenchmarks y sobre el ejemplo de cadenas (optimización de cadenas cortas del STL). No reproducidos aquí.
- **Adoptar:** nada del modelo de memoria. El modelo de regiones solo merece investigación de asignación para temporales, con medición previa; no se verificó en esta sesión ninguna relación con el estudio A3.
- **Evitar:** eliminar el heap o el drop de Ashe; declarar "sin destructores" como modelo de recursos externos (archivos, sockets) no es compatible con interoperabilidad.
- **Diferir:** arenas internas del compilador (ya propuestas en `COMPILER_OPTIMIZATION_OPPORTUNITIES.md`), con medición previa.
- **Confianza:** alta en lo que el autor describe; baja en la comparabilidad de rendimiento con Ashe.

### 4.2 Rust — `rust-lang/rust` @ `543beefebe9b92570125380e9bdbdd8b0cf55ad1` [V]

- **Genéricos:** `compiler/rustc_middle/src/ty/generics.rs:138–171` [V]: `Generics { parent: Option<DefId>, parent_count, own_params, has_self }`; el número total de parámetros es `parent_count + own_params.len()`. Identidad = `DefId` + lista de argumentos.
- **Recolección de mono items:** `compiler/rustc_monomorphize/src/collector.rs` [V]: `visited: UnordSet<MonoItem>`, `used_map` y `user_map`; `InstantiationMode::LocalCopy` decide si una copia es local (línea 306). Es un worklist con conjunto de visitados.
- **Experimento de polimorfización:** `goals.rust-lang.org/2026/polymorphization.html` [S, búsqueda]: la meta propone compartir código por parámetro de tipo, manteniendo layouts. La estimación de 30%–2x de build es del autor, sin medición pública. Estado contradictorio entre páginas oficiales (Proposed vs medium goal). **No estable.**
- **Pain points** (documentados por el propio proyecto y por la comunidad [S]): coste de monomorfización en tiempo de compilación y tamaño de binarios; diagnósticos de bounds complejos; ergonomía de `where`.
- **Adoptar:** identidad `(DefId, args)` con genéricos planos por declaración; worklist con conjunto de visitados (cada instancia se procesa una vez).
- **Adaptar:** la separación de parámetros propios y heredados (`parent_count`) como modelo para enums y structs anidados en módulos.
- **Evitar:** trait solving y coherencia; no son necesarios para structs genéricos.
- **Diferir:** polimorfización; depende de metadatos que Ashe no tiene.
- **Confianza:** alta para identidad y worklist (código verificado); baja para la ganancia de build de la meta (estimación sin datos).

### 4.3 Swift — `swiftlang/swift` @ `6228f6664b2322eb531f7f50b416650618600585` [V, parcial]

- **Manifiesto de genéricos** (`docs/GenericsManifesto.md`, 804 líneas) [V]: discute "angle bracket blindness" en firmas con `where`; declara que la especialización explícta `f<Int>` queda **fuera de alcance**, dado que `T` se determina por inferencia (línea ~629). Coincide con la decisión D-G1 de Ashe.
- **Metadatos y tablas (VWT/PWT):** descritos en fuentes de la comunidad y en charlas de LLVM [S]. No descargué `docs/Generics/chapters/runtime-representation.tex` (la ruta devolvió vacío) **[N]**.
- **Especialización:** fuentes contradictorias. Foros: especialización dentro de módulo y entre módulos con `@inlinable`. Carbon: afirma que Swift usa tablas de testigos y no especializa [S]. Sin verificar **[N]**.
- **Pain points** [V manifiesto + S]: ergonomía de `where`; tipos de orden superior (línea ~601, propuesta discutida, no implementada); coste de metadatos en runtime.
- **Adoptar:** inferencia primero y argumentos explícitos diferidos (ya aprobado); la regla de no conversiones implícitas.
- **Evitar:** metadatos de tipo y tablas en runtime en Ashe actual (sin GC, sin boxing).
- **Diferir:** modelo híbrido con tablas de testigos para una futura interoperabilidad Swift/Kotlin; sin metadatos ahora.
- **Confianza:** alta para el manifiesto; baja para afirmaciones de rendimiento de runtime sin fuente verificada.

### 4.4 C — baseline, sin genéricos nominales [N]

- No descargué fuentes de C en esta sesión. Lo que sigue es del estándar ISO C11 y de documentación de compiladores, **sin verificación de SHA**.
- `_Generic` (C11, §6.5.1.1) selecciona expresiones por tipo de controlador en compilación, no crea tipos nominales ni instancias de struct.
- Macros y `void*` no preservan tipos; los errores aparecen tarde y sin diagnósticos de tipo útiles.
- Layout: el padding y la alineación están definidos por la implementación; los controles con `offsetof`, `sizeof` y `_Static_assert` son útiles para verificar offsets por instancia.
- **Adoptar:** controles de layout con `_Static_assert` como referencia de prueba (ya previstos en CORE-3c: "layout probe matches Clang per instance").
- **Evitar:** macros textuales y `void*` para genéricos.
- **Confianza:** alta por ser especificación estable; pero no verificada en esta sesión.

### 4.5 Blood — `anomalyco/blood` @ `06ab12b334` (dev) y `36eefb4323b48135d55cbcaa4c0c70e28dd8046a` [V parcial]

- **Parser:** `compiler/syntax/parse/expr/type_args.blood` (870 líneas) en ambos SHA [V]. Implementa lookahead de argumentos de tipo (`expr_type_args_follow`) con una pila fija de 32 niveles; más allá, se usa un *spill* [V]. Sin búsqueda de símbolos durante el lookahead.
- **Estado del proyecto** [S, README]: pre-alpha, sin compatibilidad antes de 1.0; criptografía sin auditar; no acepta PRs externos.
- **Genéricos e instanciación:** no verificados en esta sesión **[N]**. El estudio previo cita un binario v0.0.26 con resultados en §2.1 de `BLOOD_COMPARATIVE_RESEARCH.md` **[P]**.
- **Pain points:** el documento previo registra ambigüedades sintácticas (`g(a<b,c>(d))`). **[P]**.
- **Adoptar:** lookahead sin búsqueda de símbolos (ya en el diseño de CORE-3b).
- **Evitar:** profundidades no acotadas; Ashe debe tener límite de anidamiento con diagnóstico.
- **Diferir:** efectos tipados y ownership por Discard; fuera de alcance de 3c.
- **Confianza:** media (código leído, no ejecutado).

### 4.6 Rattle — `anthropics/rattle` @ `3237c1496bb7566637d2bacf51c67d8c984d4e56` [V]

- **Modelo de genéricos:** "Generic code is compiled once" (`rattle/docs/REFERENCE.md:442–448` [V]). Los tamaños y los métodos se leen en tiempo de ejecución desde tablas (`rattle/compiler/backend/abi/tables/README.md` [V]).
- **Especialización opcional:** `rattle/compiler/backend/passes/quick-specialize/README.md` [V]: "Generic code is shared. Given fuel, this makes copies of it for the arguments that it is called with". Un fuel de N da a cada función no genérica N veces su tamaño para gastar; las instancias no ganan nada. Sin fuel, nada cambia.
- **Límites declarados** [V]:
  - Profundidad de tipo por defecto 128 (`--//bazel:max_type_depth`); código que excede esto **aborta en tiempo de ejecución** (REFERENCE.md:448).
  - La tabla de tipos de un `dyn` o de un puntero se construye antes de `main`, para cada tipo genérico nombrado, hasta 4,096 por copia y 16,384 en total; puede desbordar al inicio (`tables/README.md:44`).
  - "A build-time check of generic code's types ... may compile, and then abort as the program runs" (REFERENCE.md:526).
  - Un tipo demasiado grande es un error de compilación solo para ciertas combinaciones; para otras, aborta al ejecutarse (`tables/README.md:38,42`).
- **Estado** [V]: research preview, "not maintained", sin auditoría de seguridad, no usar para despliegue (README del repositorio citado en la investigación previa).
- **Pain points** [V]: abortos en tiempo de ejecución; tablas que nunca se liberan; el número de instancias depende de un presupuesto de *fuel* que no es parte de la semántica.
- **Adoptar:** separar costes de compilación y de ejecución (ya lo señala el estudio previo).
- **Evitar:** tablas en tiempo de ejecución y tablas que nunca se liberan en Ashe (choca con la gestión de memoria y el drop); abortos en runtime por tamaño genérico. Ashe debe rechazar en compilación.
- **Diferir:** fuel como heurística de especialización: solo si la medición demuestra un problema real de tamaño de binario.
- **Confianza:** alta para la documentación leída; el código de runtime no fue ejecutado.

### 4.7 Ruby — `ruby/ruby` @ `db23b39add2c929c009a977b059156cbbe76e278` [V parcial]

- **Implementación:** YJIT (`yjit/src/codegen.rs`, 11,697 líneas) [V]. Especialización en tiempo de ejecución por tipos observados (`Type::CString` → `TString`, líneas ~719–724) con guardas. No hay genéricos estáticos.
- **RBS/Sorbet:** no verificado en esta sesión **[N]**.
- **Coste:** guardas y *boxing* son inherentes al modelo dinámico; el GC es parte del runtime [S].
- **Adoptar:** principio de legibilidad y de inferencia local, sin tipado dinámico obligatorio.
- **Evitar:** boxing, GC y tipado dinámico en Ashe.
- **Confianza:** media para YJIT; baja para RBS/Sorbet.

### 4.8 Nim — `nim-lang/Nim` @ `ec37ba09b7a9c2c22e4972b04245a9b79d1ed8ce` [V]

- **Corrección de un error mío:** en un primer intento usé un SHA completo que escribí mal; la API lo rechazó (HTTP 422) y no produjo evidencia. Lo corregí resolviendo el SHA corto `ec37ba09b7` con la API. Esta ficha usa solo el SHA resuelto.
- **Instanciación:** `compiler/seminst.nim` (663 líneas) [V]: `genericCacheGet` busca una instancia existente por `sameInstantiation`, que compara `concreteTypes` con banderas `ExactTypeDescValues`, `ExactGcSafety` y `PickyCAliases`. También filtra por `compilesId`: una instancia creada dentro de `compiles()` no se reutiliza fuera.
- **Lección para Ashe:** la identidad de una instancia **no debe depender del contexto de compilación** (equivalente a la propiedad 1–9 de §7.2). Nim lo impone con `compilesId`; Ashe debe garantizar que el resultado de `check` o de una consulta no altere el registro.
- **Destructores:** `compiler/injectdestructors.nim` (2009 líneas) [V]: inyección de destructores para ARC/ORC. ORC no es el ownership estático de Ashe; no se transfiere.
- **Pain points** [S]: crash en ORC al convertir finalizadores en destructores (lista de correo); número de hooks distinto entre versiones de la documentación.
- **Adoptar:** caché de instancias por argumentos concretos con comparación exacta.
- **Evitar:** dependencia de contexto de compilación en la identidad.
- **Diferir:** metaprogramación y macros; fuera de alcance.
- **Confianza:** alta para instanciación (código leído).

### 4.9 Mojo — `modular/modular` @ `30aec897270c00b3b7bc170343e2c6c69153fc2e` [V]

- **Sintaxis verificada** (`Mojo/docs/site/code/manual/parameters/index/conditional_conformance.mojo`): `struct Container[ElementType: Movable & Deinitable]`; método con `[StrElementType: Writable & Copyable & Deinitable, //]` y `self: Container[StrElementType]`. El `//` marca parámetros inferidos [V].
- **Otros ejemplos del mismo directorio** [V]: `infer_only_parameters.mojo`, `automatic_parameterization_partial_binding.mojo`, `alias.mojo`.
- **Lección:** Mojo acepta `[ ]` tanto para parámetros como para subíndices y resuelve la ambigüedad por contexto. Ashe ya usa `<T>` en posiciones de tipo y tiene una regla de *lookahead* (CORE-3b).
- **Pain points** [S]: cambio de `def`/`fn` entre versiones; documentación con ejemplos de versiones distintas.
- **Adoptar:** conformancias condicionales por tipo `self` (tratar como diseño futuro, CORE-3e, no 3c).
- **Evitar:** `//` y sintaxis nueva sin decisión pública.
- **Diferir:** parámetros de valor (const generics) y arrays de tamaño fijo; fuera de 3c.
- **Confianza:** alta para sintaxis de ejemplos; baja para internals (fuentes del compilador no revisadas).

### 4.10 Zig — `ziglang/zig` @ `18ce961fca33704095d3d09ddbc34703164812d0` [V parcial]

- **Langref** (`doc/langref.html.in`, 7,990 líneas) [V]: genéricos como parámetros `comptime`; `void` para instanciar tipos genéricos (línea ~3793).
- **Memoización de instancias:** afirmación de foros de que es detalle de implementación y no parte de la especificación [S]. El archivo `src/Sema.zig` no se obtuvo en esta sesión **[N]**.
- **Pain points** [S]: coste de `comptime`; errores de instanciación tardíos; la regla por instancia no está documentada en el langref **[N]**.
- **Adoptar:** nada para 3c.
- **Diferir:** parámetros `comptime` de valor como opción futura.
- **Evitar:** `comptime` como sustituto de genéricos convencionales (decisión del estudio previo).
- **Confianza:** media para la langref; baja para la memoización.

### 4.11 Go (complementario) — `golang/proposal`, diseño de dictionaries (Go 1.18) [V parcial]

- **Documento** (`design/generics-implementation-dictionaries-go1.18.md`, leído en su versión de GitHub) [V]: pasar un *dictionary* en cada llamada y compartir instancias por *gcshape*. "We do not have a single compilation ... for all possible type arguments" (línea 11).
- **Gcshape:** la forma se define por tamaño, alineación y punteros del GC [V, sección "Gcshapes"]. Ashe no tiene GC, por lo que solo se transfiere la idea de compartir por *layout y operaciones de ownership*.
- **Pain points** [S]: tamaño de binario frente a tiempo de compilación; discusión de 2020 sobre especialización híbrida guiada por perfil.
- **Adoptar:** la idea de agrupar instancias por forma de layout como futura optimización, con medición.
- **Evitar:** diccionarios en runtime en Ashe actual.
- **Diferir:** modelo híbrido; ya en el diseño como opción futura.
- **Confianza:** media (documento de diseño, no medición propia).

---

## 5. Matriz comparativa

Leyenda de decisión: **A** adoptar, **a** adaptar, **E** evitar, **D** diferir.

| Lenguaje | Mecanismo relevante | Decisión | Coste de integración | Beneficio para Ashe | Riesgo | Madurez | Confianza de evidencia |
|---|---|---|---|---|---|---|---|
| Rust | Identidad `(DefId, args)`, worklist con visitados | A / a | Bajo (ya hay clave en CORE-3a) | Alto | Bajo | Estable | Alta (código leído) |
| Nim | Caché por argumentos concretos, sin dependencia de contexto | A | Bajo | Medio | Bajo | Estable | Alta (código leído) |
| Swift | Inferencia primero, sin especialización explícita; metadatos | A (ergonomía) / E (metadatos) | Bajo / alto | Medio | Medio | Estable | Media |
| Go | Dictionaries y gcshape | D | Alto | Incierto | Alto | Estable | Media |
| Rattle | Compartido + fuel; tablas en runtime | E (tablas) / D (fuel) | Alto | Incierto | Alto | Research preview | Alta (docs), baja (runtime) |
| Goose | Sin heap; rendimiento en benchmarks propios | E (modelo) / D (regiones) | Muy alto | Incierto | Alto | Proyecto temprano | Baja (comparabilidad) |
| Blood | Lookahead sin símbolos | A (ya aplicado) | Nulo | Medio | Bajo | Pre-alpha | Media |
| Mojo | `[ ]`, `//`, conformancia condicional | D | Medio | Medio | Medio | Activo | Media |
| Zig | `comptime`; memoización | D | Alto | Bajo | Alto | Estable | Media |
| Ruby | Especialización JIT por tipos | E | Muy alto | Bajo | Alto | Estable | Media |
| C | `_Generic`, `_Static_assert` para layout | a (controles) / E (macros) | Bajo | Medio (controles) | Bajo | Estable | Alta (estándar), no verificada |

---

## 6. Alternativas arquitectónicas

### 6.1 Representación de instancias en `Type`

| Opción | Descripción | Pros | Contras |
|---|---|---|---|
| **A. Variante estructural (recomendada)** | `Type::GenericStruct { declaration: String, arguments: Vec<Type> }` | Sin interning general; usa la clave de CORE-3a para deduplicar; cambio local | Clonación de `Vec<Type>`; comparaciones costosas si se anidan mucho |
| B. Identificadores internados | `Type::Instance(InstanceId)` con tabla global | Tipo pequeño y copiable; igualdad O(1) | Interning general: AGENTS.md lo prohíbe sin evidencia de carga; más código |
| C. Solo en el registro, `Type` sin cambios | Mantener `Type::Struct(String)` y guardar instancias fuera | Mínimo cambio en `Type` | Los tipos de campos y argumentos no se pueden representar; no escala |

**Recomendación:** A, con una medición que justifique B si el coste aparece en la prueba de 1000–2000 instancias (sección 10).

### 6.2 Validación de la declaración genérica

| Opción | Descripción | Riesgo |
|---|---|---|
| **1. Validar una vez con parámetros opacos (recomendada)** | Campos validados con `Type::Parameter` restringido por sus constraints; instancias solo sustituyen | Requiere nuevo variante de parámetro dentro del análisis |
| 2. Validar por instancia (estilo C++) | Cuerpos inválidos pasan si no se instancian | **Rechazada** por el encargo ("no aceptes cuerpos inválidos solo porque no se instancian") |

### 6.3 Instanciación

- **Worklist** (recomendada): cada instancia pasa por estados *pendiente → en progreso → completada | fallida*; un conjunto de visitados evita repetir (Rust `visited`, Nim `genericCacheGet`).
- **Eager** al resolver el nombre: más simple, pero instancia en la declaración, no en el uso. Rechazada.
- **Lazy sin estado**: repite trabajo y no detecta ciclos. Rechazada.

### 6.4 Layout

- **Fijo por instancia (recomendado):** un tipo LLVM nombrado por instancia con nombre `%Box$ashe$<digest>`; offsets calculados por LLVM. Reutiliza el layout de structs concretos.
- Optimización de niches y layouts compactos: **diferidos** sin evidencia (Rust la usa pero exige metadatos de validez que Ashe no tiene).

### 6.5 Ownership y destrucción

- Copyable y drop **por instancia**, derivados de los campos sustituidos con las reglas existentes de structs concretos (`declarations.rs:263–272`).
- Campos `Array<T>` o `String`: el drop depende de la clase de almacenamiento del `T` sustituido; reutilizar los predicados de almacenamiento poseído existentes.
- Sin GC, sin ARC obligatorio, sin boxing (encargo).

### 6.6 Backend

- Monomorfización completa (decisión aprobada). IR y backend reciben solo tipos concretos; la prueba debe demostrarlo (un tipo sin resolver en IR es un error interno).
- Código compartido con metadatos (Rattle, Swift): **no** en 3c.

---

## 7. Invariantes por capa

| Capa | Invariante | Verificación |
|---|---|---|
| Parser/AST | Sin semántica de instancia; argumentos explícitos solo en posiciones de tipo | Tests de CORE-3b (ya) |
| Resolver | `T` no se trata como símbolo de módulo | Tests de `generic_scope.rs` (ya) |
| Identidad | `clave canónica` injectiva; el digest solo nombra símbolos; colisiones detectadas | Tests de CORE-3a (ya) |
| Registro de instancias | Una instancia por clave; estados monótonos (pendiente → en progreso → completada/fallida); sin ciclos | Tests nuevos (3c-2) |
| Sustitución | Recursiva; aridad verificada; sin parámetros libres en instancias completadas | Tests nuevos (3c-2) |
| Layout | Un tipo LLVM por instancia completada; sin tipos incompletos | Probe contra Clang (3c-4) |
| Drop | Un drop glue por instancia; cada campo con propietario una vez | ASan/UBSan (3c-5) |
| IR/backend | Sin parámetros sin resolver | Aserción en el lowering (3c-4) |
| Consultas | `symbols`, `types` muestran nombres fuente, no canónicos | Tests de `ashe-query` (3c-5) |

---

## 8. Recursión, ciclos y terminación

- **Ciclo inline infinito** (`struct A<T> { x: A<T> }` sin indirección): detectar antes de layout, extendiendo el mecanismo `RecursiveStruct` a instancias.
- **Expansión infinita de argumentos** (`struct A<T> { x: A<Pair<T, T>> }`): cada paso crea una instancia nueva; sin límite, la worklist no termina. Propuesta: **presupuesto interno** de profundidad de argumentos y de número de instancias por compilación, con diagnóstico localizado (sección 9, decisión 4).
- **Recursión indirecta** a través de punteros o `Optional`: permitida si la representación existente la permite; el ciclo se detecta solo si es inline.
- **Terminación:** la detección de ciclos no garantiza terminación en general; el presupuesto sí.
- **Entradas hostiles:** profundidad alta, DAG compartidos (una instancia referenciada muchas veces), crecimiento combinatorio. Se prueban con los generadores de #149.
- **Relación con #139 y #152:** independientes. 3c no añade una producción gramatical recursiva nueva; la profundidad de tipos sigue la de los argumentos genéricos existentes. Si una regresión depende de 3c, se reporta como bloqueador.

---

## 9. Decisiones que requieren tu aprobación

1. **Representación de instancias en `Type`:** opción 6.1.A (recomendada) frente a B (interning, contradice AGENTS.md sin evidencia) o C.
2. **Validación de la declaración genérica:** opción 6.2.1 (recomendada).
3. **Copyable y drop por instancia:** derivados de los campos sustituidos con las reglas de structs concretos (recomendada).
4. **Presupuesto de instanciación:** límite interno de profundidad de argumentos y número de instancias, con diagnóstico nuevo `semantic.instantiation_limit_exceeded` (código público nuevo; requiere aprobación). Valores iniciales a medir; no fijar un límite público arbitrario.
5. **Retirada del límite temporal:** `semantic.generic_declaration_unsupported` solo para `struct` al terminar 3c-4; enums siguen rechazados hasta 3d, con su mismo código. Los diagnósticos independientes (duplicados, aridad, parámetro no declarado) siguen activos.
6. **Construcción con inferencia** (`Box(value: 1)` infiere `T`): ¿entra en 3c, como indica el plan de §11.2, o se mueve a 3d? Recomiendo 3c solo para inferencia desde argumentos de construcción, sin conversiones implícitas.
7. **Consultas AI-Native:** `symbols` lista la declaración genérica; `types` muestra `Box<Int>` con nombre fuente; sin nombres canónicos en la salida. Requiere aprobación porque cambia la salida de `ashe-query`.
8. **Medición:** presupuestos de la sección 10 como referencia; no son puertas hasta aprobación.

---

## 10. Plan de slices y criterios de aceptación

Cada slice se integra en `main` sin aceptar programas cuya semántica aún no está implementada. El límite temporal permanece hasta 3c-4.

| Slice | Contenido | Archivos probables | Cambio público | Pruebas | Condición de cierre |
|---|---|---|---|---|---|
| **3c-1 Representación** | `Type::GenericStruct` (decisión 1), igualdad, display, clave canónica | `ashe-semantics/src/lib.rs`, `analyzer/specialization_identity.rs` | Ninguno visible | Igualdad, clave estable, colisiones, display | Tests existentes sin cambios de salida |
| **3c-2 Parámetros y registro** | Parámetros opacos en validación de campos; sustitución; registro con estados; aridad | `analyzer/declarations.rs`, `analyzer/generics.rs`, nuevo `analyzer/instances.rs` | Diagnósticos de aridad | Aridad, parámetro no declarado, sustitución recursiva, estados, dedupe | Programas con struct genérico siguen rechazados (límite intacto) |
| **3c-3 Construcción y acceso** | Construcción con argumentos explícitos e inferidos; acceso a campos | `analyzer/calls.rs`, `analyzer/types.rs` | Ninguno en gramática | Positivos y negativos (`Box(value: 1)`, `Box<Int>` en anotación, campos) | Sigue rechazado en `build`/`run` hasta 3c-4 |
| **3c-4 Layout, ciclos y drop** | Un tipo LLVM por instancia; detección de ciclos; presupuesto; drop glue | `ashe-ir` (lowering), `backend` | Diagnóstico `instantiation_limit_exceeded` (decisión 4) | Probe contra Clang por instancia; ciclos; ASan/UBSan | Retira el límite para `struct` |
| **3c-5 Consultas y cierre** | `symbols`/`types` con nombres fuente; retiro documentado | `ashe-query`, `docs/` | Salida de `ashe-query` (decisión 7) | Tests de consulta, corpus, fuzzing de parser si cambia gramática | Workspace, fmt, Clippy, fuzzers, CI, Codex |

Notas:
- 3c-1 y 3c-2 pueden fusionarse si la revisión lo prefiere; no se separan por número de archivos.
- La división no es obligatoria: si el código exige otra, prevalece el código.

### 10.1 Benchmarks (reproducibles, no ejecutados)

- Tamaños: 1, 10, 100, 512, 1000, 2000 instancias; 5 repeticiones independientes; p50 y dispersión.
- Controles: versión no genérica con el mismo algoritmo y datos.
- Medir: cold/warm, Debug/Release, tiempo por fase, RSS, tamaño IR/objeto/binario, cantidad de instancias, tiempo de ejecución.
- Registrar: hardware, SO, toolchain (Clang 22.1.8 en macOS y Ubuntu 24.04), flags, SHA.
- Presupuesto propuesto (pendiente de aprobación): sin regresión mayor del 20% en fase de análisis para programas no genéricos; sin crecimiento superlineal de RSS hasta 1000 instancias.
- Referencia previa (no comparable, no garantía): 1000 instancias ≈ 0,6 s, 165 KB, 96 MB RSS en un host; muestras informales 500/1000/2000 = 0,05/0,10/0,23 s. **No extrapolar.**

---

## 11. Matriz de pruebas

| Área | Positivos | Negativos | Control discriminante |
|---|---|---|---|
| Identidad | Mismo `Box<Int>` en dos módulos → un tipo | `Box<Int>` vs `Box<Float32>` distintos | Nombres homónimos en módulos distintos |
| Aridad | `Pair<Int, Bool>` | `Box<Int, Bool>` | Mismo número con parámetros distintos |
| Restricciones | `Container<T: Copyable>` con `Int` | `Container<Own>` sin conformancia | Restricción en campo |
| Sustitución | `Box<Pair<Int, Bool>>` | Parámetro libre en instancia | Alias transparente `typealias` |
| Layout | Tamaño por instancia igual a Clang | Tipo incompleto en IR | `Box<Int32>` y `Box<Float32>` mismo tamaño, tipo distinto |
| Recursión | `Node<T>` con puntero | `A<T> { x: A<T> }` inline | Expansión `A<Pair<T,T>>` |
| Ownership | `Box<String>` destruye una vez | Doble drop | Campo `Array<T>` con `T` no copiable |
| Async | Struct genérico en `async fn` sin borrow | Borrow cruzando `await` | Ya cubierto por reglas de async existentes |
| Colisiones | Claves distintas, digest igual | Colisión detectada | Inyección de colisión (de CORE-3a) |
| Determinismo | Dos compilaciones iguales | Orden de descubrimiento distinto | Dos directorios |
| Módulos | Instancia cruzada entre módulos | Visibilidad privada | Alias de módulo |
| Consultas | `types` con nombre fuente | Nombre canónico en salida | Declaración sin instancias |
| Diagnósticos | Código y mensaje estables | Diagnóstico en el sitio de uso | Enum genérico sigue con su código |
| Regresión | Programas no genéricos idénticos | — | Corpus y `cargo test --workspace` |

Los casos de 3d (enums y `Result`) y de 3e (conformancias condicionales) quedan fuera; se prueban en sus etapas.

---

## 12. Riesgos y deuda

- **Representación (decisión 1):** la variante estructural puede costar en programas con muchos anidamientos; se mide antes de cambiar.
- **Presupuesto (decisión 4):** un límite demasiado bajo rechaza código válido; demasiado alto no protege. Se fija con medición.
- **Rattle:** su modelo de tablas y abortos en runtime es un contraejemplo para cualquier híbrido futuro sin metadatos; reabrir solo con evidencia nueva.
- **Goose:** los resultados no son transferibles a Ashe sin control de bounds equivalente.
- **Pendiente de #149:** la identidad por instancia y la memoización de Nim/Zig siguen parcialmente verificadas. Zig `Sema.zig` **no verificado**.
- **Límites de esta investigación:** no ejecuté benchmarks; no revisé código de runtime de Rattle; no descargué fuentes de C, Ruby ni Mojo internals; Swift runtime y Rust polymorphization son parciales.

---

## 13. Propuesta de actualización del roadmap CORE-3a–3g

- CORE-3a: Integrated (PR #157, `e3ac036`).
- CORE-3b: **Integrated** (PR #170, `acd6fc5`); registrado en `main` por PR #173 (`7ddd30c`).
- CORE-3c: propuesto como cinco slices (sección 10); **no autorizado**.
- CORE-3d–3g: sin cambios propuestos; revisar tras 3c con la medición.

---

## 14. Fuentes

Primarias verificadas en esta sesión:
- `aardappel/goose` @ `55c1b442f617f9d57e5a05b0d0d897b94e636b23`: `README.md`, `bench/results.md`.
- `rust-lang/rust` @ `543beefebe9b92570125380e9bdbdd8b0cf55ad1`: `compiler/rustc_middle/src/ty/generics.rs`, `compiler/rustc_monomorphize/src/collector.rs`.
- `swiftlang/swift` @ `6228f6664b2322eb531f7f50b416650618600585`: `docs/GenericsManifesto.md`.
- `anomalyco/blood` @ `06ab12b334` y `36eefb4323b48135d55cbcaa4c0c70e28dd8046a`: `compiler/syntax/parse/expr/type_args.blood`.
- `anthropics/rattle` @ `3237c1496bb7566637d2bacf51c67d8c984d4e56`: `rattle/README.md` (no leído completo), `rattle/docs/REFERENCE.md`, `rattle/compiler/backend/passes/quick-specialize/README.md`, `rattle/compiler/backend/abi/tables/README.md`.
- `ruby/ruby` @ `db23b39add2c929c009a977b059156cbbe76e278`: `yjit/src/codegen.rs`.
- `nim-lang/Nim` @ `ec37ba09b7a9c2c22e4972b04245a9b79d1ed8ce`: `compiler/seminst.nim`, `compiler/injectdestructors.nim`.
- `modular/modular` @ `30aec897270c00b3b7bc170343e2c6c69153fc2e`: `Mojo/docs/site/code/manual/parameters/index/conditional_conformance.mojo`.
- `ziglang/zig` @ `18ce961fca33704095d3d09ddbc34703164812d0`: `doc/langref.html.in`.
- `golang/proposal` (rama `master`, leído vía API): `design/generics-implementation-dictionaries-go1.18.md`.
- `anomalyco/blood` `README` y `anthropics/rattle` `REFERENCE` como citas en las búsquedas previas.

Secundarias (búsqueda, no verificadas en primaria):
- Goals de Rust 2026 (polimorfización): `https://goals.rust-lang.org/2026/polymorphization.html` y `https://rust-lang.github.io/goals/2026/polymorphization.html`.
- Swift runtime y foros: `forums.swift.org/t/design-of-generics/30130` y charlas LLVM 2017.
- Nim destructors: `https://nim-lang.org/docs/destructors.html`.
- Mojo manual: `https://docs.modular.com/mojo/manual/generics`.
- Zig comptime (foros): `https://ziggit.dev/t/how-does-the-compiler-know-two-generic-types-are-the-same/6925`.
- Goose críticas: Hacker News `https://news.ycombinator.com/item?id=50224852`.
