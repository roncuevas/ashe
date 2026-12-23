# IO2.5 — Scalability & Runtime Hardening

**Estado:** investigación local en curso; no autoriza cambios arquitectónicos de producción ni IO3.

## Alcance

Este estudio parte de `main` `6c2979f872ec5f3bcf3172426aa02158db4ab2aa` y separa la evidencia histórica del probe Tokio directo de la nueva ruta end-to-end. El probe directo en [`benchmarks/io2-tokio-scale/`](../benchmarks/io2-tokio-scale/) no atraviesa Ashe y se conserva como referencia de scheduler. La evidencia end-to-end se registra en `benchmarks/results/` con fuente, commit, toolchain y muestras crudas.

La ruta examinada es Ashe → LLVM textual → runtime C y ready queue → archive Rust real → sink → Tokio `current_thread` → notificación → continuación Ashe. El executor y las colas existentes siguen en C/LLVM. No se modificó la gramática ni la ABI pública.

## Harness end-to-end

`crates/ashe-cli/tests/tokio_scale.rs` genera fuentes válidas con gramática existente. La carga simultánea usa funciones Ashe de fanout estático en taskgroups anidados; esto evita la forma `async const` dentro de un loop, que el codegen actual rechaza con `UnsupportedAsyncSyntax`. La carga secuencial await-ea N timers desde una función async Ashe. Ambas enlazan el archive Rust real y ejecutan timers Tokio de 2 ms.

El fixture de escala es separado del fixture Tokio de ocho jobs. Tiene capacidad máxima de 10.000 jobs y afirma que cada timer completa y vuelve a código Ashe exactamente una vez. La continuación Ashe llama una exportación FFI privada disponible solo en el build de benchmark, para tomar el tiempo monotónico guardado en la notificación. El measurement de wake-to-continuation incluye desde el wake aceptado por el sink hasta la llamada Ashe posterior a `await`.

Los contadores se habilitan únicamente con `ASHE_IO2_BENCH_INSTRUMENT=1`, que añade `--cfg io2_bench_instrumentation` al build anidado del bridge. Sin esa variable, el módulo, las exportaciones métricas y su coste no se compilan. El runtime C mantiene sus hooks de producción intactos; la correlación de resume la hace el consumidor Ashe de benchmark mediante el handle opaco retenido.

El bridge recoge por ejecución: comandos enviados/procesados por tipo; backlog lógico actual y máximo; operaciones activas y máximo; wakes aceptados, duplicados y descartados; runtimes/hilos creados y activos; tiempos de runtime, driver-startup, drop y shutdown; duración agregada de adquisición de locks; notificación→consumo del evento; handles liberados; handles activos en el registro; timestamps de resume pendientes. El fixture recoge completions, polls, cancel callbacks, reanudaciones Ashe, timers y wake-to-continuation, peak RSS (`getrusage`), CPU de proceso y duración del owner.

### Precisión y coste de instrumentación

- El backlog es una cuenta lógica de comandos enviados que aún no llegaron al dispatch, con incremento antes del `send` y rollback cuando falla. Es una cota de mensajes pendientes/en tránsito, no un muestreo del buffer interno de Tokio.
- La métrica de mutex es el tiempo transcurrido alrededor de `Mutex::lock`, incluyendo overhead de llamada aunque no haya contención; no es tiempo de bloqueo de kernel aislado.
- `getrusage` normaliza el peak RSS a bytes. CPU cubre el proceso desde constructor del fixture hasta el reporte de salida e incluye owner y driver, por lo que no es CPU idle pura.
- El código instrumentado añade atomics relaxed, lecturas de `Instant`, mapas/vectores de timestamps y llamadas FFI privadas. No atribuir sus latencias a un build normal. La instrumentación puede elevar memoria y serialización; el reporte conserva su coste como limitación.
- El contador de `polls` C incluye una invocación inicial pendiente y una invocación al volver READY por timer. `polls == 2 × operations` prueba ausencia de polling repetido en estas cargas; no generaliza a otros providers.

## Canal Tokio actual y límites estructurales

`tokio_provider.rs` usa un `unbounded_channel` por sink y un runtime `current_thread` de larga vida en un hilo dedicado por sink. `DRIVERS` es un registro global con mutex. El owner envía `Start`, `Cancel` y `Shutdown`; cada tarea envía `Finished` al destruir su guard. Se crea el runtime lazy en el primer timer. No existe runtime por operación.

