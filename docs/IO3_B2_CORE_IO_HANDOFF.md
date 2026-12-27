# IO3-B2 — Handoff de contrato entre CORE e IO

**Estado:** propuesta arquitectónica provisional. No aprueba ni implementa `Bytes` o HTTP público. No cambia gramática, ABI pública, runtime ni dependencias. CORE es propietario de `Bytes` y sus garantías de lenguaje; IO es propietario de su integración con operaciones externas. Los agentes trabajan independientemente; `origin/main` es la fuente de verdad compartida y la integración ocurre mediante PRs secuenciales con contratos y pruebas. No se exige coordinación directa ni aprobación entre agentes.

**Base documental reconciliada:** `main@e09b98397b113ad4a56eb15b44d7f8d7b94fe875`, que integra #99 sobre #91. `CORE_LANGUAGE_II.md` y `CORE_2_NUMERICS.md` establecen que `Bytes` es un tipo público independiente, con `Array<UInt8>` permitido solo como representación interna provisional y sin alias público permanente. No fijan todavía la superficie pública de `Bytes`. El propietario aprobó dirección general de semántica de valor y libertad de representación, no la API concreta ni implementación. Las propuestas siguientes son provisionales, modificables en PRs independientes sobre main.

## 1. Responsabilidades y contratos compartidos

- **CORE decide e implementa** el tipo público `Bytes`, sus operaciones, `Copyable`, reglas de mutación/CoW, errores, lowering, drop glue y entradas en los enums `Type` compartidos.
- **IO decide e implementa** cómo un `Request` lleva un body `Bytes` al provider, cómo una respuesta se convierte en un `Bytes` Ashe, límites del provider, cancelación, timeout y errores de transporte.
- `Bytes` será la única secuencia pública de bytes. No crear `IoBytes`, `ByteBuffer`, `ByteSlice` ni alias público desde IO. `Vec<u8>` y `bytes::Bytes` quedan privados al sidecar Rust.
- Los cambios a `Type`/IR compartidos se integran de uno en uno, en PRs basados en main que actualicen los contratos y pruebas afectadas. No requieren aprobación directa de otro agente; el diff, contratos verificables, checks y revisión del PR constituyen la coordinación. La decisión integrada CORE-0 define `Bytes` como independiente de `Array<UInt8>` y permite considerar `Array<UInt8>` como almacenamiento provisional; deja la superficie pública abierta. No equivale a un tipo implementado ni a una decisión de API.

## 2. Requisitos propuestos para `Bytes`

La API pública representa una secuencia ordenada de `UInt8`; sus contenidos no tienen que ser UTF-8. La semántica de valor está aprobada como dirección; los mecanismos físicos de copia/compartición siguen abiertos. La representación privada puede usar almacenamiento contiguo de `UInt8`, incluyendo provisionalmente `Array<UInt8>`, pero `Bytes` no promete layout, capacidad visible ni dirección estable. Si una implementación interna no es contigua, el cruce privado C puede materializar una copia contigua.

| Decisión | Propuesta para revisar | Dueño |
|---|---|---|
| Identidad | Tipo público independiente de `Array<UInt8>`; no alias. | CORE |
| Copias | Recomendación provisional: `Copyable` con independencia observable. La copia semántica puede compartir storage inmutable; no implica memcpy ni ausencia de retain/release/drop. CoW es una opción, no requisito. | CORE |
| Mutación | Recomendación provisional: interfaz de valor; si se ofrecen operaciones mutantes, deben requerir acceso exclusivo y preservar independencia observable. Para el HTTP inicial solo se necesita construir, leer y transferir el body. | CORE |
| Contigüidad | No prometer contigüidad pública. Si el bridge privado necesita pointer+length, materializar/acceder a bytes contiguos solo durante una llamada sincrónica. | IO |
| Longitud/capacidad | `count` expresa bytes usando un entero Ashe disponible. Capacidad permanece privada; crecimiento y overflow obedecen reglas generales de Ashe. Verificar stride de `UInt8` si se usa `Array<UInt8>`. | CORE |
| Inicialización/destrucción | Solo se leen bytes inicializados; empty y construcción parcial tienen estado válido; cada storage owner se destruye una vez. CoW, move, error y drop deben conservar retain/release. | CORE |
| Índices/slices | Índices ordinarios preservan el trap de bounds actual; `checkedAt` puede devolver `Result`. No exponer slice prestado en el primer slice HTTP. | CORE |
| UTF-8 | `String`→`Bytes` codifica UTF-8 explícitamente. `Bytes`→`String` valida y devuelve error de conversión; jamás reemplaza bytes inválidos de forma implícita. | CORE |
| Concurrencia | No añadir `Sendable`/`Syncable`, atomicidad de refcounts ni lectura/mutación concurrente como parte incidental de IO. No guardar préstamos Ashe a través de `await` bajo las reglas actuales. | CORE |

