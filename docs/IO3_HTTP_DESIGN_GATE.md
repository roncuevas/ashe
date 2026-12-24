# IO3-A — gate de diseño HTTP con Reqwest

**Estado:** propuesta documental; no implementa Reqwest, HTTP ni cambios de gramática/ABI. Este gate no concede GO funcional para IO3-B ni GO global de v0.9.

**Base auditada:** `main` después de IO2.5-D, merge `0ddb965f4fa028d9d685a1c5f31fca5353cc9525`. IO2.5-D conserva el executor C/LLVM y el índice de frames de IO2.5-C, con admisión Tokio acotada por sink, permisos RAII, canal de control separado y `JoinSet`. Su capacidad timer de 16,384 no es un límite HTTP ni un presupuesto de bytes. Véanse el [contrato IO0](V0.9_IO0_PROVIDER_CONTRACT.md), el [estudio IO2.5](IO2.5_SCALE_STUDY.md) y los reportes v0.9.

## 1. Decisión provisional

IO3-B debe usar Reqwest **0.13.5** asíncrono sobre el runtime Tokio `current_thread` ya creado por el proveedor. Cada runtime mantiene como máximo un `reqwest::Client` reutilizable, creado al primer request HTTP; el `Client` y el pool no se crean por request. Un lease global limita cuántos runtimes pueden inicializar HTTP y, por la regla uno-a-uno, también limita el número de Clients. El `Client` vive y se destruye dentro del runtime que ya conduce el provider. HTTP usa el mismo driver, wake sink y canal de control que los timers. Ningún `Future`, `Waker`, `Arc`, `Weak`, `String` o buffer Rust cruza la frontera C.

El hilo owner Ashe conserva la autoridad para registrar la operación y validar identidades, y es el único que consume resultados, modifica ready queues y reanuda frames. Tokio solo ejecuta I/O y publica completion/wakeup mediante el wake sink generacional. La cancelación conserva el lease de operación y los presupuestos hasta que el task abortado se haya unido y su cleanup haya terminado.

La superficie inicial propuesta es `GET` y `POST`, respuesta almacenada y acotada, status, headers limitados y errores tipados. No incluye streaming público, JSON automático, reintentos, Axum ni un API definitivo de timers. Los ejemplos más abajo son sintaxis ilustrativa; los nombres y tipos aún no están aprobados ni se afirma que compilen.

## 2. Capas y ownership

```text
programa Ashe (Future/await/taskgroup existentes)
  -> executor y ready queues C/LLVM, owner thread
  -> ABI C privada: scalars, longitudes, handles opacos y status
  -> bridge Rust / provider Tokio existente
       -> admission permits y budgets RAII
       -> un Reqwest Client lazy por runtime
       -> tareas Tokio; Future/Waker permanecen en Rust
  <- resultado terminal y token generacional por wake sink
```

| Recurso | Owner y vida | Admisión/liberación |
|---|---|---|
| Frame, slot, grupo y ready queue | Runtime C/LLVM; owner thread | Identidad validada por generación. Tokio nunca guarda sus direcciones. |
| Handle de operación FFI | Bridge Rust, con retenciones explícitas por callback/tarea | El puntero opaco solo se usa mientras una referencia adquirida legítimamente sigue viva. El último release ocurre después de callbacks y task joins. |
| Request URL, headers y body | Bridge Rust mientras la operación esté activa | Validar longitudes y reservar operación/bytes antes de construir copias o `HeaderMap`; entrada prestada solo se lee durante la llamada FFI. Liberar al terminar o al completar cancelación. |
| Reqwest `Client` y pool | Un driver Tokio existente | Lazy al primer HTTP; reusar hasta shutdown del driver. Nunca crear uno por operación. |
| Lease de runtime HTTP/Client | Presupuesto global del proceso | Una unidad por driver que inicializa HTTP; se conserva hasta después de destruir su Client en shutdown. Limita ambos conteos uno-a-uno. |
| Response y body acumulado | Bridge Rust hasta `take_result`; después Ashe posee el resultado transferido | Cada body queda bajo límite. Presupuesto retenido hasta transferencia o descarte y cleanup confirmado. |
| Permisos de operación y bytes | RAII del bridge/provider | El drop normal, error, cancelación y panic contenido liberan cada permiso una vez; los tasks se unen antes de confirmar la cancelación. |