Para N operaciones activas, el camino actual envía como máximo un `Start` por operación, el C provider emite una cancelación durante la transición de cancelación y cada tarea emite un `Finished`; además hay un `Shutdown` por sink. Estas reglas dan una cota proporcional a N para un lote, no una cota absoluta de memoria: el runtime no limita N, el canal no tiene capacidad, y una sucesión de lotes puede generar trabajo mientras el driver queda atrás. `try_reserve` en el sink no limita admisión de operaciones. Por tanto, el código actual no demuestra un límite de memoria global.

No se cambió a canal bounded. `blocking_send` podría bloquear al owner que debe drenar y reanudar, y un `try_send` fallido para `Cancel`, `Finished` o `Shutdown` puede perder progreso/acknowledgement. Una solución bounded necesita una vía de control reservada o una prueba de admisión/backpressure que no detenga el owner; eso es una decisión de arquitectura, no un parche de medición.

## IO2.5-B — índices de identidad y perfil diagnóstico (2026-12-23)

El baseline de esta fase es el merge de PR #49, `e51723719c696937da3daa447cecbf7829165516`. Los cambios se encuentran en la rama local `perf/io2-5-profiling`; las muestras citadas se tomaron en macOS 27.3.1 ARM64 con Rust/Cargo 1.99.1 y Homebrew Clang 22.1.8. No forman parte del baseline ni de CI hasta integrarse.

El perfil diagnóstico confirma que `frame_slot_locked`/`find_frame_task` es el camino cuadrático dominante: a 1.000 operaciones inspeccionó 3.283.737 slots; a 10.000, 314.339.616. El perfil de 10.000 registró 342.147.901 adquisiciones de mutex y 10,51 s acumulados alrededor de `pthread_mutex_lock`; ese tiempo incluye llamadas sin contención y el coste de reloj/atomics, por lo que no equivale a bloqueo de kernel. De 20.000 eventos, el lookup de operación recorrió cero grupos y slots y usó 77.988 probes del índice. El owner diagnosticado duró 23,27 s, pero la instrumentación temporal distorsiona fuertemente la latencia y no se usa como resultado normal.

El candidato reemplaza en Rust los barridos `operations.values().any(...)` y `pending.retain(...)` por conteos de operaciones activas por grupo e identidad hash; el retiro deja cookies tardíos para descarte al drenarlos. En C, un índice owner-only de cookie a grupo/slot/generación elimina los barridos de `runtime_groups` y slots de `process_sink_event`. El índice se crea, modifica y consulta solo en el owner; el evento sigue validando cookie, generación y slot bajo el mutex del grupo antes de tocar la operación. No se agregó un índice de frames: el perfil muestra que ese sigue siendo el hotspot de orden cuadrático, pero un índice adicional requiere resolver y probar la identidad/lifetime de frames compartidos entre grupos; el experimento previo se retiró tras bloquear un consumidor anidado.

### Medición no instrumentada, pares alternados

Cinco pares por tamaño, baseline/candidato alternados, consumidores y fixture iguales, métricas/diagnóstico/allocation tracking apagados. Las diferencias son candidato menos baseline; los intervalos bootstrap son al 95% con cinco deltas y, por ello, se interpretan como evidencia inicial.

| Operaciones concurrentes | Owner p50 baseline → candidato | Delta emparejado (IC 95%) | RSS pico mediano delta | Lectura |
| ---: | ---: | ---: | ---: | --- |
| 100 | 4,735 → 4,745 ms | +0,010 ms (−0,369 a +0,666) | +64 KiB | Sin señal de latencia |
| 250 | 8,499 → 8,284 ms | −0,436 ms (−2,559 a +1,233) | +48 KiB | Inconcluso |
| 500 | 18,484 → 17,119 ms | −1,611 ms (−4,712 a +0,667) | +160 KiB | Inconcluso |
| 1.000 | 46,472 → 45,555 ms | −1,972 ms (−5,882 a +4,009) | +176 KiB | Inconcluso |
| 2.000 | 326,435 → 303,909 ms | −20,062 ms (−45,900 a −18,003) | +480 KiB | Mejora observada; IC no cruza cero |
| 5.000 | 1,239.844 → 1,144.178 ms | −101,545 ms (−116,308 a −85,186) | +896 KiB | Mejora observada; IC no cruza cero |
| 10.000 | 4,000 → 3,669 ms | −330,625 ms (−346,831 a −297,652) | +1,62 MiB | −8,27%; IC no cruza cero |

