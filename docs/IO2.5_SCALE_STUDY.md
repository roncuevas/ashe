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

## Comparación de alternativas

| Opción | Evidencia/beneficio | Riesgo/coste | Dictamen IO2.5 |
| --- | --- | --- | --- |
| A. Canal unbounded actual | Simple, no bloquea productor; permite que owner y driver avancen sin espera de capacidad. | Sin límite de bytes explícito; cola sólo limitada por llegadas/progreso y RAM. Las muestras end-to-end deben mostrar profundidad máxima observada, no una garantía. | Mantener para medir; no declarar escalabilidad sin límite. |
| B. Canal bounded | Capacidad fija de comandos y backpressure explícito con Tokio `mpsc`. | Debe preservar progreso de cancel/finish/shutdown; bloqueo del owner puede deadlockear el executor. | No implementar sin modelo de reservas/prioridad y una regresión determinista. |
| C. Limitar operaciones activas | Relaciona número de tareas y comandos a un límite. | Requiere una política visible/observable de rechazo o espera; la gramática no definela. | No adoptar sin semántica IO0/Ashe aprobada. |
| D. Coalescer comandos | Podría quitar cancelaciones duplicadas en casos que existan. | `Start` ya se emite una vez por operación y `Finished` una vez por guard; no hay evidencia de ráfagas duplicadas. No elimina crecimiento de trabajos únicos. | No añadir complejidad por adelantado. |
| E. Runtime compartido | Puede reducir hilos/runtime cuando hay muchos sinks. | Contención y aislamiento de shutdown; un thread current-thread compartido serializa sinks. Aún no se ha medido costo por sink ni cantidad de sinks en programas reales. | Evaluar sólo si la carga multi-sink demuestra necesidad. |

## Muestra end-to-end macOS ARM64

La campaña Release instrumentada está en [`macOS ARM64 IO2.5 end-to-end`](../benchmarks/results/macos-arm64-io2-5-ashe-e2e-scale-release-2026-12-23.json). Fue ejecutada desde el árbol de trabajo basado en `fb5b55fcdfc99726f2048ee1364ec4dfb5bc8655`, marcado `worktree_dirty=true`; el artefacto incluye hashes SHA-256 de cada archivo funcional y de fixture medido, que identifican el diff local. Host macOS 27.3.1 ARM64, Rust/Cargo 1.99.1, Rust LLVM 23.1.1, Clang 22.1.8; tres procesos por modo y tamaño. La fuente se generó, analizó, bajó y emitió una vez por workload; después el consumer se compiló/enlazó con Clang `-O2` y se ejecutó en tres procesos independientes. La repetición focalizada posterior usó el mismo Clang 22.1.8; el Clang Apple 21.0.0 predeterminado rechazó el IR generado, así que no se mezclaron sus resultados.

| Modo | N timers | Ashe parse/analyze/lower/emit p50 | Clang compile/link | Timer start→owner READY p50 | Wake→sink drain p50 | Wake→continuación Ashe p50 / p95 / p99 | Owner span p50 | Cola max | RSS peak p50 | CPU proceso p50 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Concurrente | 1 | 3.80 ms | 559 ms | 3.830 ms | 5.1 µs | 12.5 µs / n.a. / n.a. | 3.83 ms | 1 | 1.95 MiB | 0.29 ms |
| Concurrente | 10 | 1.64 ms | 486 ms | 3.779 ms | 9.9 µs | 32.8 µs / 43.4 µs / n.a. | 3.87 ms | 10 | 1.95 MiB | 0.29 ms |
| Concurrente | 100 | 2.71 ms | 551 ms | 3.876 ms | 107.7 µs | 329 µs / 519 µs / 523 µs | 4.50 ms | 61 | 2.17 MiB | 1.60 ms |
| Concurrente | 1.000 | 2.98 ms | 638 ms | 16.499 ms | 14.18 ms | 24.20 ms / 26.37 ms / 26.72 ms | 38.33 ms | 64 | 3.44 MiB | 42.8 ms |
| Concurrente | 10.000 | 3.33 ms | 699 ms | 1.455 s | 1.452 s | 2.356 s / 2.540 s / 2.552 s | 3.30 s | 62 | 11.03 MiB | 3.345 s |
| Secuencial | 1 | 0.73 ms | 377 ms | 3.867 ms | 6.3 µs | 14.3 µs / n.a. / n.a. | 3.88 ms | 1 | 1.94 MiB | 0.29 ms |
| Secuencial | 10 | 1.64 ms | 393 ms | 3.778 ms | 6.0 µs | 10.0 µs / 25.5 µs / n.a. | 37.92 ms | 1 | 1.95 MiB | 1.00 ms |
| Secuencial | 100 | 4.08 ms | 399 ms | 3.813 ms | 18.3 µs | 28.4 µs / 49.0 µs / 99.7 µs | 378 ms | 2 | 2.00 MiB | 9.0 ms |
| Secuencial | 1.000 | 4.51 ms | 404 ms | 3.815 ms | 20.3 µs | 29.1 µs / 77.1 µs / 378 µs | 3.81 s | 2 | 2.25 MiB | 84.8 ms |
| Secuencial | 10.000 | 4.20 ms | 412 ms | 3.815 ms | 20.5 µs | 29.3 µs / 74.9 µs / 385 µs | 38.32 s | 2 | 3.84 MiB | 802 ms |