La frontera FFI recibe escalares, handles y puntero+longitud según el bridge privado vigente. No recibe tipos de Rust ni amplía `foreign "C"`. Para un body Ashe, la ruta inicial copia los bytes al buffer Rust después de admitir la operación; un borrow no vive sobre `await`. Cero-copy requeriría un contrato nuevo de allocator, ownership y release y queda fuera de IO3-A.

## 3. Admisión y presupuestos de memoria

La admisión distingue límite de request/response, operaciones activas, bytes y runtime/Client con HTTP inicializado. **Timers y HTTP comparten el cupo de operaciones del provider**; HTTP tiene sublímites menores para no desplazar timers ni multiplicar trabajo. Por sink/runtime, `C_provider_rt` aplica a todo Start y el límite HTTP satisface `C_http_rt <= C_provider_rt`. Por proceso, `C_provider_proc` aplica a todos los Starts de todos los sinks y `C_http_proc <= C_provider_proc` aplica solo a HTTP. Un HTTP Start necesita permisos para ambos cupos comunes y ambos sublímites HTTP.

Todas las adquisiciones desde FFI son no bloqueantes. Si cualquier permiso falla, se sueltan inmediatamente los ya adquiridos en orden inverso; no se espera, no se copia/retiene body y no se crea la tarea. Start saturado revierte cualquier registro provisional. Los permisos comunes se liberan en la retirada normal; HTTP sublímites/bytes se liberan después de terminal+cleanup ack, no solo al pedir cancelación. No se sostienen locks del owner ni del registro global mientras corre I/O.

El canal de control IO2.5-D conserva su derivación por sink: `K_control_rt = 2*C_provider_rt + 1`. Cada operación admitida, sea timer o HTTP, puede producir como máximo un `Cancel` y un `Retire`; el slot adicional es `Shutdown`. Cancel repetido se coalesce por operación y Retire es único. Requests HTTP no envían un control por chunk: solo usan el Start existente, el terminal/wake coalescido y las mismas rutas Cancel/Retire. El presupuesto global `C_provider_proc` no cambia `K_control_rt`, ya que el control sigue particionado por sink. IO3-B debe comprobar este bound por contadores/instrumentación y saturación; cualquier nuevo tipo de control requiere volver a derivar la capacidad antes de implementar.

La admisión es inmediata (`try`/load shedding) desde la frontera síncrona: el owner no espera cupo, no hace polling y no se crea una tarea Tokio antes de obtener todos los permisos. La saturación, runtime cerrado y fallo interno se mantienen como resultados distintos para mapearlos a errores Ashe.