El owner span mejora de forma consistente desde 2.000, aunque el runtime todavía no es lineal por el barrido de frames. En 100–1.000 no se demuestra una mejora de latencia; el candidato eleva RSS en esas muestras. La tabla se basa en [`pares sin instrumentación`](../benchmarks/results/macos-arm64-io2-5-index-paired-no-instrumentation-2026-12-23.json) y [`extensión emparejada`](../benchmarks/results/macos-arm64-io2-5-index-paired-extension-2026-12-23.json). El archivo [`wake latency emparejada`](../benchmarks/results/macos-arm64-io2-5-wake-latency-paired-2026-12-23.json) agrega p50/p95/p99 descriptivos por timer y diferencias emparejadas por proceso. A 10.000, el wake→Ashe p50 emparejado baja 273 ms (IC 95% −304 a −251 ms); estos eventos comparten owner/sink y no son observaciones independientes.

En la campaña instrumentada para latencia (runtime diagnostics y allocation tracking apagados), las medianas por proceso a 10.000 fueron: wake→Ashe p50/p95/p99 2.837/3.080/3.082 s en baseline y 2.565/2.788/2.791 s en candidato; owner 4,038/3,690 ms; CPU 4,093/3,746 ms; RSS 12,06/13,01 MiB. A 1.000, wake→Ashe fue 30,70/33,70/33,97 ms frente a 29,01/31,78/32,04 ms; owner 49,59/46,91 ms; CPU 55,79/53,19 ms; RSS 3,30/3,55 MiB. La tasa calculada `N / owner_span_p50` es aproximadamente 2.477→2.710 operaciones/s a 10.000 y 20.165→21.316 operaciones/s a 1.000; es una derivación de batch, no un contador independiente de throughput. Los cinco procesos emparejados sustentan el delta; los timers dentro de cada proceso comparten owner y no permiten inferencia independiente de cola.

### Cobertura de presión y límites

- La prueba determinista usa un total de 1.000 operaciones por muestra, con cancelación efectiva de 100, 500 y 1.000 timers (10%, 50%, 100%). Un grupo separado espera timers cortos y una barrera antes de cancelar los largos. La regresión corregida pasó en 341,39 s y valida acknowledgements, continuaciones, liberaciones y ausencia de reanudación fuera del owner. El resultado anterior de 132 s probó 10, 50 y 100 operaciones, por lo que no acreditaba esos porcentajes.
- Un consumidor C/Ashe valida dos sinks simultáneos y ocho ciclos de creación/cierre; el test Tokio focal pasó con el bridge real. El fixture del timer comprueba CPU de proceso en espera inferior al 80% del wall time, y las cargas existentes observaron exactamente dos polls por timer, no busy polling.
- El harness de escala alcanza 10.000 operaciones simultáneas, no una saturación artificial del canal. La máxima profundidad observada fue 45–63 comandos en las campañas citadas. Esto no impone límite de memoria. No se probó una cota dura bajo productores deliberadamente más rápidos que el driver; el canal unbounded sigue siendo un riesgo documentado.
- Cada campaña válida termina con cero operaciones, handles o timestamps pendientes observables. No se midió RSS recuperado por operación aislada; `getrusage` reporta máximo del proceso y no puede demostrar retorno del allocator al sistema operativo.
- Se conserva el runtime por sink y el canal unbounded: no hay evidencia suficiente para introducir backpressure/otro modelo de runtime. No se adopta el índice de frames por el riesgo de lifetime/identidad y la regresión previa de grupos anidados.

Las muestras de perfil previas [`runtime-diagnostic final 1.000`](../benchmarks/results/macos-arm64-io2-5-runtime-diagnostic-final-1000-2026-12-23.json) y [`runtime-diagnostic 10.000`](../benchmarks/results/macos-arm64-io2-5-runtime-diagnostic-10000-2026-12-23.json) subcontaban `frame_resumes` cuando los resumes se anidaban; se conservan como evidencia histórica, pero no se usan para ese contador. Las mediciones corregidas [`1.000`](../benchmarks/results/macos-arm64-io2-5-runtime-diagnostic-corrected-1000-2026-12-23.json) y [`10.000`](../benchmarks/results/macos-arm64-io2-5-runtime-diagnostic-corrected-10000-2026-12-23.json) registraron 3.521 y 36.141 pares, respectivamente, y cero timestamps descartados. Un test de consumidor real invoca dos pares anidados de forma determinista y comprueba que ambos se cuentan. El timestamp vive en una pila TLS diagnóstica separada, no en `AsheIoResumeContext`: el layout de este último también es declarado por el LLVM generado. Esa pila asigna/libera un nodo por resume solo en builds diagnósticos; el contador de timestamps descartados expone fallos de asignación/pareo. Este overhead no está presente en builds normales. El runner solo publica `bridge_profile_p50` si están activadas tanto las métricas del bridge como el diagnóstico C; con bridge metrics off devuelve `null` en vez de presentar los stubs como mediciones.

