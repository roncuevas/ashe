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

## IO2.5-C — Frame Lookup Optimization

**Estado:** integrado por PR #51 en `067aa600f7aeb87d37b5e7b603bc82d5ab2f7c10`, basado en el merge de PR #50 `7e4967518024812af904603fdd5bdd19a246e5f1`. Las mediciones usan la misma base limpia y el mismo consumidor generado en ambos worktrees; el candidato añade el cambio funcional y sus pruebas. No se mezclan con el D1 switch migration.

### Causa y arquitectura

`ashe_io_queue_start(queue, slot, frame)` conoce el grupo y slot al registrar cada frame, pero las rutas de selección, resume, park y finish reciben o conservan solo el puntero del frame. `ashe_io_resume_begin`, `ashe_io_prepare_park`, `ashe_io_select_frame_current` y `ashe_io_queue_finish_frame` reconstruían la identidad escaneando slots y, en algunos caminos, taskgroups completos. Para N frames concurrentes, el trabajo acumulado crecía cuadráticamente: en el benchmark baseline, 1.000→10.000 operaciones (10×) multiplicó los slots inspeccionados aproximadamente 95,7×.

Se reutiliza `AsheIoLookupIndex`, ya owner-only y generacional, con una tabla C adicional en la raíz del runtime: clave temporal por dirección del frame vivo; valor de grupo, slot y generación. Cada slot guarda el binding anterior del mismo frame para restaurar la relación de grupos anidados. El owner inserta al registrar y elimina antes de `llvm.coro.destroy`; `queue_destroy` retira cualquier binding restante. El lookup valida grupo, slot, puntero y generación antes de devolver una identidad. Un contador global por runtime falla explícitamente al agotarse `uint32_t`; no hay wrap silencioso. Los productores Tokio no leen ni escriben este índice.

El puntero es una clave temporal del registro de una coroutine viva, no un handle persistido ni enviado a productores. La seguridad frente a reutilización depende del ownership existente y de retirar todos los bindings antes de destruir el frame; la generación valida que la asociación slot/frame restaurada siga siendo la registrada. El contrato del owner impide usar un Future después de su destrucción. Las búsquedas hash son O(1) esperado; la selección shallowest sigue los bindings del mismo frame y por ello cuesta O(d) en la profundidad de grupos anidados, sin recorrer slots no relacionados. No se afirma complejidad O(1) de peor caso para hashing ni O(1) en profundidad arbitraria.

La capa de coroutine común emite `ashe_io_frame_destroying` solo cuando la IR del módulo usa el runtime de I/O. Coroutines frías/síncronas conservan su ruta de destroy original y no necesitan enlace del runtime. El executor, los taskgroups, las colas ready y la reanudación exclusiva en owner no cambian.

### Alternativas revisadas

| Enfoque | Evaluación |
|---|---|
| A. Barrido lineal | Baseline simple, pero queda confirmado como fuente del crecimiento cuadrático y no satisface el objetivo. |
| B. Índice hash frame→binding generacional | Elegido. Reutiliza `AsheIoLookupIndex`, mantiene la tabla owner-only, resuelve el frame en un lookup esperado constante y requiere cambios locales en runtime/codegen. El hash no da una cota de peor caso. |
| C. GroupId/slot/generation transportados directamente | Elimina también el lookup hash, pero hoy `queue_start` conoce identidad mientras los helpers comunes de resume reciben solo el frame. Requiere transportar/guardar el token generacional por el lowering y todas las continuaciones; es una ampliación arquitectónica no necesaria para retirar el barrido demostrado. |
| D. Identidad en el contexto de resume | Dirección futura prometedora: el dispatcher ya conoce group/slot cuando selecciona un child. Haría falta propagar identidad por helpers y awaits de forma coherente, incluidas búsquedas de futures que no están siendo reanudados. No se adoptó sin un diseño de cobertura y medidas. |
| E. Metadata privada dentro del frame | Evitaría la tabla externa, pero exige cambiar layout y acceso de los frames LLVM en todos los caminos de creación/destroy. La generación y owner context deben continuar siendo válidos. |
| F. Índice existente | Se reutiliza la implementación hash/generacional existente en lugar de agregar otra estructura o dependencia. |
| G. Búsqueda adaptativa por tamaño | No elegida: añade una bifurcación y conserva el camino lineal para grupos grandes. El coste de memoria medido se documenta, no se evita con umbrales especulativos. |

