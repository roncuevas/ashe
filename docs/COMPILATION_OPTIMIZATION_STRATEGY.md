# Ashe — estrategia de compilación y optimización (estudio IO2-1b)

**Base auditada:** `985a904932b9ca36771c3990776d0fd609d47cf8` (merge de IO2-1a).  
**Alcance:** investigación y diseño; no se modifican perfiles, CLI, LLVM, caché ni arquitectura.  
**Evidencia local separada:** los cambios IO2-1b del worktree `/private/tmp/ashe-io2-1b` no son parte de esta base ni de sus mediciones.

## 1. Auditoría del estado actual

Ashe emite LLVM textual y delega optimización, ensamblado y enlace nativo a Clang; no usa bindings LLVM Rust. La arquitectura y sus límites están en `docs/COMPILER_ARCHITECTURE.md` y `docs/C_RUNTIME_BOUNDARY.md`. El optimizador nativo no es un subsistema propio de Ashe.

| Etapa | Estado observado en la base | Responsable actual |
|---|---|---|
| Compilador Ashe Rust | Cargo workspace; `build.rs` construye un `staticlib` privado para IO2-1a. ThinLTO interno Rust solo cuando Cargo informa `PROFILE=release`. | Cargo/rustc; CI y harness existentes |
| Semántica y lowering Ashe | Análisis estático, lowering a typed IR, especialización genérica explícita. No se observa PGO, caché incremental de módulos Ashe ni optimización global entre unidades. | Ashe |
| LLVM del consumidor | Emisión textual; flags nativas se eligen en `crates/ashe-cli/src/commands/native.rs`. El modo Release ya ajusta la compilación nativa; la semántica segura de overflow/bounds debe sobrevivir a los dos perfiles. | Ashe emite IR; Clang optimiza |
| Runtime C y bridge | Runtime C se enlaza al usar async. Bridge Rust embebido se incluye condicionalmente para consumidores async. ThinLTO de IO2-1a optimiza el archive Rust internamente; no es LTO Rust/C final. | Clang enlaza objetos nativos; rustc produce archive |
| Bibliotecas externas | Se consumen como objetos, archives o bibliotecas del linker. El LTO entre lenguajes exige bitcode compatible y toolchain coordinada; no está demostrado para la distribución actual. | Clang y linker del target |

No hay mediciones de IO2-1b todavía. `docs/performance.md` sí contiene harnesses de CLI, build Cargo, async suspendido, tamaños y muestras emparejadas históricas. Esos resultados solo son comparables con host, toolchain, workload y perfil coincidentes.

## 2. Comparativa de lenguajes y fuentes primarias