### Operaciones mínimas que HTTP necesita

1. Construir `Bytes` desde un valor binario ya inicializado (por ejemplo, una colección `UInt8`) y desde `String` con conversión UTF-8 explícita.
2. Consultar longitud y leer todos los bytes sin convertir a texto.
3. Usar `Bytes` como body propietario de POST, y crear un `Bytes` propietario desde el body de respuesta.
4. Convertir una respuesta a `String` solo mediante validación UTF-8 explícita.

`reserve`, capacidad pública, slices prestados, streaming, `Hashable` y append no son prerequisitos de GET/POST con body ya construido. CORE puede incluirlos en `Bytes` general por su propio diseño, pero IO no los requiere para el primer HTTP.

### Decisiones pendientes para la línea CORE

La decisión integrada de CORE ya fija que Bytes es un tipo público independiente de Array<UInt8> y permite Array<UInt8> como storage provisional. Las preguntas siguientes siguen abiertas; la columna central contiene recomendaciones provisionales que pueden cambiarse en PRs independientes. El propietario ya aprobó la dirección general enumerada al inicio, no estas respuestas concretas ni su implementación.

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

Recomendaciones provisionales de IO: headers preservan duplicados y se consultan sin distinguir ASCII case; status es numérico y conserva todo código recibido; GET/POST buffered preceden al streaming; cancelación de request sigue el cancel/join de taskgroup y acknowledgement IO0; 3xx se devuelve sin redirect automático; TLS mantiene verificación normal. Las direcciones de proveedor, orden buffered/streaming y política inicial de redirects/retries señaladas como aprobadas por el propietario no autorizan código funcional. Las demás opciones permanecen abiertas.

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
| Bytes retenidos por programa Ashe | Después de copia/transferencia, el provider deja de contar el storage que conserva el programa. | El máximo de response por operación es obligatorio; una cuota acumulada del consumer queda fuera del primer slice salvo que main integre un lease que siga al último drop. No afirmar límite global de memoria del programa. |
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

El agotamiento de cupos de operación o bytes es un error recuperable de capacidad antes de iniciar I/O; runtime cerrado y fallo interno son outcomes distintos. La cancelación mantiene buffers y permisos hasta que el provider termina la operación y publica acknowledgement. El API pública no puede prometer una cuota para todos los `Bytes` retenidos por Ashe sin un mecanismo explícito integrado al modelo de ownership que siga el storage hasta su último drop; ese mecanismo queda fuera del primer slice.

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
| `Client` | Handle/configuración Ashe provider-neutral. En el primer slice solo hay política por defecto: todos los `Client` lógicos reutilizan un `reqwest::Client` lazy por runtime; no hay configuración de pool/TLS/socket por objeto. La copyability y ownership del handle siguen abiertas. |
| `Request` | Método limitado a GET/POST, URL `String`, headers y body opcional `Bytes`; no guarda borrow. Validación antes de copia/admisión. GET no acepta body en el primer contrato. |
| `Response` | `status`, `headers`, `body: Bytes`. Status HTTP 2xx/3xx/4xx/5xx se conserva como respuesta. Error solo para transporte/política/límites. |
| `Headers` | Colección de pares ordenados para preservar duplicados; nombres se comparan sin distinguir ASCII case. Valores se almacenan como bytes o se restringen explícitamente a UTF-8 válido; esta política permanece abierta. Rechazar CR/LF y nombres inválidos. |
| `Status` | Código numérico `UInt16` (confirmar dependencia de CORE integrada); no enum cerrado de statuses conocidos. |
| `Client.send` / `get` / `post` | Operaciones async que consumen/poseen `Request` o body seguro Copyable. No retienen borrow Ashe a través de await. `get`/`post` pueden ser conveniences sobre `Request` según la sintaxis pública integrada. |
| Timeout | Mantener connect timeout máximo 5 s y total default 30 s como valores candidatos, no aprobados. La propuesta expone timeout total por request en milisegundos con rango por definir; no requiere tipo `Duration` ni gramática nueva. |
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