| Recurso | Lugar de comprobación | Regla de IO3-B |
|---|---|---|
| Operaciones HTTP activas por runtime | Antes de registrar/iniciar el task | Permiso independiente del cupo de timers de IO2.5-D. Capacidad experimental, no derivada de 16,384. |
| Operaciones activas provider/runtime | Antes de registrar/iniciar cualquier timer o HTTP task | Cupo común `C_provider_rt`, implementado por el permiso provider existente; todos los Start lo consumen. |
| Operaciones activas provider/proceso | Mismo punto de admisión | `C_provider_proc` compartido por todos los sinks, para que la suma de capacidades por-sink no crezca sin límite. Reusar `Semaphore`/permisos owned; no esperar espacio desde FFI. |
| Sublímite HTTP | Antes de reservar buffers | `C_http_rt <= C_provider_rt` y `C_http_proc <= C_provider_proc`. HTTP debe tomar ambos permisos adicionales; timer no los consume. |
| Runtimes con HTTP inicializado / Clients | Antes de construir el primer Client en un runtime | Un lease global `R_http`; regla uno Client máximo por runtime, por tanto `N_client = N_http_initialized_runtime <= R_http`. Retener el lease hasta drop de Client y shutdown. |
| URL y headers de request | Antes de cualquier copia/parsing que retenga memoria | Límite de bytes total y cantidad de campos. Rechazar longitudes fuera de rango y `Content-Length` de request excesivo antes de reservar buffer. |
| Body de request por operación | Antes de copiar a Rust | Máximo explícito en bytes; reservar el tamaño comprobado y usar reserva fallible. Mantener el permiso mientras el body esté en task/resultado. |
| Body de response por operación | Antes de arrancar la operación | Presupuestar el máximo configurado de response, de forma conservadora, junto con bytes de request. Comprobar `Content-Length` temprano y contar cada chunk antes de añadirlo. Rechazar exceso y cancelar/limpiar el body. |
| Bytes retenidos por runtime/proceso | Antes de asignar/copiar el payload | Permiso agregado RAII por bytes lógicos. Sin cupo: saturación inmediata, no asignación provisional grande. No denominarlo límite de RSS. |
| Headers de response | Parser HTTP más validación de Ashe | Fijar `http1_max_headers`, el límite de header-list HTTP/2 y buffer HTTP/1 tras verificar el comportamiento de la versión bloqueada. Validar también bytes acumulados que se expongan a Ashe. |

**Puntos iniciales solo para medir en IO3-B, no defaults aprobados:** provider común `C_provider_rt=16,384` para preservar la carga de 10,000 timers; HTTP por runtime 16/32/64; provider total por proceso 16,384/32,768; HTTP total por proceso 32/64/128; runtimes con HTTP inicializado/Clients globales 1/2/4; requests de 64 KiB, 256 KiB y 1 MiB; responses de 1, 4 y 8 MiB; presupuestos lógicos agregados de 32, 64 y 256 MiB. Cada combinación debe respetar las desigualdades anteriores. Medir la reserva de máximo response por operación: el presupuesto agregado puede reducir el paralelismo efectivo por debajo del cupo de operaciones. IO3-B fijará valores solo con p50/p95 de latencia, throughput, rechazos, máxima memoria lógica, RSS y recuperación después de cleanup.

La respuesta se consume por chunks internamente. La longitud declarada sirve para rechazo temprano, pero no sustituye el conteo real. Una reserva de máximo response antes del request evita admitir trabajo que no podrá retener el resultado; también es conservadora. Se debe probar `try_reserve_exact` y todos los fallos de reserva. El allocator puede redondear, Reqwest/Hyper/TLS conservan estructuras internas, el kernel mantiene buffers y el resultado transferido pasa a ownership del programa Ashe. Por tanto, se promete una cota sobre payload lógico retenido por el bridge, no una cota absoluta de RSS.

El presupuesto agregado de proceso cubre payloads que el bridge conserva en requests activos y resultados pendientes de `take_result`. Después de transferir el body, su memoria pasa a ser propiedad del programa Ashe y sale del presupuesto del provider, aunque el límite individual de response siga acotando cuánto se transfiere. Una cota de todo el heap del programa requeriría integrar el allocator/ownership general y no forma parte de IO3.

La compresión HTTP automática queda desactivada inicialmente para evitar una segunda expansión no presupuestada; el body limitado se define en bytes entregados por el transporte. Si IO3-B decide habilitar descompresión, debe limitar el body descomprimido y contabilizar buffers de expansión antes de aprobarlo.

Cada export FFI nueva contiene `catch_unwind`; no se permite que unwinding cruce C. Los guards RAII liberan permisos y referencias ante un panic. Esto no revierte una modificación parcial: si el bridge no puede probar que el estado sigue válido, marca el runtime fallido, deja de admitir trabajo y ejecuta shutdown/drain controlado antes de exponer un status interno.