Las referencias de arquitectura consultadas explican por qué los runtimes maduros transportan identidad de tarea/continuación en sus objetos o contextos en vez de reconstruirla mediante recorridos globales: [Rust `Future::poll`](https://doc.rust-lang.org/std/future/trait.Future.html), [Tokio `runtime/task/raw.rs`](https://github.com/tokio-rs/tokio/blob/master/tokio/src/runtime/task/raw.rs) y [`scheduler/current_thread/mod.rs`](https://github.com/tokio-rs/tokio/blob/master/tokio/src/runtime/scheduler/current_thread/mod.rs), [Swift `Task.cpp`](https://github.com/swiftlang/swift/blob/main/stdlib/public/Concurrency/Task.cpp), [Go `proc.go`](https://github.com/golang/go/blob/master/src/runtime/proc.go) y [`runtime2.go`](https://github.com/golang/go/blob/master/src/runtime/runtime2.go), y [LLVM Coroutines](https://llvm.org/docs/Coroutines.html) / [`CoroSplit.cpp`](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Transforms/Coroutines/CoroSplit.cpp). Tokio y Go mantienen referencias/identidades de tareas en sus colas; LLVM define el coroutine handle como referencia al frame. Ashe conserva su propio executor y solo usa la tabla para una lookup interna que el contrato actual no transporta directamente.

### Comparación de rendimiento

El harness `benchmarks/compare_io2_frame_lookup.py` ejecutó cinco pares por tamaño, alternando baseline/candidato por ronda, con el consumidor concurrente de timers existente. Cada proceso verificó la salida y el cleanup. Se separaron dos campañas: producción equivalente con bridge metrics, runtime diagnostics y allocation tracking apagados; diagnóstico con los dos primeros activados y allocation tracking apagado. Los intervalos son bootstrap al 95% de la mediana de cinco diferencias emparejadas; muestras por timer comparten proceso, driver y owner. El RSS es peak process RSS, no memoria exclusiva del índice. Host: macOS 27.3.1 ARM64; Rust/Cargo 1.99.1 y Homebrew Clang 22.1.8.

| Operaciones simultáneas | Owner p50 producción, baseline → candidato | Δ emparejado ms, IC 95% | RSS p50 MiB, baseline → candidato | Wake→Ashe p50/p95/p99 ms, diagnóstico, baseline → candidato |
|---:|---:|---:|---:|---:|
| 100 | 5,34 → 5,03 | −0,31 [−0,83; +0,06] | 2,16 → 2,17 | 0,88/1,26/1,28 → 0,25/0,29/0,29 |
| 250 | 5,68 → 5,31 | −0,48 [−0,93; +0,11] | 2,47 → 2,59 | 12,08/13,42/13,63 → 0,64/0,78/0,78 |
| 500 | 11,59 → 6,21 | −5,43 [−7,03; −4,34] | 2,88 → 3,08 | 42,88/46,75/47,02 → 1,15/1,42/1,42 |
| 1.000 | 34,23 → 6,18 | −27,82 [−28,84; −27,78] | 3,53 → 3,97 | 132,30/143,46/143,87 → 1,52/2,30/2,35 |
| 2.000 | 248,46 → 10,22 | −237,06 [−252,26; −228,23] | 5,02 → 6,33 | 1.095,49/1.189,51/1.190,51 → 13,11/13,89/14,03 |
| 5.000 | 921,10 → 21,16 | −900,67 [−909,91; −898,27] | 7,47 → 9,16 | 4.063,08/4.412,94/4.415,33 → 23,58/25,51/25,96 |
| 10.000 | 2.948,68 → 38,46 | −2.913,98 [−2.924,42; −2.869,56] | 11,56 → 14,23 | 12.797,52/13.929,70/13.941,83 → 39,41/47,74/48,40 |

Los p95/p99 describen la distribución dentro de cinco batches, no una cola con miles de réplicas independientes. En la campaña diagnóstica, los scans de slots del baseline fueron 42.499, 321.730, 1.012.883, 3.283.623, 23.267.479, 94.920.875 y 314.316.867 para esos tamaños; el candidato registró cero `frame_lookup_scans`. A 10.000, el candidato hizo 127.195 frame-index lookups y 312.663 probes; a 1.000, 12.895 lookups y 37.257 probes. Los probes/hash y la cadena de bindings no se interpretan como scans de slots. Entre 1.000 y 10.000, owner span creció 86,2× en baseline frente a 6,2× en candidato; esto es una curva observada de este consumidor, no una prueba matemática de complejidad lineal.

En el diagnóstico de 10.000, los locks del runtime acumularon 8,288 s alrededor de `pthread_mutex_lock` en baseline y 7,5 ms en candidato; el contador incluye adquisición no contenciosa y el coste del reloj/atomics, no es CPU bloqueada pura. `register_ns` p50 fue 9,55→7,37 ms y `retire_ns` 5,17→2,59 ms. El tiempo acumulado de `frame_resume_ns` (métrica inclusiva con reanudaciones anidadas) fue 113,12 s→400 ms; no es wall time. El tiempo de `sink_event_ns` fue 34,1→16,2 ms. El provider ejecutó un runtime y un driver por consumidor y el benchmark terminó sin operaciones/handles/resume timestamps pendientes. Esos contadores se leen de la campaña diagnóstica; no se introducen en producción.

En la campaña de producción equivalente, a 10.000 el CPU p50 fue 2,983→50,1 ms, process run 3,067→148,8 ms y throughput derivado `N/owner_span` aproximadamente 3.391→260.000 operaciones/s. Ese throughput es un cociente calculado del batch, no un contador independiente. El link nativo p50 fue 721→753 ms; la emisión Ashe 3,70→3,65 ms. El archive embebido midió 6.971.920 B en ambos candidatos. El consumer tuvo 940,3→940,4 KiB a 10.000; en N=2.000 y 5.000 la diferencia fue +16,3 KiB. El coste de link no mejoró y en estos pares el delta de 10.000 fue +21,3 ms. Los cambios en binary size y link son observaciones de estos artefactos, no una atribución aislada a una sola instrucción.

Con Clang 22.1.8 en macOS ARM64, `sizeof(AsheIoSlot)` pasó de 144 a 168 bytes (+24 bytes por slot) y `sizeof(AsheIoQueue)` de 256 a 296 bytes (+40 bytes por queue); cada `AsheIoLookupEntry` ocupa 32 bytes. El índice crece por capacidad y no se reportó su high-water capacity en el harness. RSS total mediano subió 2,92 MiB a 10.000; esa medición incluye frames, driver, allocator y todo el proceso, así que no se asigna todo el incremento al índice.

Raw paired samples, conservados comprimidos sin pérdida: [producción](../benchmarks/results/macos-arm64-io2-5c-frame-lookup-production-paired.json.gz) y [diagnóstico](../benchmarks/results/macos-arm64-io2-5c-frame-lookup-diagnostic-paired.json.gz). Cada artefacto conserva los hashes de fuente, archive y ejecutable por muestra. El wrapper se documenta en [`benchmarks/README.md`](../benchmarks/README.md); se inspeccionan con `gzip -dc <archivo.json.gz | jq .`.

La rama final añade después de esas campañas una condición exclusiva para TSan que invoca `cargo -Zbuild-std=std`; no cambia builds Release/Debug normales ni la ruta medida. Los campos host/toolchain se incorporaron a los JSON después de la corrida, sin modificar muestras, hashes ni valores medidos. El hash de `build.rs` registrado en cada muestra corresponde a la versión anterior a esa condición TSan; el resto de las fuentes funcionales de frame lookup coincide con el candidato final.

### Regresiones, sanitizadores y límites

La regresión `frame_index_preserves_nested_bindings_and_rejects_stale_addresses` valida que se retire un binding antes de destroy, que la misma dirección de frame no devuelva una asociación retirada, que una nueva generación se registre al reutilizarla, que el grupo profundo sea seleccionable/restaurable y que 64 taskgroups anidados no rompan el binding shallowest. El suite `async_external_wakeup` valida además la llamada codegen `frame_destroying`, el destroy de coroutines frías sin I/O, awaits anidados, cleanup y reanudación de owner. No se añadieron punteros a productores ni colas.

En macOS ARM64, con nightly aislado `1.102.0-nightly (2c3183f9c, 2026-12-15)`, `rust-src`, sysroot TSan construido por Cargo `-Zbuild-std=std` y Clang 22.1.8, pasó el consumidor real `real_rust_wake_sink_drives_ashe_without_queue_pointers` con el bridge real instrumentado. `llvm-nm -u` confirmó hooks `__tsan_` en objetos del archive `ashe_io_bridge`; el helper también compila y ejecuta LLVM generado y runtime C con TSan. No se usó `unsafe-allow-abi-mismatch`. La suite completa focal `async_external_wakeup` pasó 25/25 con `ASHE_IO_BRIDGE_SANITIZER=address`; hooks ASan del objeto Rust se verifican y los consumers Debug/Release instrumentan C/LLVM. El build Address añade UBSan a Clang/C; no se atribuye UBSan a LLVM generado. Los fixtures existentes incluyen controles positivos de los sanitizadores. El workspace pasó 582 pruebas, 1 ignorada, y Clippy/fmt/diff-check no encontraron problemas.

Reproducción del gate TSan real en macOS ARM64 (nightly aislado; requiere Clang 22 y un `CARGO_HOME` escribible con acceso a crates.io):

```sh
rustup toolchain install nightly-2026-12-16
rustup component add rust-src --toolchain nightly-2026-12-16
CARGO_HOME="${TMPDIR:-/tmp}/ashe-cargo-tsan" \
RUSTUP_TOOLCHAIN=nightly-2026-12-16 \
PATH=/opt/homebrew/opt/llvm@22/bin:$PATH \
ASHE_IO_BRIDGE_SANITIZER=thread \
cargo test -p ashe-cli --test async_external_wakeup \
  real_rust_wake_sink_drives_ashe_without_queue_pointers --locked
```

El build-script añade `-Zbuild-std=std` solo en ese modo explícito para compilar `core`, `compiler_builtins` y `std` con el mismo ABI TSan. El stable predeterminado no se altera. Para ASan/UBSan real, cambia el sanitizer a `address` y ejecuta `cargo test -p ashe-cli --test async_external_wakeup --locked`.

La evidencia es macOS ARM64 únicamente para este candidato. No se ejecutó Fedora 44/45 en esta rama; el baseline PR #50 sí tiene Fedora 44 CI y fuzz verdes, que no cubren el candidato. No se afirma ejecución Linux ni Fedora física. LSan no se ejecutó como gate separado. El TSan del bridge real cubre el caso consumidor citado, no toda la suite bajo TSan.

Las fuentes consultadas para esta sección son referencias de diseño, no implementaciones copiadas. Tokio mantiene identidad y scheduling de `RawTask`/`Waker`; Swift Concurrency y Go mantienen objetos de tarea y colas de ejecución; LLVM expone coroutine handles/frame pointers y las transformaciones de split. Para Ashe, la alternativa directa de transportar identidad podría reducir el hash y la cadena de bindings, pero necesita modificación mayor del contexto de resume. El índice elegido elimina los scans medidos con el menor cambio que conserva el executor existente.

**Cierre IO2.5-C:** PR #51 se fusionó en `067aa600f7aeb87d37b5e7b603bc82d5ab2f7c10` después de verificar cinco checks verdes, revisión final de Codex sin hallazgos y cero threads pendientes. Post-merge Fedora 44 CI run `51472700413` y frontend fuzz run `51472700526` pasaron sobre el SHA integrado. Las pruebas de regresión de índice, direcciones stale/reutilizadas y bindings anidados permanecen activas. El coste medido es +24 B/slot, +40 B/queue, hasta +2,92 MiB de RSS de proceso en el batch de 10.000 y aproximadamente +21 ms de link p50 en ese tamaño. El hash ofrece O(1) esperado y no peor caso acotado; la selección shallowest cuesta O(depth). Las mediciones macOS ARM64 pareadas y los JSON de producción/diagnóstico se conservan como baseline. Esto no prueba complejidad lineal matemática, memoria acotada del canal unbounded ni concede GO global de v0.9. El lookup no se seguirá optimizando sin nueva evidencia de profiling.

## IO2.5-D — Provider Hardening, Backpressure & Resource Management

**Estado:** candidato local en `perf/io2-5d-provider-hardening`, HEAD `85e8d9b321288c5b7ad3daf31a9754ae7ccb351f`, basado en `main` `c4b762bebbeda91a56478b98ff33174f740aedea` e incluyendo IO2.5-C integrado por PR #51. No está integrado ni autoriza IO3. El runtime C, el índice de frames, la gramática y la ABI pública no cambian. La evidencia identifica el código funcional por SHA y hash de fuentes; la documentación local posterior no altera esos artefactos.

### Arquitectura y límites

El proveedor reutiliza Tokio 1.54.2: un `mpsc::channel(C)` para `Start`, admisión no bloqueante con `Semaphore::try_acquire_owned`, un `OwnedSemaphorePermit` RAII retenido hasta retirar la operación, y `JoinSet` para observar la terminación/abort de tareas. El owner nunca espera espacio ni se bloquea al enviar. Si no obtiene admisión, devuelve `STATUS_SATURATED` antes de encolar o crear una tarea Tokio; si el canal de trabajo estuviera cerrado, devuelve `STATUS_CLOSED`. `C` queda en 16.384 por defecto para aceptar el consumidor existente de 10.000 timers. El override de capacidad solo se lee en builds de diagnóstico. `Start` adquiere primero el permiso y el lugar de canal con `try_reserve`; ante saturación devuelve el permiso y revierte `tokio_timer_started` antes de volver al runtime C.

Cancel y Retire usan un segundo canal acotado con `2*C + 1` lugares. El bound deriva de los invariantes actuales: como máximo un Cancel coalescido y un Retire por operación admitida; el permiso de admisión no se libera hasta procesar Retire o terminar el cleanup; el lugar adicional reserva Shutdown. Así el máximo de controles pendientes no se basa en una tasa supuesta. `try_reserve` no bloquea el owner. Un envío de control rechazado se contabiliza y falla el sink explícitamente; las pruebas y medidas del candidato esperan cero rechazos. Cerrar ambos senders antes de unir el driver conserva el fallback de desconexión y evita esperar a un receiver ya terminado. El driver mantiene la ruta para acknowledgements; el owner no solicita shutdown mientras haya operaciones/grupos registrados.

| Recurso | Límite aplicado en este proveedor | Límite que no se afirma |
|---|---|---|
| Operaciones admitidas por sink/runtime | `C=16.384`; permiso retenido hasta Retire/cleanup. | No existe todavía un máximo global de sinks o runtimes por proceso. Cada sink conserva el modelo integrado de runtime/hilo dedicado. |
| Comandos Start pendientes | Canal Tokio de capacidad `C`; Start rechazado libera el permiso provisional. | No se cuenta el objeto de operación/handle del owner como recurso del proveedor; el owner lo retira al observar rechazo inmediato. |
| Cancel y Retire pendientes | Canal separado de `2*C+1`; cancel duplicado coalescido; un Retire terminal por operación. | No hay una cola secundaria sin límite. Un invariant violation produce error visible/fail-closed, no pérdida silenciosa. |
| Memoria variable por operación/runtime | No hay payload variable: el timer conserva solo el scalar `delay_ms`; las estructuras/mapas/tareas activas quedan bajo `C`. | No se implementó un presupuesto de bytes HTTP ni una cota absoluta de RSS/allocator. |
| Cancelación | A lo sumo una petición pendiente por operación; `AbortHandle`, `JoinSet` y RAII conservan el permiso hasta completion/cancel acknowledgement y retirement. | No se mide una cota global cuando existen varios sinks simultáneos. |

La admisión pequeña es *load shedding*: no espera a que haya cupo. En el harness, una llamada rechazada completa por una ruta inmediata del fixture; esto verifica la propagación privada de saturación y la liberación de recursos del provider, no define una API pública de error. IO3 debe mapear saturación, runtime cerrado y fallo interno a errores Ashe explícitos antes de aceptar o copiar el body. No se añadió un presupuesto de bytes sin consumidor que lo necesite: los timers no retienen buffers. Antes de Reqwest se requiere reservar el presupuesto antes de copiar bytes al provider, limitar headers/request/response y usar permits RAII para cada buffer. Un presupuesto lógico de bytes tampoco equivale a RSS: allocator, runtime, TLS y buffers del kernel quedarían fuera de esa suma.

### Reutilización y alternativas

| Alternativa | Dictamen |
|---|---|
| Tokio bounded `mpsc` + `try_send`/`try_reserve` | Elegida. Mantiene la frontera FFI síncrona y evita bloquear el owner. |
| `Semaphore` + `OwnedSemaphorePermit` | Elegida para limitar operaciones y devolver capacidad con Drop en success/cancel/panic. La reserva ocurre antes de Start y antes de `JoinSet::spawn`. |
| `JoinSet` | Elegida para conducir joins y aborts con identidad de tarea; mapas existentes asocian `OperationId` con `AbortHandle` y `TaskId`. No es un segundo scheduler. |
| Bounded single queue y todos los comandos | Descartada: saturar trabajo podría impedir Cancel, Retire o Shutdown. |
| `blocking_send` o `send().await` desde FFI | Descartados: pueden bloquear el owner o exigir suspensión asincrónica dentro de una llamada C síncrona. |
| Una cola de control unbounded o tareas por comando | Descartadas: volverían a permitir crecimiento sin límite. |
| Tower `ConcurrencyLimit`/`LoadShed` | Se evaluaron como referencias maduras para readiness, semaphore y rechazo de sobrecarga. Tower modela un `Service` async y su `poll_ready`/error contract; agregar Tower al puente no reduce el estado necesario del owner ni sirve directamente a la frontera C. Reutilizamos los primitivos Tokio ya presentes. |
| Runtime compartido entre sinks | No adoptado: reduce hilos solo con varios sinks concurrentes, pero cambia aislamiento/shutdown y no hay evidencia que justifique el cambio. |

Fuentes consultadas: [Tokio bounded mpsc](https://docs.rs/tokio/1.54.2/tokio/sync/mpsc/fn.channel.html), [`Semaphore`/`OwnedSemaphorePermit`](https://docs.rs/tokio/1.54.2/tokio/sync/struct.Semaphore.html), [`JoinSet`](https://docs.rs/tokio/1.54.2/tokio/task/struct.JoinSet.html), [Tower concurrency limit](https://docs.rs/tower/latest/tower/limit/concurrency/struct.ConcurrencyLimit.html) y [load shedding](https://docs.rs/tower/latest/tower/load_shed/struct.LoadShed.html), [Rust `Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html), [Swift structured concurrency SE-0304](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0304-structured-concurrency.md), [Swift AsyncChannel](https://github.com/apple/swift-async-algorithms/blob/main/Sources/AsyncAlgorithms/Channels/AsyncChannel.swift), y [Go channel semantics](https://go.dev/ref/spec#Channel_types). Tokio `try_send`/`try_reserve` devuelven de inmediato `Full` o `Closed`; `OwnedSemaphorePermit` lleva RAII entre tareas; `JoinSet` asocia/retira joins y aborta las tareas restantes al destruirse. Swift/Go son referencias de semántica; no se copian implementaciones ni se agregan dependencias. Un envío bloqueante de canal Go o una operación async de `AsyncChannel` no encaja directamente en esta llamada FFI síncrona; el rechazo inmediato y explícito es necesario para mantener al owner avanzando.

### Capacidad y evidencia de rendimiento

Los puntos `64`, `256`, `1.024`, `4.096` y `16.384` son límites de admisión, no cantidades equivalentes de buffers preasignados ni presupuestos de bytes. En la matriz final de tres muestras por caso, con 100 timers se admitieron todos desde `C=256`; `C=64` admitió 64 y rechazó 36 por el burst antes de que el driver drenara. Con 1.000 timers, `C=1.024` o mayor admitió todos; `C=256` admitió 256 y rechazó 744. Con 10.000 timers y delay de 500 ms, `C=4.096` admitió 4.096/rechazó 5.904 y `C=16.384` admitió los 10.000; ambas configuraciones liberaron recursos y no rechazaron controles. Owner span fue 535.2/559.0 ms y RSS pico 10.83/18.19 MiB respectivamente. Son tres muestras descriptivas con distinto número de timers admitidos, no una comparación de latencia equivalente ni una capacidad óptima. El default 16.384 preserva la carga actual de 10.000 timers; no se recomienda para HTTP.

El benchmark final compara IO2.5-C `067aa600f7aeb87d37b5e7b603bc82d5ab2f7c10` contra el candidato `85e8d9b321288c5b7ad3daf31a9754ae7ccb351f`, con el mismo consumidor Ashe concurrente, cinco pares alternados, validación de salida y cleanup, macOS ARM64, Rust/Cargo 1.100.1 y Clang 22.1.8. Se reportan por separado builds production-equivalent y diagnósticos. La campaña diagnóstica añade atomics/relojes/métricas; sus latencias no reemplazan las de producción. `peak_rss_bytes` es RSS máximo del proceso completo, no heap exacto del provider. Los percentiles por wake se calculan dentro de cinco lotes correlacionados; no son cinco decenas de miles de observaciones independientes.

| Operaciones | Owner p50 C→D | Delta pareada p50 (IC95%) | CPU p50 C→D | Delta pareada p50 (IC95%) | RSS pico p50 C→D |
|---:|---:|---:|---:|---:|---:|
| 100 | 5.150→5.186 ms | +0.041 ms [−0.161, +0.117] | 1.639→2.198 ms | +0.448 ms [−0.356, +0.812] | 2.20→2.27 MiB |
| 1.000 | 7.383→7.188 ms | −0.206 ms [−0.589, +0.882] | 8.276→10.417 ms | +2.141 ms [+1.556, +5.118] | 3.95→4.11 MiB |
| 10.000 | 44.038→45.819 ms | +1.582 ms [+0.525, +2.475] | 62.981→71.590 ms | +8.959 ms [+7.089, +12.518] | 13.77→14.58 MiB |

En 10.000, el archive subió 122.000 B (7.370.840→7.492.840 B) y el consumidor 54.304 B (965.224→1.019.528 B). Link p50 fue 883.750→884.787 ms; delta pareada +3.966 ms [−3.391, +24.205], compatible con cero. El coste de CPU y memoria está medido y se acepta provisionalmente por la admisión dura y el límite de comandos por sink; no se atribuye todo el RSS al proveedor ni se afirma una cota de RSS. La curva observada con cinco pares no demuestra O(n) matemático.

La corrida diagnóstica separada, con cinco procesos a 10.000, registró 50.000 observaciones correlacionadas. Wake→resume Ashe fue p50/p95/p99 48.994/53.196/53.880 ms; wake→drenado p50 23.052 ms; inicio del timer→poll ready p50 25.467 ms. No son percentiles de muestras independientes. Los resultados y hashes exactos están enlazados en [`benchmarks/README.md`](../benchmarks/README.md).

**Coste/limitación conocido:** la última medición emparejada conserva +14% de CPU p50 y +0.67 MiB de RSS p50 en 10.000 timers; el CI bootstrap de la diferencia de CPU excluye cero. El cambio añade adquisición/devolución de permisos, reservas de canal y estructuras de seguimiento por operación. Esta es una explicación del trabajo añadido por diseño, no una atribución de cada byte/CPU a una función. Se conservan benchmarks previos no finales solo como historial, no como resultado de código final. No se afirma O(n) formal ni una cota global de memoria.

### Preparación IO3 — diseño, no implementación

Se recomienda un `reqwest::Client` asíncrono reutilizado por runtime para connection pooling, construido lazy solo al primer uso HTTP. Mantener `Future`, `Request`, `Response`, `Client`, `Bytes`, TLS y pool dentro de Rust; C transporta handles opacos/valores fijos y el owner actual decide la reanudación. GET/POST iniciales con body request acotado, body response leído internamente por chunks y límite antes de anexar/copiar, errores tipados, timeouts explícitos, sin retry implícito, sin JSON automático ni streaming público.

La auditoría de la documentación/source actual de Reqwest indica que el `Client` mantiene pool y debe reutilizarse; `pool_idle_timeout` y `pool_max_idle_per_host` limitan conexiones idle, pero el default actual documentado para conexiones idle por host es `usize::MAX`. Eso no limita conexiones activas ni memoria de requests. El máximo de operaciones activas y bytes por runtime debe ser una admisión Ashe separada. El timeout total es opt-in en ClientBuilder y cubre la petición hasta el body completo; `connect_timeout` cubre conexión. Los redirects tienen una política por defecto limitada a 10; IO3 debe fijar explícitamente límite y política de downgrade. `ClientBuilder` no demuestra por sí solo una cota completa de tamaño/cantidad de headers: verificar la versión fijada y límites del parser HTTP subyacente. Aplicar límites de entrada en Ashe/Rust antes de asignar/copyar y no confiar solo en truncar un `Vec` después de descargar el body.

Dirección TLS: fijar una feature explícita de Reqwest+rustls en la versión seleccionada, conservar verificación normal de cadena/hostname y raíces apropiadas por target; no habilitar funciones `danger_*`. El conjunto de features y el provider criptográfico deben validarse en macOS/Linux y el grafo de dependencias revisarse por tamaño/licencia. No se elige versión ni backend de raíces en IO2.5-D.

Para consumidores síncronos, el bridge IO2 ya se enlaza condicionalmente. Para async que solo usa timers, IO3 debe probar que no enlaza Client/HTTP/TLS al ejecutable final. La estrategia preferida para validar es un archive interno HTTP separado que reutilice el runtime actual y se agregue solo cuando el IR llama símbolos HTTP; comparar también una sola archive con dead-strip si mantiene el límite de tamaño/tiempo. No adoptar un segundo runtime. Los criterios de aceptación incluyen introspección de symbols/link map, límites antes de allocation, pooling reutilizado, redirects/timeouts explícitos, TLS verificado, saturación tipada, cancel/cleanup y servidor HTTP local determinista.

### Validación local final del candidato

En macOS ARM64 (macOS 27.3.1), el código de proveedor medido quedó en `85e8d9b321288c5b7ad3daf31a9754ae7ccb351f`. El HEAD final del PR `5cc368a4b3e4cbc18002bbac6e602519c04c89f0` solo reformatea aserciones de test y mueve esos tests a `tokio_provider_tests.rs` para cumplir el límite de 1.000 líneas; no cambió la implementación del runtime ni los artefactos medidos. Toolchain: Rust/Cargo 1.100.1 y Homebrew Clang 22.1.8. `cargo test --workspace --locked` pasó con **631 tests passed, 1 ignored**. `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check` y `git diff --check` pasaron. Los suites `tokio_provider` y `tokio_cancellation_scale` pasaron 41 tests en 349.15 s; el último incluye cancelación masiva al 10%, 50% y 100% sobre 1,000 operaciones. `native_io_bridge` pasó y demuestra que el consumidor instalado compila/ejecuta async con el bridge y sync sin el símbolo/dependencia del bridge, con Cargo y rustc ausentes del PATH aislado.

`cargo package --workspace --no-verify --offline --allow-dirty` y `scripts/verify-crate-archives.py` validaron los nueve archives. Una instalación limpia temporal con Cargo 1.100.1 ejecutó consumidores sync y async usando solo las herramientas nativas expuestas en un PATH temporal. Los fuzzers locales `lexer`, `parser` y `package_manifest` pasaron 30 s cada uno bajo `nightly-2026-12-16`; la iteración final reportó 516,327 inputs. El primer intento con stable se detuvo antes de compilar porque cargo-fuzz requiere nightly para `-Zsanitizer=address`; no cuenta como fuzz. El workspace incluye y pasó sus pruebas ASan/UBSan disponibles con Clang 22. La prueba real del bridge con TSan se reutiliza de la campaña de este mismo candidato: nightly aislado 1.102.0, `rust-src`, `-Zbuild-std=std` y sysroot instrumentado; su alcance es el consumidor real focal, no toda la suite ni el runtime C/LLVM completo bajo TSan.

La primera ejecución de Fedora 44 CI falló porque el provider superaba el umbral de 1.000 líneas (`tokio_provider.rs` tenía 1.041). Se resolvió moviendo los tests a `tokio_provider_tests.rs`; el HEAD final pasó Fedora 44 CI run `51531829330` y los tres fuzz jobs del run `51531829366`. Codex revisó `5cc368a4` sin hallazgos y la API de GitHub reportó cero review threads. Esta es Fedora 44 en contenedor, no Fedora 45 físico. El checkout principal permaneció intacto. Los artefactos enlazados arriba tienen commit de fuente y hashes registrados; el split posterior afectó únicamente la ubicación/formato de los tests, no la lógica medida.

**Dictamen de esta etapa:** la solución bounded es viable para el timer actual y elimina el crecimiento ilimitado de comandos dentro de cada sink/runtime, con rechazo inmediato observable. El alcance no limita el número de sinks ni bytes de payload futuros. IO3 sigue bloqueado hasta comparar sus perfiles de carga, aprobar sus límites de bytes/headers y comprobar el enlace condicional HTTP. No hay GO global de v0.9.