## 8. Estrategia de conformidad y aceptación

La aceptación se mide por invariantes y comportamientos observables, no por porcentaje de líneas. Cada prueba identifica condición inicial, acción, resultado y recursos que deben quedar vivos o liberados. Usar fixtures locales deterministas, control explícito de eventos y límites; no sleeps arbitrarios ni servicios de internet. Un timeout puede proteger contra cuelgues, no sincronizar la prueba ni servir de assertion temporal del producto.

El provider actual enlaza directamente con Tokio. Una suite reusable no demuestra que el bridge sea pluggable: cuando exista una frontera interna de provider, los mismos escenarios podrán correr contra cada adapter. Hasta entonces se usa el provider vigente y, cuando sea necesario, un seam privado determinista de tests; no se crea ABI ni trait público especulativo.

| Suite | Cobertura crítica requerida | Evidencia de éxito |
|---|---|---|
| Unit tests de Bytes | Vacío, construcción, longitud, índices y límites; bytes arbitrarios, NUL y datos no UTF-8; conversiones UTF-8 válidas/inválidas; overflow. | Valores exactos o error esperado; solo bytes inicializados; conversión no reemplaza datos. |
| Ownership y representación | Copia semántica seguida de mutación, move/uso tras move, slices, retención de backing grande, errores durante construcción y drop. | Independencia observable; cada owner se destruye una vez; contadores diagnósticos corroboran los drops. No afirmar CoW por el número de copias físicas si es opcional. |
| Bytes/bridge | Transferencia Ashe→bridge→provider→Ashe; longitudes 0, límite y límite+1; buffer corto, errores y NUL. | Bytes exactos, salidas definidas ante error, allocator liberado por su dueño y ningún borrow retenido a través de await. |
| Contrato de provider | Admitir, completar, fallar, cancelar, acknowledge, retirar, notificación obsoleta, capacidad agotada y shutdown; carreras completion/cancel y cancel duplicada. | Un outcome terminal por operación; no liberar antes del ack; sin doble notificación/retire; permits, handles y resultados llegan al estado esperado. |
| HTTP bufferizado | Request/Response, métodos/headers/status, body, TLS, timeout, reuse de Client/pool, redirects/retries apagados, límites y cierre. Probar 200/204/400/404/500. | Servidor loopback scripted, requests y respuestas exactos. TLS usa CA fixture con verificación de trust y hostname; nunca se desactiva. |
| Negativos y regresión | Request inválido, headers/body excesivos, capacidad agotada, transporte cortado, body truncado, timeout, cancelación y shutdown en puntos controlados. | Error esperado, sin tarea/provider operation huérfana y sin recursos perdidos o liberados mientras siguen en uso. |
| Property tests y fuzz | Secuencias de bytes, rangos, longitudes/capacidades y conversiones; parsers/codificadores de headers y descriptores FFI cuando existan. | Round-trip e invariantes de memoria en entradas acotadas; sin panic, overflow ni lectura fuera de rango. Reusar fuzz existente y justificar dependencias dev-only nuevas. |
| Perfiles y sanitizers | Debug y Release; ASan/UBSan en ownership/FFI donde se soporte; TSan solo en rutas concurrentes reales; LSan en plataformas compatibles. | Misma semántica en ambos perfiles; registrar plataforma/herramienta/cobertura. Un sanitizer no prueba por sí solo seguridad completa. |

### Gates de prueba por fase