### Gates ejecutados en este árbol

Tras corregir los dos hallazgos, `cargo test --workspace --locked` con Homebrew Clang 22.1.8 pasó con 581 pruebas y una ignorada (55 suites, 444,16 s); `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check` y `git diff --check` pasaron. Las suites focales pasaron con 34 pruebas. Tras el tercer hallazgo, `python3 -m unittest discover -s benchmarks -p 'test_*.py'` pasó 37 tests. Los fuzzers lexer/parser/package_manifest completaron campañas locales de 30 s cada uno sin crash. El Clang predeterminado de Xcode 21.0.0 no acepta el `llvm.coro.end` generado por estas pruebas y emitió además `AddressSanitizer: detect_leaks is not supported on this platform`; por eso se usó Clang 22.1.8 para el workspace completo, sin desactivar sanitizadores.

Una ejecución TSan local ya existente en esta rama usó nightly aislado, `rust-src` y sysroot Rust instrumentado y pasó los cuatro tests `tokio_provider`; los objetos del archive Rust real y `std` contenían hooks `__tsan_*`. Esa ejecución no sustituye Fedora físico ni una campaña de estrés prolongada. La validación multi-sink bajo ASan también pasó en el trabajo anterior del mismo código funcional; la suite completa con Clang 22 cubrió nuevamente los tests ASan/UBSan disponibles.

El diagnóstico y los datos crudos están en `benchmarks/results/macos-arm64-io2-5-*.json`. Los archivos con `runtime-diagnostic` habilitan métricas C/Rust de test y no representan coste de producción. El benchmark no instrumentado y el código del candidato tienen fuentes/hash registrados en cada par. La investigación no acredita macOS más allá de este host ni ejecución física Fedora.

## Comparación de alternativas

| Opción | Evidencia/beneficio | Riesgo/coste | Dictamen IO2.5 |
| --- | --- | --- | --- |
| A. Canal unbounded actual | Simple, no bloquea productor; permite que owner y driver avancen sin espera de capacidad. | Sin límite de bytes explícito; cola sólo limitada por llegadas/progreso y RAM. Las muestras end-to-end deben mostrar profundidad máxima observada, no una garantía. | Mantener para medir; no declarar escalabilidad sin límite. |
| B. Canal bounded | Capacidad fija de comandos y backpressure explícito con Tokio `mpsc`. | Debe preservar progreso de cancel/finish/shutdown; bloqueo del owner puede deadlockear el executor. | No implementar sin modelo de reservas/prioridad y una regresión determinista. |
| C. Limitar operaciones activas | Relaciona número de tareas y comandos a un límite. | Requiere una política visible/observable de rechazo o espera; la gramática no definela. | No adoptar sin semántica IO0/Ashe aprobada. |
| D. Coalescer comandos | Podría quitar cancelaciones duplicadas en casos que existan. | `Start` ya se emite una vez por operación y `Finished` una vez por guard; no hay evidencia de ráfagas duplicadas. No elimina crecimiento de trabajos únicos. | No añadir complejidad por adelantado. |
| E. Runtime compartido | Puede reducir hilos/runtime cuando hay muchos sinks. | Contención y aislamiento de shutdown; un thread current-thread compartido serializa sinks. Aún no se ha medido costo por sink ni cantidad de sinks en programas reales. | Evaluar sólo si la carga multi-sink demuestra necesidad. |

## Muestra end-to-end macOS ARM64