## 4. Headers, conexiones, pool y timeouts

Reqwest ya proporciona parsing HTTP, pool y `ClientBuilder`; Ashe no implementará otro cliente. El API de Reqwest 0.13.5 expone `http1_max_headers` (default documentado: 100), `http2_max_header_list_size` (el doc actual dice 16 KiB y advierte que el default puede cambiar), `pool_max_idle_per_host` (default documentado sin límite) y `pool_idle_timeout` (default documentado: 90 s). Estos defaults no se convierten en los defaults de Ashe: IO3-B debe configurar valores explícitos y revisar `Cargo.lock`.

El límite por host de conexiones *idle* no limita conexiones activas ni el número de hosts distintos que hayan dejado conexiones idle. Una cota de operaciones activas por runtime/proceso limita requests concurrentes, pero un pool visitando un número sin límite de hosts puede conservar recursos por host. Antes de afirmar una cota total de conexiones/memoria, IO3-B debe comparar:

1. `Client` compartido, límite idle por host, timeout idle corto y un registro de origins con capacidad fija, que rechace/evicte solo cuando el pool ya no pueda conservar conexiones del origin.
2. Pooling por host con TTL, pero sin afirmar cota total; medir cargas con cardinalidad alta de hosts y documentar el límite práctico.
3. Desactivar conexiones idle (`pool_max_idle_per_host(0)`) para la configuración que requiera una cota dura con menos estado, aceptando el coste de reconectar.

No construir una capa propia de conexiones ni un segundo pool antes de medir. La propuesta inicial es `Client` reutilizado por runtime, semáforos para requests activos a nivel runtime/proceso, `pool_idle_timeout` y `pool_max_idle_per_host` explícitos. La cota global del pool queda pendiente de la prueba de cardinalidad y de elegir entre (1) y (3); la opción (2) no puede presentarse como hard bound.

`ClientBuilder::timeout` es un timeout total que cubre conexión hasta completar el body; `connect_timeout` cubre conexión. La documentación actual no configura timeout total por defecto. IO3-B debe fijar límites finitos y probar el override por operación. Candidatos para medir: 3/5/10 s de conexión y 15/30/60 s total. No habrá reintentos implícitos. Para la primera API, se propone no seguir redirects automáticamente; un 3xx se devuelve como response. Si luego se decide seguirlos, definir un máximo explícito, impedir downgrade HTTPS→HTTP y volver a aplicar admission/body limits en cada hop.

Reqwest por defecto puede reintentar NACKs de protocolo. La versión candidata exacta 0.13.5 permite desactivarlo de forma explícita con `ClientBuilder::retry(reqwest::retry::never())`; IO3-B debe incluir esa configuración en el `ClientBuilder` común y una prueba que fuerce un NACK/retryable failure y cuente una sola petición/efecto. Esa política de retries es distinta de redirects, que se configuran con `redirect(Policy::none())`. No confiar solo en la default aunque actualmente el default se limite a NACKs.

Los presupuestos de response se aplican también a error bodies y redirects. No se permite que un error HTTP acumule un body sin límite antes de crear el error tipado.

## 5. TLS y dependencias

La dirección es TLS mediante Reqwest 0.13.5 con rustls y verificación normal de cadena, hostname y expiración. Nunca usar APIs `dangerous()` ni aceptar certificados inválidos. IO3-B debe escoger una sola política de raíces y comprobarla en macOS ARM64 y Fedora/Linux:

- `rustls-tls-native-roots`: respeta la instalación de certificados raíz del host; requiere probar cómo se reportan raíces ausentes o dañadas en cada plataforma.
- `rustls-tls-webpki-roots`: conjunto integrado y reproducible de raíces; su actualización depende de actualizar la dependencia.