1. **Bytes en CORE:** unit/property tests y fuzz de bytes arbitrarios/UTF-8; compile-fail para bounds, move y borrow incompatibles; drops exact-once. No exigir una implementación física concreta si varias cumplen semántica de valor.
2. **Bridge privado:** casos FFI de inicialización, overflow y outputs de error; saturación; completion/cancel race; stale handles; ack-before-release; shutdown. Debug/Release y sanitizers aplicables.
3. **GET/POST bufferizados:** loopback determinista; request/status/header/body exactos, límites a ambos lados, TLS válido/no confiable/hostname incorrecto, redirects/retries apagados, reuse, timeout, cancelación y errores.
4. **Streaming futuro:** gate separado. Probar pull limitado, no read-ahead más allá del crédito, backpressure, cancelación acknowledged, consumer que deja de leer, buffer parcial, error intermedio y liberación exact-once. El gate bufferizado no lo sustituye.

Una suite pública reusable podrá ejecutarse contra varios providers cuando el contrato y el seam existan. Hasta entonces la evidencia cubre únicamente adapter y provider realmente probados; no se afirma pluggability.

## 9. Fases sugeridas

1. **Resolver el diseño abierto en contratos integrados:** propuestas independientes en PRs sobre main; el propietario decide asuntos de semántica/API. No se requieren coordinación directa ni aprobación entre agentes.
2. **Bytes:** solo con autorización funcional explícita, CORE implementa el tipo y satisface §8.1. Array<UInt8> es opción interna, no requisito.
3. **Bridge privado:** tras existir contratos integrados para el cruce, IO satisface §8.2 y conserva owner-thread, ack-before-release y enlace condicional.
4. **GET bufferizado:** API, límites, ownership, status y TLS de §8.3, con provider privado existente.
5. **POST bufferizado:** admitir el body antes de copiar/iniciar tarea; satisfacer §8.3, sin JSON automático.
6. **Streaming:** etapa posterior y gate separado de §8.4; este diseño no la autoriza.

## 10. Decisiones abiertas y precondiciones funcionales

1. Copyable, mutabilidad, slicing/lifetimes y UTF-8 de Bytes. El propietario debe decidir lo que afecte semántica o API antes de implementar.
2. Si Bytes retenidos por Ashe quedan fuera de la cuota del provider o requieren lease hasta el último drop.
3. Orden/valores de headers y límites de request/response; cuotas por operación/runtime/proceso no son límites globales de sockets o RSS.
4. Ownership de Client. El ejemplo con copy Client presupone Copyable, decisión abierta. Evaluar handle lógico reusable, owner no-copyable o vida explícita de runtime, sin borrow a través de await.
5. Outputs FFI definidos ante todos los errores y precondiciones de rangos/punteros; este PR no amplía ABI pública.
6. No hay backend intercambiable demostrado: IO0 es conceptual y el bridge llama directamente a tokio_provider. Tests contractuales futuros no equivalen a pluginability antes de que exista el seam.

Resolver decisiones mediante contratos versionados en main y decisiones del propietario cuando proceda. La integración de esta propuesta no bloquea trabajo esperando a otro agente ni autoriza funcionalidad.

## Referencias internas verificadas

- [`V0.9_IO0_PROVIDER_CONTRACT.md`](V0.9_IO0_PROVIDER_CONTRACT.md), [`IO3_HTTP_DESIGN_GATE.md`](IO3_HTTP_DESIGN_GATE.md), [`IO3_B2_BYTES_HTTP_API_DESIGN.md`](IO3_B2_BYTES_HTTP_API_DESIGN.md).
- Implementación del bridge: `crates/ashe-cli/src/io_bridge.rs` (`operation_register`, `operation_retire`, `sink_close`), `io_bridge_http.rs` (`ashe_io_tokio_http_get`, `ashe_io_tokio_http_take_result`) y `tokio_provider.rs` (`build_driver`, `enqueue_http_start`, `start_http`, `process_join`, `cancel`, `shutdown`).
- Pruebas: `tests/io_bridge_model.rs` (modelo de estados), `tests/tokio_provider.rs` (runtime/timer real) y `tests/native_io_bridge.rs` (consumidores nativos y archive HTTP privado). No son prueba de un backend intercambiable.
- CORE integrado en main: `CORE_LANGUAGE_II.md` §3.6 y decisiones 6/6a; `CORE_2_NUMERICS.md` §4.6 y §9. Usar main, no worktrees o ramas de otros agentes, como fuente de verdad.