La campaña Release instrumentada intercalada y fingerprinted está en [`macOS ARM64 IO2.5 end-to-end`](../benchmarks/results/macos-arm64-io2-5-ashe-e2e-scale-release-fingerprinted-2026-12-23.json). Fue ejecutada desde el árbol de trabajo `e2eb5d005c7efd4bb1fba648bd08ed5bde162257` con `worktree_dirty=true`; el artefacto incluye hashes SHA-256 de las fuentes del bridge/build/harness, del archive Rust enlazado y de cada consumidor nativo. Host macOS 27.3.1 ARM64, Rust/Cargo 1.99.1, Rust LLVM 23.1.1, Clang 22.1.8; tres procesos por modo y tamaño. Primero se compilaron todos los consumidores; las 30 ejecuciones después alternaron rondas en orden directo e inverso. La fuente se generó, analizó, bajó y emitió una vez por workload. Los artefactos [`medición inicial`](../benchmarks/results/macos-arm64-io2-5-ashe-e2e-scale-release-2026-12-23.json) y [`intercalado previo`](../benchmarks/results/macos-arm64-io2-5-ashe-e2e-scale-release-interleaved-2026-12-23.json) se conservan para historial y no sustentan la tabla final. El Clang Apple 21.0.0 predeterminado rechazó el IR generado, por lo que sus intentos fallidos se excluyeron.

| Modo | N timers | Ashe parse/analyze/lower/emit p50 | Clang compile/link | Timer start→owner READY p50 | Wake→sink drain p50 | Wake→continuación Ashe p50 / p95 / p99 | Owner span p50 | Cola max | RSS peak p50 | CPU proceso p50 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Concurrente | 1 | 1.06 ms | 516 ms | 3.847 ms | 6.4 µs | 14.5 µs / n.a. / n.a. | 3.85 ms | 1 | 1.95 MiB | 0.24 ms |
| Concurrente | 10 | 1.89 ms | 618 ms | 3.790 ms | 16.3 µs | 34.5 µs / 474.6 µs / n.a. | 3.90 ms | 10 | 1.95 MiB | 0.31 ms |
| Concurrente | 100 | 2.69 ms | 697 ms | 4.165 ms | 116 µs | 364 µs / 859 µs / 912 µs | 4.84 ms | 61 | 2.16 MiB | 1.50 ms |
| Concurrente | 1.000 | 3.46 ms | 784 ms | 21.167 ms | 18.65 ms | 30.09 ms / 47.91 ms / 49.46 ms | 45.37 ms | 132 | 3.33 MiB | 50.11 ms |
| Concurrente | 10.000 | 4.27 ms | 888 ms | 1.886 s | 1.883 s | 3.050 s / 3.295 s / 3.306 s | 4.26 s | 63 | 11.95 MiB | 4.32 s |
| Secuencial | 1 | 0.92 ms | 485 ms | 3.994 ms | 9.2 µs | 20.5 µs / n.a. / n.a. | 4.03 ms | 1 | 1.94 MiB | 0.77 ms |
| Secuencial | 10 | 0.86 ms | 479 ms | 3.802 ms | 16.5 µs | 26.3 µs / 102.9 µs / n.a. | 37.93 ms | 1 | 1.95 MiB | 1.62 ms |
| Secuencial | 100 | 0.86 ms | 476 ms | 3.808 ms | 17.2 µs | 26.3 µs / 49.3 µs / 115.7 µs | 376.72 ms | 2 | 2.02 MiB | 7.88 ms |
| Secuencial | 1.000 | 0.86 ms | 479 ms | 3.815 ms | 20.5 µs | 29.5 µs / 85.3 µs / 286.8 µs | 3.85 s | 2 | 2.27 MiB | 82.72 ms |
| Secuencial | 10.000 | 0.86 ms | 480 ms | 3.816 ms | 20.5 µs | 29.5 µs / 76.2 µs / 296.6 µs | 38.24 s | 2 | 3.83 MiB | 829.88 ms |

El percentil de latencia es por timer, con `N × 3` observaciones; en N=1 y N=10 no se informa p99. Estas observaciones comparten sink y owner, así que los percentiles altos describen el batch, no observaciones independientes. Los tiempos de proceso completo incluyen arranque y shutdown; sus tres réplicas tienen dispersión alta y no se presenta p95. La ejecución secuencial retira cada operación antes de empezar otra. El caso concurrente programa 10.000 timers y alcanzó un máximo medido de 9.918 operaciones activas simultáneas, con exactamente un runtime y un hilo driver por proceso. Cada consumidor reportó `2 × N` polls, `N` completions, `N` continuaciones Ashe y cero continuaciones fuera del owner. Al terminar quedaron cero operaciones activas, cero comandos pendientes, cero handles en el registro, cero timestamps de resume, cero runtimes y cero hilos driver activos.