La propuesta inicial favorece raíces nativas para respetar configuración del sistema, sujeto a pruebas en targets soportados y revisión de dependencias. Certificados privados pueden inyectarse solo en fixtures de servidor local; la API de producción no debe incluir bypass de verificación. TLS queda lazy con el `Client`; un programa sync o timer-only no inicializa rustls.

Features candidatas con `default-features = false`: Reqwest async, `stream` para leer responses acotadas, rustls con la política de roots seleccionada, HTTP/2 solo si el gate demuestra compatibilidad y beneficio. Tokio conserva `rt`, `sync`, `time` y `macros` ya usados; el grafo exacto puede necesitar `net`/`io-util` según las features seleccionadas. No añadir `futures-util` si `Response::chunk` basta. IO3-B debe fijar `reqwest = "=0.13.5"`, inspeccionar `cargo tree -e features`, `cargo tree -i tokio`, licencias y artefactos, y usar `reqwest::retry::never()` explícitamente. No añadir Tower: sus servicios y `poll_ready` no eliminan la admisión síncrona antes de crear tasks ni sustituyen el sink existente.

## 6. Enlace condicional y costes

El consumidor final no requiere Cargo ni rustc. La CLI sigue distribuyendo los archives precompilados del bridge. La regla obligatoria:

- Sin async, el consumidor no enlaza ni inicializa el bridge.
- Async con timers solamente conserva Tokio/timer y no enlaza símbolos ni dependencias HTTP/TLS.
- HTTP usa el mismo runtime/provider; nunca un runtime Tokio paralelo.

La estrategia inicial que IO3-B debe probar es un bridge opcional de HTTP donde el archivo HTTP solo se entrega al linker cuando el LLVM generado contiene una operación HTTP. Deben verificarse símbolos, objetos extraídos y mapa del linker en macOS/Fedora. Si el enlace por secciones no evita que el consumidor de timers arrastre Reqwest/rustls, el fallback de diseño es un archive de capacidad HTTP precompilado separado, generado desde el mismo bridge; consumidores HTTP enlazan una sola variante con Tokio+HTTP y timers, nunca dos runtimes. No se añadirá un sidecar descargado ni una caché de extracción.

El coste inevitable es el código de HTTP/TLS en consumidores que usan HTTP, más un archive adicional o miembros mayores en la CLI que distribuye el compilador. No hay mediciones actuales de Reqwest en Ashe y no se inventa una cifra. El límite global de runtimes/clientes HTTP es una cota de instancias, no de requests activos; ni esa cota ni los semáforos de requests equivalen a un límite de sockets o RSS. IO3-B comparará el baseline IO2.5-D y registrará:

| Entregable | Métrica y aceptación |
|---|---|
| CLI Ashe que empaqueta artefactos | Bytes comprimidos/no comprimidos del CLI y archives, build frío/caliente, link de la CLI; fijar presupuesto en el PR IO3-B antes del merge. |
| Consumidor sync | Hash o secciones comparables contra baseline; sin símbolos C/Rust/Tokio/Reqwest/rustls del bridge ni inicialización; cualquier delta no explicado bloquea. |
| Consumidor async solo timer | Sin símbolos/dependencias HTTP/TLS ni coste de `Client`; medir bytes, build/link, arranque y RSS frente a IO2.5-D. |
| Consumidor HTTP | Tamaño CLI/archive/ejecutable, cold/warm build y link, `Client` startup, latencia y throughput; registrar presupuesto explícito antes de GO. |
| Memoria/ejecución | Payload lógico por request/runtime/proceso y RSS por separado; CPU idle, requests cancelados y memoria/handles/tareas después de shutdown. |

IO3-B debe usar muestras pareadas alternadas, mismo host/toolchain/workload, output funcional verificado y reportar muestras, p50/p95/p99 si hay volumen suficiente e intervalos bootstrap de diferencias pareadas. Comparar un consumidor Ashe real con Reqwest directo solo cuando ownership, límites, HTTP versions, TLS y timeout sean equivalentes. No mezclar compilación con ejecución ni presentar RSS como suma exacta de buffers.