El percentil de latencia es por timer, con `N × 3` observaciones; en N=1 y N=10 no se informa p99. Estas observaciones comparten sink y owner, así que los percentiles altos describen el batch, no observaciones independientes. Los tiempos de proceso completo incluyen arranque y shutdown; sus tres réplicas tienen dispersión alta y no se presenta p95. La ejecución secuencial retira cada operación antes de empezar otra. El caso concurrente programa 10.000 timers y alcanzó un máximo medido de 9.923 operaciones activas simultáneas, con exactamente un runtime y un hilo driver por proceso. Cada consumidor reportó `2 × N` polls, `N` completions, `N` continuaciones Ashe y cero continuaciones fuera del owner. Al terminar quedaron cero operaciones activas, cero comandos pendientes, cero handles en el registro, cero timestamps de resume, cero runtimes y cero hilos driver activos.

El archive Release con instrumentación mide `6,981,648 B`; los consumers de N=1 a N=10.000 miden `935,112–968,808 B`. Esos bytes incluyen el cfg de métricas y no son tamaños de producción. El informe IO2 integrado registró `6,967,344 B` para el archive normal, así que la instrumentación agrega `14,304 B` al archive en esta combinación. La medición no cambia el archive normal ni consumidores sync. El tiempo Ashe de la tabla excluye invocación de CLI/lectura del archivo; Clang compile/link mide el consumer nativo y el archive Rust. No se confunde con build de Cargo del compilador.

El probe Tokio directo histórico (`3` corridas, `25` batches por fanout, deadline común de 2 ms) mostró para N=10.000 lag p50 de 3.32–3.80 ms. No se resta ese valor de Ashe: no tiene bridge, driver, comandos, callbacks ni el mismo patrón de timer (el timer Ashe inicia un deadline relativo por operación y su owner registra/reanuda una jerarquía de taskgroups). No hay aún un workload de escala equivalente del provider simulado IO2-1b. Los datos del probe directo son una referencia contextual, no una comparación de rendimiento causal.

## Presión y cancelación

El workload simultáneo de 10.000 timers ejercita producción rápida de `Start`, scheduling de Tokio y backpressure implícito por el driver concurrente. El workload secuencial verifica que operaciones repetidas reutilizan el driver y no acumulan más de una operación activa en la forma probada. Ambos esperan todos los futures, revisan cada continuación Ashe y requieren cero operaciones/handles/runtimes/hilos/resume timestamps pendientes.

La matriz de cancelación masiva (10/50/100%), cancelación/completion forzada en ambos órdenes, shutdown bajo carga, duplicados/tardíos y creación repetida de sinks sigue siendo necesaria antes de recomendar IO3. Las pruebas IO2 existentes cubren cancelación de un timer, completion/cancelación y shutdown en casos focalizados, no miles de operaciones. No se presentan como stress evidence.

## Comparabilidad y recomendación provisional

El probe directo Tokio existente usa batches con deadline compartido y un runtime en el hilo del proceso; el provider Ashe tiene un hilo driver, comandos por operación, sink Rust, handles FFI, taskgroups anidados y reanudación owner. Sirve como techo/línea de referencia, no como comparación causal equivalente. El provider simulado IO2-1b no tiene actualmente un workload de timer equivalente ni las mismas métricas internas; no se inventará una curva comparativa.

El análisis estadístico informa muestras crudas, p50 y bootstrap CI del median para tiempos de ejecución/owner. p95 de tiempos de proceso no se interpreta con menos de 20 ejecuciones. Los percentiles por timer se informan con tamaño de muestra y advertencia: los timers de un mismo batch comparten driver y owner, por lo que no son independientes.

**Dictamen provisional:** todavía no emitir GO para IO3. La ruta funcional de escala hasta 10.000 es viable con el executor actual, pero 10.000 continuaciones simultáneas muestran latencias de wake-to-Ashe muy altas y coste de CPU cercano a un core durante el batch. Faltan cancelación masiva 10/50/100%, completion/cancelación forzada, shutdown bajo carga, repetición de sinks, comparación equivalente con el provider simulado, medición de CPU estrictamente idle y cobertura Fedora emulada/macOS de las regresiones nuevas. No se recomienda cambiar a bounded channels o runtime compartido sin esas pruebas.

## Validación local posterior

El worktree de evaluación añadió una declaración Cargo `rustc-check-cfg` para la cfg privada de instrumentación y compiló la variable de resumen solo cuando esa instrumentación está activa. Con Homebrew Clang 22.1.8, `cargo test --workspace --locked` pasó 573 pruebas con 1 benchmark ignorado; `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check`, `git diff --check` y los 35 tests Python de `benchmarks/` pasaron. El test end-to-end instrumentado se repitió en `concurrent:10` y pasó. La corrida completa de escala no se repitió porque los hashes de sus cinco inputs medidos coincidían con el artefacto; solo `io_bridge.rs` difiere por la anotación cfg local que no cambia su ruta instrumentada.

El `main` remoto avanzó después de la base de este estudio desde `6c2979f` hasta `e2b1b023423475f0d2d4d6fede6c05348af07e33` mediante la migración de `switch` D1. Este estudio y sus datos siguen anclados a `6c2979f`; no se incorporó código D1 al worktree. La suite local ejecutada corresponde a la base de IO2/Tokio anterior a D1. Fedora emulado, CI/fuzz de la rama IO2.5 y las pruebas de presión/cancelación siguen pendientes.
