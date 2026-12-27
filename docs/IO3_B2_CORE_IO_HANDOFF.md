# IO3-B2 — Handoff de contrato entre CORE e IO

**Estado:** propuesta para revisión conjunta. No aprueba ni implementa `Bytes` o HTTP público. No cambia gramática, ABI pública, runtime ni dependencias. CORE es propietario de `Bytes` y sus garantías de lenguaje; IO es propietario del transporte y de su integración con operaciones externas.

**Base documental reconciliada:** `main@70a61efa08543a3f837af156d97b05910a4ce425` (merge de #91 sobre `b4269d6`). `CORE_LANGUAGE_II.md` y `CORE_2_NUMERICS.md` establecen que `Bytes` es un tipo público independiente, con `Array<UInt8>` permitido solo como representación interna provisional y sin alias público permanente. No fijan todavía la superficie pública de `Bytes` ni autorizan implementación. Las propuestas de este handoff se contrastan con esas decisiones integradas; cualquier decisión semántica nueva sigue requiriendo acuerdo CORE/IO.

## 1. Propiedad y decisiones conjuntas

- **CORE decide e implementa** el tipo público `Bytes`, sus operaciones, `Copyable`, reglas de mutación/CoW, errores, lowering, drop glue y entradas en los enums `Type` compartidos.
- **IO decide e implementa** cómo un `Request` lleva un body `Bytes` al provider, cómo una respuesta se convierte en un `Bytes` Ashe, límites del provider, cancelación, timeout y errores de transporte.
- `Bytes` será la única secuencia pública de bytes. No crear `IoBytes`, `ByteBuffer`, `ByteSlice` ni alias público desde IO. `Vec<u8>` y `bytes::Bytes` quedan privados al sidecar Rust.
- Cambios a `Type`/IR compartidos se hacen una vez, en un PR coordinado y revisado por CORE e IO. La decisión integrada CORE-0 define `Bytes` como independiente de `Array<UInt8>` y permite considerar `Array<UInt8>` como almacenamiento provisional; deja la superficie pública abierta. No equivale a un tipo implementado ni a una decisión de API.

## 2. Requisitos propuestos para `Bytes`

La API pública representa una secuencia ordenada de `UInt8`; sus contenidos no tienen que ser UTF-8. El contrato de lenguaje debe ser de valor. La representación privada puede usar almacenamiento contiguo de `UInt8`, incluyendo provisionalmente `Array<UInt8>`, pero `Bytes` no promete layout, capacidad visible ni dirección estable. Si una implementación interna no es contigua, el cruce privado C puede materializar una copia contigua.

| Decisión | Propuesta para revisar | Dueño |
|---|---|---|
| Identidad | Tipo público independiente de `Array<UInt8>`; no alias. | CORE |
| Copias | Recomiendo `Copyable` con valor observable independiente y CoW al mutar. `Copyable` no significa trivial ni sin destrucción. Confirmar el coste y reglas con CORE. | CORE |
| Mutación | La mutación de un valor compartido se separa antes de escribir. Para IO3 inicial solo se necesita construir/leer/transferir body; mutación incremental puede ser requisito de `Bytes` general pero no de `HTTP.post`. | CORE |
| Contigüidad | Requerir representación contigua cuando se materializa para una operación C, no un puntero estable entre llamadas. Una vista C es prestada solo durante la llamada sincrónica. | CORE + IO |
| Longitud/capacidad | `count` expresa bytes y usa un tipo entero Ashe acordado. Capacidad permanece privada; crecimiento y overflow obedecen reglas generales de Ashe. Verificar stride de `UInt8` si se usa `Array<UInt8>`. | CORE |
| Inicialización/destrucción | Solo se leen bytes inicializados; empty y construcción parcial tienen estado válido; cada storage owner se destruye una vez. CoW, move, error y drop deben conservar retain/release. | CORE |
| Índices/slices | Índices ordinarios preservan el trap de bounds actual; `checkedAt` puede devolver `Result`. No exponer slice prestado en el primer slice HTTP. | CORE |
| UTF-8 | `String`→`Bytes` codifica UTF-8 explícitamente. `Bytes`→`String` valida y devuelve error de conversión; jamás reemplaza bytes inválidos de forma implícita. | CORE |
| Concurrencia | No prometer `Sendable`/`Syncable`, atomicidad de refcounts ni lectura/mutación concurrente. No guardar préstamos Ashe a través de `await`. | CORE + IO |

### Operaciones mínimas que HTTP necesita

1. Construir `Bytes` desde un valor binario ya inicializado (por ejemplo, una colección `UInt8`) y desde `String` con conversión UTF-8 explícita.
2. Consultar longitud y leer todos los bytes sin convertir a texto.
3. Usar `Bytes` como body propietario de POST, y crear un `Bytes` propietario desde el body de respuesta.
4. Convertir una respuesta a `String` solo mediante validación UTF-8 explícita.

`reserve`, capacidad pública, slices prestados, streaming, `Hashable` y append no son prerequisitos de GET/POST con body ya construido. CORE puede incluirlos en `Bytes` general por su propio diseño, pero IO no los requiere para el primer HTTP.

### Preguntas concretas para revisión de CORE

La decisión integrada de CORE ya fija que Bytes es un tipo público independiente de Array<UInt8> y permite Array<UInt8> como storage provisional. No consta consenso sobre las preguntas siguientes; las recomendaciones de la columna central son propuestas de IO para que CORE las acepte, cambie o rechace explícitamente.

| Pregunta para CORE | Recomendación de IO | Por qué se necesita para HTTP |
| --- | --- | --- |
| ¿Bytes es Copyable? ¿Qué garantiza una copia de valor? | Recomiendo Copyable con valor observable independiente y CoW opcional; que Copyable no prometa copia física ni ausencia de drop. | Request y Response necesitan transferir o duplicar bodies sin aliasing mutable no controlado. |
| ¿Existe mutación después de construcción? | Mantener el valor visible como secuencia inmutable; si CORE ofrece append/set, deben exigir acceso mutable exclusivo y separar storage antes de modificar. | Permite construir POST sin que el provider cambie datos retenidos por el caller. |
| ¿Qué significa slice? | Para el primer contrato, slice propietario que puede compartir o copiar. Dejar fuera una vista prestada hasta que lifetime/borrow se pueda expresar y comprobar. | No guardar un borrow del body a través de await ni del provider. |
| ¿Qué límites y fallos tiene la construcción? | Definir overflow usando checked arithmetic y seguir el contrato general de asignación de CORE; no hacer que IO invente un AllocError público. | Validar count, longitud y máximo antes de reservar/copiar. |
| ¿Se garantiza contigüidad? | Solo exigir que IO pueda solicitar/materializar una región contigua durante una llamada privada, con lifetime de llamada. No prometer puntero, stride ni layout estable. | El bridge actual cruza una frontera pointer+length; CORE conserva libertad de representación. |
| ¿Puede Bytes cruzar tareas o ejecutarse concurrentemente? | No sumar Sendable/Syncable ni seguridad multihilo incidentalmente. Definir si move a una tarea estructurada es válido bajo las reglas existentes; no asumir atomicidad de CoW. | El executor Ashe controla tareas y ownership; el provider no debe compartir valores Ashe entre threads. |
| ¿Quién paga storage recibido por HTTP tras completar? | CORE decide si el storage puede conservar un lease privado hasta el último drop. Si no, documentar que la cuota IO termina al transferir y no limita Bytes retenidos por el programa. | Evita presentar límites del provider como límite global de memoria del proceso. |
| ¿Dónde vive Bytes y su conversión UTF-8? | CORE decide prelude/import, inicializadores, lectura, igualdad y error UTF-8. IO solo requiere una conversión explícita de String a bytes y validación inversa. | No duplicar tipos ni conversión/error semántico en IO. |

Decisiones sugeridas para revisión conjunta de IO: headers preservan duplicados y se consultan sin distinguir ASCII case; status es numérico y conserva todo código recibido; GET/POST buffered preceden al streaming; cancelación de request sigue el cancel/join de taskgroup y acknowledgement IO0; 3xx se devuelve sin redirect automático; TLS mantiene verificación normal. Estos puntos no son acuerdos hasta que CORE/IO los acepten por escrito.

## 3. Transferencia y ownership entre Ashe, C y Rust

- La llamada privada C usa `uint8_t *` + longitud de ancho fijo. Un input prestado es válido solo durante la llamada; el bridge valida límites y copia después de una admisión exitosa. No conserva dirección ni borrow de Ashe en Tokio.
- El response Rust no transfiere su allocator a Ashe. El bridge valida la longitud, inicializa storage de destino Ashe, copia y libera el buffer Rust en su dominio. No se promete zero-copy.
- Las salidas FFI requieren punteros válidos, alineados, escribibles durante la llamada y slots de salida disjuntos de input entre sí; la ABI C no puede probar que una dirección arbitraria sea válida. El wrapper público debe inicializar status/length en todos los retornos, incluso errores.
- El FFI HTTP privado actual escribe `output_length` y `http_status` solo al tomar un resultado exitoso. En retorno de capacidad insuficiente deja los slots como estaban; también depende de que los punteros y rangos no se solapen. Eso sirve como adapter de prueba con caller controlado, pero no satisface por sí solo un contrato público seguro. El wrapper/ABI de la API pública debe cerrar esa precondición antes de GO.
- Rust puede usar `Vec<u8>` o `bytes::Bytes` dentro del provider. Swift `Data`/`Array<UInt8>` y Kotlin `ByteArray` pueden integrarse inicialmente por copia con wrappers explícitos. C usa pointer+length y dueño/release explícitos. No se expone ABI Rust ni layout de Ashe a esos consumidores.

## 4. Contrato de memoria y saturación

Los límites de abajo separan cotas lógicas del provider de memoria total del proceso. Los límites HTTP actuales son hechos de IO3-B1; las reglas marcadas “requerido” son condiciones para la primera API pública, no nuevas garantías ya implementadas.

| Categoría | Estado integrado observado | Contrato propuesto y límite |
|---|---|---|
| Registro C de operaciones/handles | `SinkState.operations`, `groups`, `operation_ids` y el registro global usan tablas dinámicas. La admisión Tokio ocurre al iniciar provider work, después del registro C; no hay máximo explícito previo en `operation_register`. | Antes de prometer memoria acotada, definir admisión también para registros/handles provisionales o demostrar que el executor no puede acumularlos. Rechazo antes de iniciar trabajo y rollback completo. |
| Trabajo pendiente / request | GET limita URL a 8 KiB. Al aceptar, reserva `URL + response_limit`; no copia URL ni encola antes de permisos. | POST debe validar y reservar el body antes de copiar; propuesta inicial: body request máximo 1 MiB, response máximo 1 MiB y URL máximo 8 KiB. Limitar headers de request con cantidad y bytes antes de retenerlos. |
| Operaciones activas | Provider común: capacidad por driver configurable en diagnóstico, 16,384 por defecto y 16,384 por proceso. HTTP: 32/runtime, 128/proceso. | Mantener cupo común del provider más sublímite HTTP. Saturación devuelve `CapacityExceeded` sin bloquear el owner, sin iniciar request ni conservar buffers; los permisos provisionales RAII se sueltan. |
| Bytes de payload en provider | Permisos lógicos 16 MiB/runtime y 64 MiB/proceso; GET cuenta URL + reserva de response. Body acumulado se limita a 1 MiB. | Mantener contabilidad antes de copias. Para POST contar URL + request + response en coexistencia. Una cota de payload no promete cota de allocator/RSS. |
| Buffers internos de Reqwest/Hyper/TLS | `perform_http_get` acumula en `Vec` bajo límite, pero obtiene cada `response.chunk()` antes de comprobar si el chunk excede el restante. Headers están limitados a 64 campos; Hyper 1.13.1 tiene techo de lectura HTTP/1 de 417,792 B/conexión. | Tratar chunk temporal, parser, headers, TLS, DNS y overhead de allocator como fuera de la cota exacta actual. Si se necesita cota de memoria más fuerte, identificar una opción Reqwest/Hyper soportada y probarla antes de prometerla. |
| Resultado completado sin consumo | El body queda en `SinkState.http_results` hasta `take_result`; ese call lo copia al buffer de salida y lo retira. Permisos de operación/bytes siguen hasta el comando de retiro. | Mantener el lease hasta que el resultado se consuma o descarte y el retiro sea acknowledged. En una API `Bytes`, definir explícitamente el instante de transferencia a storage Ashe. |
| Bytes retenidos por programa Ashe | Después de copia/transferencia, el provider deja de contar el storage que conserva el programa. | El máximo de response por operación es obligatorio; una cuota acumulada de `Bytes` del consumer queda fuera del primer slice salvo que CORE e IO acuerden lease que siga al último drop. No afirmar límite global de memoria del programa. |
| Colas | Work capacity = N; control capacity = `2*N+1`. Con N=16,384, control permite 32,769 comandos. Control lleva Cancel, Retire y Shutdown; work lleva Start y el input poseído. | Conservar el invariante de no más de Cancel + Retire por operación admitida y un Shutdown. Nunca bloquear al owner. Si el canal viola el invariante y se llena, hoy el provider reporta fallo interno; no afirmar recuperación normal por backpressure. |
| Clientes, runtimes y conexiones | Hasta 4 leases de HTTP Client por proceso; un Client lazy por driver. Pool idle máximo 2 por host y timeout idle 15 s. No hay límite global de sockets ni cardinalidad de hosts. | El lease de Client no es límite global de runtimes/threads. En `start_http`, `build_driver` inserta/arranca thread antes de que `enqueue_http_start` obtenga lease/client admission; un rechazo puede dejar un driver sin HTTP hasta `sink_close`. Resolver o medir ese crecimiento antes de prometer cota de runtimes. No inferir cota absoluta de sockets/RSS de 32/128 requests. |

### Contrato de presupuestos propuesto para la primera API pública

Estos son gates de implementación, no capacidades que el bridge actual ya garantice por completo:

- **Operaciones y registros:** reservar el cupo común del provider y el registro provisional antes de crear trabajo o copiar inputs. Conservar la capacidad común configurable existente (16,384 por defecto) y los sublímites HTTP de 32 operaciones/runtime y 128/proceso. Si cualquier reserva falla, devolver `CapacityExceeded`, revertir el registro provisional y no crear una tarea.
- **Runtime HTTP:** máximo de cuatro drivers/runtimes HTTP vivos por proceso. Adquirir el lease antes de crear o insertar un driver. Liberarlo solo cuando el driver haya cerrado; rechazo no deja thread ni runtime huérfano. Este contrato no limita sockets de forma independiente.
- **Payload lógico:** máximo 8 KiB de URL, 1 MiB de request body y 1 MiB de response body por operación. Reservar request y response simultáneamente antes de copiar; límite acumulado de 16 MiB/runtime y 64 MiB/proceso, contando operaciones activas y resultados completados que aún no se hayan consumido o descartado.
- **Headers y colas:** validar request headers y fijar límites de cantidad y bytes antes de retenerlos. Para response headers, fijar el techo documentado por la versión de Hyper y rechazar una respuesta por encima del límite de API. Las colas conservan `work=C` y `control=2*C+1`; no se bloquea el owner y Cancel/Retire/Shutdown no se descartan. La contradicción del invariante de control es fallo interno, no saturación normal.
- **Resultado y transferencia:** el provider conserva permisos y bytes hasta que el resultado se tome o descarte y el retiro se acknowledge. Al transferir el body a `Bytes` propiedad de Ashe, deja de contabilizarlo el provider; el almacenamiento que el programa conserve se rige por el contrato de memoria de CORE y no entra en la cuota del provider.
- **Exclusiones explícitas:** allocator overhead, buffers transitorios internos de parser/TLS, DNS, memoria de sockets/conexiones, stacks de threads y RSS no tienen una cota absoluta demostrada. No describir 32/128 operaciones, cuatro runtimes ni los presupuestos lógicos como límites de conexiones o RSS. Instrumentarlos y reportarlos por separado.

El agotamiento de cupos de operación o bytes es un error recuperable de capacidad antes de iniciar I/O; runtime cerrado y fallo interno son outcomes distintos. La cancelación mantiene buffers y permisos hasta que Tokio termina la operación y publica acknowledgement. El API pública no puede prometer una cuota para todos los `Bytes` retenidos por Ashe sin un mecanismo CORE/IO que siga el storage hasta su último drop; ese mecanismo queda fuera del primer slice.

### Cancelación, capacidad agotada y cierre

- La admisión fallida por operaciones, bytes, Client lease o canal devuelve saturación/cerrado antes de crear request task. Los permits RAII liberan todos los recursos provisionales y el estado de `tokio_*_started` se revierte.
- Una cancelación no libera URL, response ni permisos mientras Tokio aún pueda usar el future. Se solicita abort, se consume el join de `JoinSet` y luego se publica acknowledgement; el owner retira operación después. Completion y cancelación conservan un solo resultado terminal.
- Cancel repetido es idempotente. Wake/result tardío se comprueba contra cookie/`OperationId` generacional y no reanuda frame obsoleto.
- El driver mantiene `current_thread` por sink y solo el owner Ashe consume eventos y reanuda frames. La respuesta copiada a `Bytes` no se libera en cancelación si ya se transfirió al owner; si aún pertenece al provider, permanece hasta cancel acknowledgement/retire.
- El caso de control saturado contradiciendo `2N+1` es fallo interno, no una `CapacityExceeded` ordinaria. El gate público debe cubrir el invariante y documentar qué hace el caller ante error fatal/bridge-closed.

## 5. Auditoría de independencia del provider

IO0 describe un protocolo conceptual; el bridge integrado no es hoy una interfaz de plugins.

| Backend | Evidencia actual | Dictamen |
|---|---|---|
| Tokio `current_thread` | Provider real de timers y HTTP/1 GET; `JoinSet`, Waker/wake sink, cancel/retire y consumer nativo tienen pruebas. | Demostrado para estos dos proveedores de operación y el executor actual. |
| Otro runtime Rust | `io_bridge.rs` llama directamente `tokio_provider`; no hay trait/tabla de dispatch versionada ni segundo backend. | Sustituir internamente puede ser posible, pero interoperabilidad/conformidad no está demostrada. |
| Proveedor nativo de Ashe/C | El executor y la frontera C son reales, pero sus entrypoints y estados actuales están acoplados a Tokio; no hay provider C intercambiable probado. | Teórico. No declarar una API de plugins o ABI estable. |
| Provider por plataforma | No hay selección de provider por target ni backend nativo documentado. | Teórico; no se implementa en IO3-B2. |
| Provider simulado | `io_bridge_model` comprueba transiciones/estado; fixtures de HTTP usan servidor local determinista. El modelo no se instala detrás del mismo contrato como backend sustituible. | Se prueba el protocolo de estados y el fixture, no un provider pluggable end-to-end. |

Invariante arquitectónico: Ashe conserva tasks, frames, scheduling, grupos y ownership. Un provider externo posee solamente estado/capacidad de sus operaciones, ejecuta su I/O y notifica el `OperationId`; no agenda ni reanuda frames Ashe. Tokio, Reqwest y tipos Rust permanecen privados. La posibilidad teórica de sustituir provider no debe convertirse en promesa pública hasta probar un segundo backend detrás de una frontera revisada.

## 6. API HTTP pública propuesta

Nombres conceptuales; no son sintaxis aceptada ni código Ashe ejecutable. La propuesta mínima conserva la identidad del provider en el backend y no expone tipos Rust:

| Tipo/operación | Contrato inicial propuesto |
|---|---|
| `Client` | Handle/configuración Ashe provider-neutral. En el primer slice solo hay política por defecto: todos los `Client` lógicos reutilizan un `reqwest::Client` lazy por runtime; no hay configuración de pool/TLS/socket por objeto. Confirmar si el valor es un handle Copyable o un singleton lógico. |
| `Request` | Método limitado a GET/POST, URL `String`, headers y body opcional `Bytes`; no guarda borrow. Validación antes de copia/admisión. GET no acepta body en el primer contrato. |
| `Response` | `status`, `headers`, `body: Bytes`. Status HTTP 2xx/3xx/4xx/5xx se conserva como respuesta. Error solo para transporte/política/límites. |
| `Headers` | Colección de pares ordenados para preservar duplicados; nombres se comparan sin distinguir ASCII case. Valores se almacenan como bytes o se restringen explícitamente a UTF-8 válido; CORE/IO debe elegir. Rechazar CR/LF y nombres inválidos. |
| `Status` | Código numérico `UInt16` (confirmar dependencia de CORE integrada); no enum cerrado de statuses conocidos. |
| `Client.send` / `get` / `post` | Operaciones async que consumen/poseen `Request` o body seguro Copyable. No retienen borrow Ashe a través de await. `get`/`post` pueden ser conveniences sobre `Request` si CORE confirma métodos/sintaxis. |
| Timeout | Mantener connect timeout máximo 5 s y total default 30 s. Primera propuesta expone timeout total por request en milisegundos mediante entero Ashe existente y lo limita a un rango acordado; no requiere tipo `Duration` ni gramática nueva. |
| Body | Body POST `Bytes`, máximo propuesto 1 MiB. Response hasta 1 MiB por petición, límite configurable solo hasta ese máximo; reservar request y response juntos antes de copia. |
| Headers | Hasta 64 campos en respuesta según provider actual. El límite byte-level vigente es techo de parser Hyper 417,792 B por conexión, no un presupuesto agregado. No anunciar un límite inferior sin soporte y pruebas. |
| Redirects/retries | Redirects desactivados; devolver 3xx y `Location` al caller. Reintentos explícitamente desactivados. TLS rustls usa verificación normal del trust store; sin callbacks criptográficos propios. |
| Errores | Request inválido, capacidad/cerrado, transporte, TLS, timeout y body/header demasiado grande son errores distintos. Conversión UTF-8 es error de `Bytes`/CORE. Cancelación estructurada es control de taskgroup, no status HTTP ni error de transporte. |

**4xx/5xx no se convierten en error:** una respuesta HTTP válida conserva su status y body. La política de redirect no sigue `Location` automáticamente. Sin JSON, cookies, multipart, streaming, WebSockets, Axum o servidor HTTP.

## 7. Invariantes y dónde se comprueban

| Invariante | Capa que lo debe garantizar | Evidencia actual / prueba IO3-B pública necesaria |
|---|---|---|
| Frame/Ashe value solo se toca en owner thread | Executor C/LLVM + wake sink | Timer/HTTP consumer registra hilo; probar múltiples completions y stale generations junto a Bytes. |
| No retener borrow a través de await | Semántica de async y firma API | Regla actual restringe parámetros async a `own`/`copy`; prueba compile-fail de borrow. |
| Buffer inicializado, length <= capacity | CORE Bytes + bridge FFI | CORE pruebas de construcción/mutación/CoW; IO pruebas bytes vacíos/contiguos/longitud límite y salida inicializada en todo status. |
| No UAF/double free | Ownership/drop glue, RAII permits, JoinSet join-before-retire | Matriz normal/error/cancel/shutdown/late handle en Debug/Release y ASan. LSan donde se soporte. |
| Cancel idempotente y ack antes de liberar | Máquina de estado provider + owner retirement | Carrera completion/cancel, cancel duplicada, chunk/body activo y shutdown saturado; comprobar permisos/handles/resultado a cero. |
| Notificación obsoleta no usa frame | OperationId + generations | Reutilización slot/generación y stale wake después de cancel/destroy. |
| Overflow y admission antes de copiar | Validación del bridge/provider | Checked arithmetic de `len+limits`, null/short output, request exacto/uno sobre límite y rechazo con cero tareas/buffers retenidos. |
| No unwind cruza ABI | `catch_unwind` en exports Rust y status | Panic en build/client/task/cleanup; comprobar status y drops. `panic=abort` queda proceso fatal. |
| HTTP status no se confunde con transport error | API HTTP | Fixtures locales 200, 204, 400, 404, 500; todos producen `Response`. |
| TLS valida certificado | Reqwest/rustls defaults | CA de prueba válida, untrusted, hostname incorrecto, expirado y handshake fallido. No desactivar verificación. |
| No segundo scheduler Ashe | Diseño y codegen | Solo executor owner maneja frames/ready queue; provider tasks solo IO + notifications. |

## 8. Secuencia sugerida

1. **CORE/IO review de este handoff**: responder las preguntas de §2, acordar ownership/CoW, tipos compartidos, operaciones mínimas, límites de body/headers/timeouts, presupuesto retained y salida ante saturación. No código.
2. **CORE implementa `Bytes` solo después de acuerdo y autorización funcional** en su línea, con stride/layout interno verificado si parte de `Array<UInt8>`, CoW si se aprueba, errores UTF-8, drop/move y matriz de tests. IO revisa el contrato, no agrega otro tipo.
3. **IO integration slice**: extender solo el bridge privado para recibir/retornar `Bytes` mediante buffers admitidos, mantener owner-thread y join-before-retire. Primero cerrar límites para drivers/runtimes y registros provisionales que el audit encontró; no crear provider alterno.
4. **HTTP GET público**: `Client`/`Request`/`Response`, statuses, headers, body `Bytes`, timeout y no-redirect, con loopback determinista. Medir exact output, bytes/leases/queues y link condicional.
5. **HTTP POST público** después de validar copy/admission request body antes del task. Sin JSON automático, streaming, retry ni nuevas dependencias de producción.
6. **Acceptance**: macOS ARM64 y Fedora CI; compile/runtime tests, fuzz existente, ASan/UBSan/TSan sobre cobertura real, LSan solo compatible, distribución sync/async/timer/HTTP sin Cargo/rustc consumidor. Nada de merge funcional sin aprobación posterior.

## Bloqueadores para aprobación de contrato

1. La identidad pública independiente de `Bytes` sí está en main; siguen abiertas Copyable, mutación, slicing, contigüidad, UTF-8, prelude y reglas de concurrencia. CORE debe responder las preguntas de §2; no se infiere consenso.
2. CORE debe confirmar que los `Bytes` retenidos por Ashe quedan fuera del presupuesto del provider para el primer slice. No prometer cota acumulada del programa sin un mecanismo de lease acordado.
3. Cerrar el límite total de headers o aceptar explícitamente el techo de parser actual como overhead fuera del presupuesto lógico.
4. Implementar y probar el máximo propuesto de cuatro drivers/runtimes HTTP por proceso, adquiriendo el lease antes de crear el driver. El límite actual de cuatro leases de Client no basta.
5. Definir cap o prueba de no acumulación para registros C creados antes de provider admission.
6. Definir status/length de salida FFI en todo error y la precondición de rangos disjuntos antes de envolverlo en API pública.
7. No existe backend intercambiable demostrado: IO0 es contrato conceptual; el bridge se enlaza directamente con `tokio_provider`. La independencia pública del HTTP API no equivale a provider pluginability.

## Referencias internas verificadas

- [`V0.9_IO0_PROVIDER_CONTRACT.md`](V0.9_IO0_PROVIDER_CONTRACT.md), [`IO3_HTTP_DESIGN_GATE.md`](IO3_HTTP_DESIGN_GATE.md), [`IO3_B2_BYTES_HTTP_API_DESIGN.md`](IO3_B2_BYTES_HTTP_API_DESIGN.md).
- Implementación del bridge: `crates/ashe-cli/src/io_bridge.rs` (`operation_register`, `operation_retire`, `sink_close`), `io_bridge_http.rs` (`ashe_io_tokio_http_get`, `ashe_io_tokio_http_take_result`) y `tokio_provider.rs` (`build_driver`, `enqueue_http_start`, `start_http`, `process_join`, `cancel`, `shutdown`).
- Pruebas: `tests/io_bridge_model.rs` (modelo de estados), `tests/tokio_provider.rs` (runtime/timer real) y `tests/native_io_bridge.rs` (consumidores nativos y archive HTTP privado). No son prueba de un backend intercambiable.
- CORE trabajado: `CORE_LANGUAGE_II.md` §3.6 y decisiones 6/6a; `CORE_2_NUMERICS.md` §4.6 y §9. Contrastar de nuevo con el HEAD CORE que se proponga para revisión.