## 7. API Ashe candidata

Superficie de módulo/valor idiomática, sin modificar gramática. El texto es **ilustrativo, no ejecutable ni aprobado**:

```ashe
const response = try await HTTP.get(url)
print(response.status)

const created = try await HTTP.post(url, body: payload)
print(created.status)
```

Se propone que cada función retorne un `Future<Response, HTTPError>` y que `Response` sea un valor poseído por el caller con status, headers acotados y body de bytes/String acotado. `HTTPError` sería un enum tipado para saturación, timeout, cancelación si observable, transporte/TLS/protocolo, límite excedido y error interno; no contiene tipos Reqwest ni texto no determinista como contrato. Los status HTTP (incluyendo 4xx/5xx) se entregan como response, no se convierten automáticamente en errores de transporte. POST recibe body por ownership; parámetros de headers/timeouts y el nombre final del módulo requieren revisión de API en IO3-B, no se infieren aquí.

## 8. Matriz obligatoria de IO3-B

| Área | Pruebas mínimas |
|---|---|
| Consumidor real | `.ashe` → LLVM → C runtime → bridge Rust → Tokio → Reqwest → servidor local → wake sink → owner resume; GET/POST, status, headers, body y error. |
| Admisión/canales | Mezcla timers y HTTP contra `C_provider_rt`; confirma que ambos consumen el común, HTTP respeta su sublímite, el proceso respeta `C_provider_proc` entre sinks, y un `R_http` agotado rechaza antes de construir otro Client. Prueba `K_control_rt=2*C_provider_rt+1` con Cancel/Retire/Shutdown bajo saturación, máximo una emisión por operación, coalescing de Cancel y cero control rechazado. Verifica devolución de todos los permisos en error/cancelación/panic/shutdown. |
| Bodies/headers | Content-Length debajo/igual/encima; body chunked sobre el límite; body vacío; headers de cantidad/tamaño límite y exceso para HTTP/1.1 y HTTP/2; response/error body limitado. |
| Clients/runtimes y pool | Reuso de Client, máximo global de Clients/runtime HTTP inicializado, creación fallida, misma/diferentes origins, concurrencia y cardinalidad alta de hosts, límite idle, expiración, shutdown y requests sin cupo. Medir Client count, runtimes, conexiones/sockets y RSS como magnitudes separadas; probar que Client lease solo se libera tras drop/driver shutdown. |
| Timeouts/redirects/retries | Connect timeout, total timeout incluyendo lectura de body, request lento, cancelación durante conexión/lectura, 3xx y downgrade HTTPS. Confirmar en la configuración el `retry::never()` versionado y que un 503 no provoque retry; Reqwest no debe reintentar NACKs de protocolo. |
| TLS | Certificado válido y cadena inválida/host equivocado/expirado con fixture local; raíz nativa y comportamiento por target. Ningún bypass de verificación. |
| Lifetime/cancelación | completion-cancel racing, callbacks retenidos, shutdown lleno/con tasks activos, acknowledgment antes de liberar body/permits, exactly-once result/cleanup. |
| Seguridad | ASan/UBSan/TSan según hooks efectivos de bridge real, C runtime y LLVM; fallos de alloc; panic contenido en cada export; ninguna unwind cruza C. LSan donde sea compatible. |
| Regresiones/distribución | IO2.5-C `frame_lookup_scans == 0`, taskgroups/cancelación IO1/IO2, instalación limpia; sync y timer-only sin HTTP/TLS; instalado sin Cargo/rustc. |
| Portabilidad | macOS ARM64 y Fedora 44 Linux según CI; Fedora 45 físico se declara solo si se ejecuta. No inferir compatibilidad Windows/ARM Linux sin pruebas. |