| Ecosistema | Mecanismo oficial relevante | Aplicación y límite para Ashe |
|---|---|---|
| Rust/Cargo | [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html), [rustc codegen options](https://doc.rust-lang.org/rustc/codegen-options/index.html), [rustc LTO](https://doc.rust-lang.org/rustc/codegen-options/index.html#lto). `opt-level`, `codegen-units`, `lto`, `debug`, `strip` se configuran por perfil; ThinLTO de rustc opera sobre crates Rust. | Reutilizar flags de perfiles y LTO interno para el bridge. El bitcode LLVM de rustc no debe suponerse compatible con Clang del consumidor. Cargo incremental acelera builds Rust, no compilación de módulos Ashe instalados. |
| Swift | [Optimization Levels](https://www.swift.org/documentation/optimization/), [Swift compiler user manual](https://www.swift.org/documentation/swift-compiler/). SIL permite transformaciones antes de LLVM; WMO cambia visibilidad de optimización entre archivos. | Referencia para separar optimización semántica y backend. No adoptar SIL ni WMO: Ashe ya posee typed IR y no hay medición de que la unidad de compilación sea cuello de botella. |
| Zig | [Zig language reference: Build Modes](https://ziglang.org/documentation/master/#Build-Modes). Debug, ReleaseSafe, ReleaseFast y ReleaseSmall tienen contratos explícitos; Fast/Small pueden retirar protecciones. | Referencia de UX, no copiar perfiles que deshabiliten traps/checks. En Ashe todos los perfiles propuestos deben preservar los errores definidos. |
| Go | [Go command build cache](https://pkg.go.dev/cmd/go#hdr-Build_and_test_caching), [PGO](https://go.dev/doc/pgo), [compiler optimizations](https://go.dev/src/cmd/compile/README). | Reutilizar ideas de cache de artefactos con claves completas y PGO solo después de perfiles representativos. El cache de Go es específico a sus paquetes/toolchain; no demuestra que Ashe necesite una caché propia. |
| Nim | [Nim compiler usage](https://nim-lang.org/docs/nimc.html), [Nim backend overview](https://nim-lang.org/docs/backends.html). Nim genera C/C++/ObjC/JS; optimización nativa depende en buena medida del compilador seleccionado. | Analogía pertinente para la ruta de backend delegado. No se asume una equivalencia de garantías de ownership ni se infiere rendimiento del generador. |
| Mojo | [Mojo docs](https://docs.modular.com/mojo/), [Mojo language reference](https://docs.modular.com/mojo/manual/). La documentación pública describe compilación y tipos, pero no ofrece suficiente detalle estable para afirmar la implementación interna completa de especialización/LTO. | Referencia de producto/especialización; no basar decisiones de backend en comportamiento no verificable de fuente pública. |
| Clang/LLVM | [Clang Users Manual: LTO](https://clang.llvm.org/docs/UsersManual.html#cmdoption-flto), [LLVM LTO](https://llvm.org/docs/LinkTimeOptimization.html), [Clang PGO](https://clang.llvm.org/docs/UsersManual.html#profile-guided-optimization), [gold/lld LTO](https://llvm.org/docs/GoldPlugin.html), [Debugging with LLVM](https://llvm.org/docs/SourceLevelDebugging.html). ThinLTO/Full LTO requieren bitcode y linker/plugin compatibles; secciones y debug info tienen controles distintos. | Es el lugar actual para optimizar el consumidor. Empezar con opciones nativas del Clang/linker ya requerido. No activar LTO cruzado sobre archives Rust precompilados sin prueba por target. |

Las páginas `master`/`latest` pueden cambiar; cualquier decisión de implementación debe registrar versión exacta de docs y toolchain. No se importó código de referencia ni se añade dependencia.

## 3. Matriz de estrategias por capa

| Capa | Inputs y responsable | Flags/artefactos actuales | Compatibilidad y medición necesaria |
|---|---|---|---|
| Compilador Ashe Rust | Workspace Cargo, rustc y crates Ashe | Perfiles Cargo actuales; cache incremental Cargo; executables del CLI | macOS ARM64/Fedora Linux; medir cold target, warm no-op y cambios por crate. ThinLTO Rust aquí solo optimiza componentes Rust incluidos en el compilador/bridge. |
| Runtime C y bridge Rust | IR del runtime, fuente bridge y archive por target | `clang -O0/-O2` según perfil; `rustc -Copt-level=2 -Cdebuginfo=0`, Release `-Clto=thin`; `libashe_io_bridge.a` | Medir sync/async, archive y enlace. No atribuir al bridge símbolos/instrumentación de `std` que no estén en el archive instrumentado. |
| Semántica, especialización y lowering | AST, análisis, typed IR, instancias monomorfizadas | Especialización explícita, lowering propio; no se observó PGO ni optimización iterativa | Mantener equivalencia semántica. Medir casos genéricos pequeños y grandes, errores, colecciones y async; comparar trabajo del compilador y código emitido. |
| LLVM/código nativo consumidor | LLVM textual y runtime C/bridge async opcional; Clang | flags seleccionadas en `native.rs`; debug metadata emitido por codegen | Clang 22.1.8 macOS/Fedora 44 CI, Clang 23.1.8 nativo Fedora 45. Probar ABI/IR y sanitizadores por toolchain; no asumir mismo comportamiento entre versiones. |
| Enlace y bibliotecas | Objects/archives y bibliotecas del sistema | Clang driver, linker del host, `-pthread`, flags nativas de rustc cuando async | ThinLTO interno de Rust no equivale a LTO Clang final. Para bibliotecas C/C++/Rust precompiladas, mantener enlace nativo como fallback; LTO requiere bitcode coincidente. Swift/Kotlin y Windows no quedan demostrados por IO2-1a. |

## 4. Perfiles y CLI propuestos

**Recomendación:** conservar `Debug` y `Release` ahora; permitir flags avanzadas explícitas solo para diagnóstico/benchmarks hasta tener datos de uso. No crear todavía `Performance` ni `Size`: duplicarían decisiones de safety y soporte antes de demostrar una necesidad.

- `Debug`: optimización baja, símbolos completos y checks de Ashe; sanitizadores en builds de prueba separados.
- `Release`: optimización Clang existente, checks y traps observables intactos, ThinLTO interno del bridge Rust ya aceptado en IO2-1a. No añadir Clang LTO final, PGO, stripping ni eliminación general de DWARF.
- Posible CLI compatible futura: `ashe build --release` sigue igual; opciones de diagnóstico como `--emit-llvm`, `--print-link-command` y medición deben permanecer ortogonales al perfil. No se propone implementación en este encargo.
- `ReleaseFast`/`ReleaseSmall` no son admisibles si convierten overflow/bounds/ownership en UB o suprimen errores definidos. Una optimización solo puede retirar un check cuando una prueba formal/local de redundancia conserva el comportamiento observable.

Costes probables: `-O2`/inlining aumentan tiempo y a veces tamaño; LTO puede reducir duplicación pero sube peak RSS/tiempo de link; DWARF separado reduce artefacto ejecutable pero añade fichero de distribución y matching. Son hipótesis de tradeoff, no resultados de esta rama.

## 5. Arquitectura y compatibilidad

Mantener IR textual y Clang. Para cada target, preferir objetos nativos/archives instalados y enlazar con el toolchain host. Si se explora LTO entre lenguajes, exigir bitcode, triple, data layout y versión de LLVM compatibles; si una biblioteca no ofrece bitcode compatible, usar enlace nativo sin LTO. No requerir Cargo/rustc al compilar un consumidor instalado.

| Plataforma/lenguaje | Estado de evidencia IO2-1a | Regla para futuro |
|---|---|---|
| macOS ARM64 | Enlace Rust staticlib + Clang 22 medido y probado; IO2-1a | Conservar archive nativo como fallback. Revisar `libSystem`, `ld64` y firmas de IR al cambiar LLVM. |
| Linux x86_64 | Fedora 44 CI y Fedora 45 nativo para gate del stub IO2-1a; no es evidencia del bridge funcional IO2-1b | Revalidar Clang/LLD/GNU ld por distro; no transportar resultados de TSan stub al bridge Rust. |
| Linux ARM64 | Workspace/container evidencia previa; sink IO2-1b nativo no demostrado | Requerir runner/host real antes de prometer compatibilidad del sink. |
| Windows | No demostrado | No anunciar; faltan toolchain, pthread/runtime y empaquetado. |
| C/C++ externo | El enlace nativo existe; compatibilidad general de ABI no equivale a codegen LLVM | Mantener C ABI privado y scalar-only salvo decisión pública separada. |
| Rust/Swift/Kotlin | Rust private staticlib es caso local; exportación a Swift/Kotlin no validada | Tratar como etapa futura y medir bridge/calling convention/ownership por target. |
| Tokio/Reqwest/Axum | No implementados en la base de estudio | Tokio requiere gate IO2 separado; Reqwest/Axum posteriores. El bridge no debe fijar scheduler ni ABI de provider. |
| Sanitizadores y debug | C/LLVM puede instrumentarse con Clang; std Rust depende de sysroot/toolchain | Verificar hooks en cada objeto real. No declarar TSan del bridge hasta instrumentar dependencias Rust relevantes. |

## 6. Infraestructura reutilizable

- `benchmarks/README.md`, `benchmarks/measure_cli.py` y los scripts por paquete ya verifican salida y capturan tiempos; ampliar fixtures solo si hay una hipótesis concreta.
- `docs/performance.md` conserva host, toolchain, hashes, muestras, p50/p95 y resultados previos. Reutilizar su disciplina de pares intercalados y exact-output.
- Cargo provee incrementalidad/cache para el compilador Rust; Clang/linker proveen optimización, LTO y PGO nativos. Antes de implementar una cache Ashe, medir si compilación repetida de proyectos es cuello de botella y qué entradas se invalidan.
- `llvm-size`, `llvm-nm`, `llvm-objdump`, linker map y `cargo build -vv` son suficientes para atribución inicial de código y flags. No crear herramienta permanente si los comandos existentes producen la evidencia necesaria.
- No añadir Miri/Loom/dependencias de benchmark por esta estrategia; evaluar por separado en las etapas donde exista modelo compatible.

## 7. Plan de benchmarks reproducibles

Workloads: programa sync pequeño/grande; async con wake externo simulado; CPU; genéricos con 1/64/1024 instancias; `String`/`Array` y allocations; grupos concurrentes; FFI; proyectos con módulos pequeños/grandes. Cada fixture debe validar stdout exacto, stderr vacío y exit status antes de medir.

Separar: (a) CLI cold target y warm Cargo; (b) recompile tras edición de parser, codegen, runtime o bridge; (c) compile/link nativo; (d) arranque/ejecución; (e) archive, CLI y consumidor binario; (f) RSS y asignaciones. Reportar build limpio (definir qué caches se limpian), incremental por edición y caliente; no mezclar.

Diseño estadístico: al menos 30 pares intercalados para tiempos regulares, orden aleatorio o alternado, guardar todas las muestras y hashes. Informar p50/p95, delta pareada, IC 95% bootstrap de mediana y tamaño n. Para colas p95 usar más muestras si el CI resulta inestable. Si workloads difieren en semántica/cantidad de trabajo, no comparar ratios.

Comparar con Rust/Swift/Zig/Go/C++ solo programas equivalentes en safety, errors, allocations, concurrency, toolchain, flags y host. Mostrar por separado overhead del arranque y trabajo útil. Las mediciones futuras IO2-1b/Tokio deben incluir latency wake-to-resume, throughput, polls/CPU idle, allocations/bytes por operación, build/link, RSS y sync no-regression; IO3 debe medir I/O real incluyendo server, DNS/TLS y payload, sin mezclar latencia de red con scheduler.

## 8. Roadmap de optimización

| Etapa/opción | Clase | Beneficio esperado / coste | Criterio de aceptación y reversión |
|---|---|---|---|
| Reutilizar Clang Release/Debug y Cargo incremental | Disponible, bajo riesgo, necesario antes de estabilidad | Beneficio directo con baja complejidad; medir flags efectivas y reproducibilidad | Aceptar solo si perfiles siguen checks y builds repetibles; revertir flags si cambian semántica o suben coste sin beneficio medido. |
| ThinLTO interno del bridge Release | Disponible, aceptado en IO2-1a | Menor archive, coste de compile bridge; no es cross-language LTO | Mantener para target probado; revalidar plataforma/artefacto y DWARF ante cambio de rustc. |
| Medir IO2-1b con consumidor real | Necesario antes de estabilidad async | Latencia y memoria del sink; coste de harness y toolchains | Comparar contra `985a904` con mismo workload; rollback si sync paga coste o hay pérdida de wake/cleanup. |
| ThinLTO final/Full LTO Clang | Experimental | Puede optimizar cruzando módulos; alto coste, bitcode/versiones y linking | No activar hasta demostrar bitcode compatible por plataforma y mejora reproducible; fallback nativo debe existir. |
| DWARF split/strip | Experimental | Menor binario/paquete; distribuye símbolos extra y complica matching | Solo con distribución que instale symbols y tests de backtrace/debug exactos. |
| PGO | Largo plazo | Puede mejorar hot paths; entrenamiento, perfiles por workload y reproducibilidad | Requerir suite de workloads representativa, perfiles reproducibles y mejora robusta; no degradar casos fríos ni seguridad. |
| `Size` profile | Largo plazo | Binarios pequeños; coste UX/QA y posible peor velocidad | Crear solo con demanda de distribución embebida medida; checks de safety iguales. |
| Cache incremental de módulos Ashe / compilación paralela | Experimental, potencialmente alto coste | Puede mejorar proyectos grandes; invalidación/cache/versionado complejos | Medir cuello de botella real primero; propuesta de claves, corrupción, aislamiento y reproducibilidad antes de construir. |
| MLIR, nuevo backend o LTO adicional | Descartado en este horizonte | Coste y superficie amplios sin necesidad evidenciada | Reabrir solo con requerimiento y benchmarks que LLVM textual/Clang no satisfagan. |

Al cierre de v0.9: congelar evidencia de sync/IO, costes del sink y distribución; no fijar budgets no aprobados. Al ampliar el núcleo: re-medición por nueva clase semántica y optimización. Antes de v1.0: estabilidad de perfiles, debug info, reproducibilidad y compatibilidad de targets; no convertir propuestas en compromisos sin gate.

## 9. Riesgos y decisiones que requieren autorización

- Elegir/comprometer perfiles extra, flags públicas o políticas de `strip`.
- Activar ThinLTO/Full LTO entre Clang y artefactos Rust o exigir LLVM compatible entre toolchains.
- Cambiar el formato distribuido, introducir caches persistentes o PGO.
- Declarar Windows/Linux ARM64/Swift/Kotlin/async support sin pruebas nativas de esas rutas.
- Establecer presupuestos de rendimiento como gate de release.

**Conclusión del estudio:** la estrategia de menor riesgo es seguir delegando optimización nativa a Clang y compilación del compilador Rust a Cargo/rustc, conservar los dos perfiles y ThinLTO interno del bridge Release, y medir IO2-1b antes de añadir infraestructura. No hay evidencia en esta auditoría para nuevos perfiles, PGO, caché propia o LTO cruzado. Esta recomendación no constituye un GO de IO2-1b ni autoriza Tokio.