El archive Release con instrumentación mide `6,981,688 B`; los consumers de N=1 a N=10.000 miden `935,112–968,808 B`. Esos bytes incluyen el cfg de métricas y no son tamaños de producción. El informe IO2 integrado registró `6,967,344 B` para el archive normal, así que la instrumentación agrega `14,344 B` al archive en esta combinación. La medición no cambia el archive normal ni consumidores sync. El tiempo Ashe de la tabla excluye invocación de CLI/lectura del archivo; Clang compile/link mide el consumer nativo y el archive Rust. No se confunde con build de Cargo del compilador.

El probe Tokio directo histórico (`3` corridas, `25` batches por fanout, deadline común de 2 ms) mostró para N=10.000 lag p50 de 3.32–3.80 ms. No se resta ese valor de Ashe: no tiene bridge, driver, comandos, callbacks ni el mismo patrón de timer (el timer Ashe inicia un deadline relativo por operación y su owner registra/reanuda una jerarquía de taskgroups). No hay aún un workload de escala equivalente del provider simulado IO2-1b. Los datos del probe directo son una referencia contextual, no una comparación de rendimiento causal.

## Presión y cancelación

El workload simultáneo de 10.000 timers ejercita producción rápida de `Start`, scheduling de Tokio y backpressure implícito por el driver concurrente. El workload secuencial verifica que operaciones repetidas reutilizan el driver y no acumulan más de una operación activa en la forma probada. Ambos esperan todos los futures, revisan cada continuación Ashe y requieren cero operaciones/handles/runtimes/hilos/resume timestamps pendientes.

Esta era la cobertura antes de IO2.5-B. La prueba de cancelación masiva corregida ahora ejecuta 100/500/1.000 cancelaciones de 1.000 operaciones, la prueba multi-sink cubre dos sinks y ocho rondas de creación/cierre, y las pruebas Tokio focales cubren completion/cancelación y acknowledgements de shutdown. Siguen pendientes la saturación artificial de comandos, una carga sostenida de productores más rápidos que el driver y mediciones de memoria recuperada por el allocator. No se afirma un límite de memoria ni se recomienda cambiar el canal.

## Comparabilidad y recomendación provisional

El probe directo Tokio existente usa batches con deadline compartido y un runtime en el hilo del proceso; el provider Ashe tiene un hilo driver, comandos por operación, sink Rust, handles FFI, taskgroups anidados y reanudación owner. Sirve como techo/línea de referencia, no como comparación causal equivalente. El provider simulado IO2-1b no tiene actualmente un workload de timer equivalente ni las mismas métricas internas; no se inventará una curva comparativa.

El análisis estadístico informa muestras crudas, p50 y bootstrap CI del median para tiempos de ejecución/owner. p95 de tiempos de proceso no se interpreta con menos de 20 ejecuciones. Los percentiles por timer se informan con tamaño de muestra y advertencia: los timers de un mismo batch comparten driver y owner, por lo que no son independientes.

**Dictamen IO2.5-B:** NO-GO para declarar crecimiento lineal o avanzar a IO3 todavía. La integración funcional completa operaciones hasta 10.000, y los índices reducen significativamente el owner span desde 2.000; sin embargo, el lookup de frames sigue siendo cuadrático en el workload medido y aumenta el RSS. La cola unbounded tampoco tiene límite duro demostrado. Las pruebas de cancelación, multi-sink, espera y recursos cierran parte de la presión pendiente; siguen sin probar saturación forzada del canal ni memoria recuperada del allocator.

## Validación local posterior

El párrafo anterior registraba evidencia histórica anterior a PR #49 y a este trabajo de profiling. Para el baseline actual e IO2.5-B, usa los gates y fingerprints de la sección nueva; no combines esos conteos ni los resultados de código distintos.

PR #49 integró el baseline de investigación en `e51723719c696937da3daa447cecbf7829165516`. La rama independiente `perf/io2-5-profiling` parte exactamente de ese commit y no mezcla cambios de switch D1. Los resultados iniciales de IO2.5 continúan anclados a `6c2979f` como evidencia histórica; los resultados nuevos de IO2.5-B registran el código y toolchain por artefacto. Esta fase se midió en macOS ARM64; no se afirma una validación Fedora nativa ni emulada del candidato.