### Criterios de aceptación IO3-B

1. Operaciones, cuerpos, headers y pool tienen límites explícitos, comprobables y con error de saturación diferenciado; admission sucede antes de copias/allocations retenidas y antes del spawn.
2. Cancelación, completion, error y shutdown tienen transición terminal única; no se liberan buffers/permisos antes de join/ack, y no quedan handles, tareas ni bytes lógicos del provider pendientes en las pruebas.
3. Existe un `Client` reutilizado por runtime, inicialización HTTP lazy y una sola instancia del runtime actual. Sin reintentos, sin JSON automático y sin API streaming pública.
4. Verificación TLS normal positiva/negativa; timeouts y redirects explícitos y probados.
5. Solo el owner Ashe reanuda. No hay busy polling ni runtime anidado. El consumidor sync y timer-only no cargan HTTP/TLS. La prueba usa consumer Ashe real y server local determinista.
6. Sanitizer hooks se verifican en objeto/archive para los componentes declarados; limitaciones de toolchain/plataforma se publican sin atribuir cobertura al stub.
7. Publica benchmark reproducible con latencia, throughput, compilación, link, tamaño de cada artefacto, RSS, límites lógicos, CPU idle, rechazos y cleanup. Los presupuestos de HTTP se fijan en ese PR y no se inventan antes de medir.
8. CI/fuzz y plataforma declarada pasan; revisión final Codex limpia, sin threads pendientes. No concede GO global v0.9.

## 9. Fuentes primarias

Fuentes consultadas el 2026-12-24. Los enlaces `latest` pueden avanzar; IO3-B debe validar la misma API en las versiones exactas bloqueadas.

- Reqwest [`Client`](https://docs.rs/reqwest/latest/reqwest/struct.Client.html), [`ClientBuilder`](https://docs.rs/reqwest/latest/reqwest/struct.ClientBuilder.html), [`Response`](https://docs.rs/reqwest/latest/reqwest/struct.Response.html), [`redirect::Policy`](https://docs.rs/reqwest/latest/reqwest/redirect/struct.Policy.html), [features](https://docs.rs/crate/reqwest/latest/features). Incluyen Client reusable, timeout, pool idle, límites HTTP/1 y HTTP/2, redirects y consumo de response.
- Reqwest 0.13.5 [`retry::never`](https://docs.rs/reqwest/0.13.5/reqwest/retry/fn.never.html) y [`ClientBuilder::retry`](https://docs.rs/reqwest/0.13.5/reqwest/struct.ClientBuilder.html#method.retry): default retries protocol NACKs; `retry::never()` configura no retry explícitamente. Publicación confirmada por `cargo search reqwest` el 2026-12-24.
- Tokio [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html), [`JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html), [bounded `mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/fn.channel.html) y [runtime Builder](https://docs.rs/tokio/latest/tokio/runtime/struct.Builder.html). Reusar permisos owned/RAII y primitives existentes; `JoinSet::spawn` comienza la tarea, por eso la admission precede al spawn.
- rustls [`ClientConfig`](https://docs.rs/rustls/latest/rustls/client/struct.ClientConfig.html), [`RootCertStore`](https://docs.rs/rustls/latest/rustls/struct.RootCertStore.html), [rustls-native-certs](https://docs.rs/rustls-native-certs/latest/rustls_native_certs/) y [rustls-platform-verifier](https://docs.rs/rustls-platform-verifier/latest/rustls_platform_verifier/). La documentación advierte que las APIs `dangerous` requieren verificación personalizada; no forman parte de esta propuesta.
- Hyper [`client::conn`](https://docs.rs/hyper/latest/hyper/client/conn/index.html) es infraestructura subyacente de Reqwest, no una segunda implementación propuesta. Se recurrirá directamente a Hyper solo si Reqwest no permite demostrar un límite requerido y un cambio de dependencia recibe autorización.
