# IO3-B2 — Bytes y superficie HTTP pública

**Estado:** propuesta arquitectónica provisional, sin implementación ni autorización funcional. El propietario aprobó como dirección general un tipo Bytes público e independiente con semántica de valor, CoW opcional, ausencia de compromisos de layout/ABI y zero-copy solo como optimización medible. También aprobó HTTP independiente de proveedor, GET/POST bufferizados antes de streaming, streaming futuro pull/backpressure/acknowledgement y redirects/retries desactivados inicialmente. Las decisiones concretas de semántica y API listadas abajo siguen abiertas. El nombre IO3-B2 es provisional; el roadmap actual solo nombra IO3 como slice y IO3-B1 como prueba privada de GET. Este documento no autoriza funcionalidad ni concede GO global de v0.9.

**Base de la evidencia de profiling:** `main` en `fa2cb96b8ece89ad3f5fc66377aa83a917481f30`, con #70, #71, #74, #81, #82 y #86 integrados. La matriz conserva SHA de fuente, CLI, emisor, harness, fixtures y LLVM; es un snapshot histórico, no una medición del `main` actual.

**Base documental actualizada:** `main@e09b98397b113ad4a56eb15b44d7f8d7b94fe875`, que incorpora #99 después del merge #91 `70a61efa`. #78, #93, #95 y #98 ya estaban integrados en esa base anterior. CORE define `Bytes` como tipo público independiente y permite `Array<UInt8>` como almacenamiento interno provisional, sin alias público permanente. Siguen abiertas su superficie pública (decisión 6a), ubicación en el prelude, Copyable, mutabilidad, slicing, lifetimes y reglas concretas de ownership. Estos documentos no implementan `Bytes` ni autorizan su API. CORE conserva la propiedad de la semántica del tipo; cada propuesta de integración se desarrolla y revisa contra contratos integrados en PRs secuenciales desde main, sin exigir coordinación directa entre agentes. #91 incorporó un emisor de IR recuperable para la investigación histórica, pero no añade una medición cuantitativa post-#86. Véase el [handoff](IO3_B2_CORE_IO_HANDOFF.md).

## 1. Dictamen de estado

IO3-B1 implementa y endurece un GET privado HTTP/1 con Reqwest 0.13.5, rustls y servidor loopback determinista. Reutiliza el executor C/LLVM, la ready queue, el wake sink y el runtime Tokio `current_thread`. El `Client` es lazy y reutilizado por runtime. El proveedor conserva admisión acotada, cancelación estructurada y verificación TLS normal. No hay API HTTP pública, POST, tipos públicos de headers/body, streaming público ni JSON automático.

`UInt8` ya está representado y probado en el código integrado. `Bytes` aún no aparece como tipo público en los enums de semántica/IR ni en el registro de builtins. Los documentos CORE integrados fijan su independencia, pero dejan abiertas `Copyable`, mutabilidad, prelude y API. No se añadirá una segunda representación pública.

Esta propuesta sirve como contrato provisional desde main. CORE puede cambiarla con una PR independiente; una implementación funcional requiere resolver las decisiones públicas pendientes y autorización funcional explícita, además de pasar los gates de prueba de §8.

## 2. Propuesta provisional de contrato de `Bytes`

### Semántica propuesta

- Valor público independiente, una secuencia ordenada de valores `UInt8` sin supuesto de UTF-8.
- Asignación y paso por valor conservan semántica de valor. Compartir storage inmutable, copiar físicamente o separar storage al mutar son opciones de implementación; CoW no es requisito del contrato.
- `count` es la cantidad de bytes. La capacidad y la dirección son privadas, pueden cambiar al mutar y no se prometen estables entre llamadas.
- La secuencia se materializa contiguamente cuando el bridge privado necesita pointer+length; el contrato público no expone ni promete ese layout o un puntero persistente.
- Las operaciones de lectura y escritura se rigen por las reglas de índices de Ashe. Un acceso ordinario fuera de rango conserva la semántica trap existente; una forma checked devuelve `Result`/error sin exponer el almacenamiento.
- Una vista prestada no puede sobrevivir a la vida del dueño. Para el primer API, un subrango que no pueda expresar un borrow seguro se devuelve como un `Bytes` propietario, copiando. No introducir ahora un tipo público `ByteSlice` ni asumir que el sistema actual prueba un borrow a través de `await`.
- Conversión `String`→`Bytes` usa UTF-8 explícitamente. `Bytes`→`String` valida UTF-8 y falla con un error de conversión distinto; nunca reemplaza ni descarta bytes inválidos silenciosamente.
- `Array<UInt8>` puede servir como almacenamiento interno provisional si sus invariantes y costes pasan pruebas. No es un requisito de representación; tampoco se promete zero-copy.

Superficie inicial que CORE e IO deben revisar (nombres ilustrativos, no Ashe compilable):

```text
Bytes.empty
Bytes.from(arrayOfUInt8)
bytes.count
bytes[index]
bytes.checkedAt(index)
bytes.utf8String() throws Utf8Error
String.utf8Bytes()
```

La sintaxis de inicializadores, métodos mutantes, igualdad y errores sigue abierta para CORE. Para el primer slice de transporte basta definir cómo construir, leer y transferir un valor propietario; `capacity`, `reserve`, `append`, slice prestado y `Hashable` no son prerequisitos de GET/POST.

### Alternativas contrastadas

| Referencia primaria | Modelo existente | Aplicación y coste para Ashe |
| --- | --- | --- |
| Rust Vec<u8> / &[u8] | Vec es propietario y mutable, con longitud y capacidad; &[u8] es una vista prestada e inmutable, sin ownership. | Referencia para secuencia contigua, capacity privada y vistas de vida acotada. No copiar layout ni exponer lifetime Rust por C. |
| Rust bytes::Bytes / BytesMut | Bytes es inmutable y clonable; clones y slices pueden compartir storage. BytesMut ofrece acceso mutable exclusivo y puede convertirse en Bytes sin copiar. | Buena optimización privada para Reqwest/Hyper. Sus clones compartidos no definen la semántica de copia observable ni la ABI de Ashe. Zero-copy queda como optimización interna comprobable. |
| Swift Data / Array<UInt8> | Colecciones con semántica de valor y optimizaciones internas; Foundation ofrece vistas temporales/span y una API que comprueba si hay storage contiguo. Los accesos con puntero están limitados al closure. | Referencia para valor y vistas de duración explícita. Contigüidad en una llamada no implica dirección estable ni layout público. |
| Go []byte | Slice es un descriptor sobre un backing array; asignaciones y subslices pueden compartir bytes mutables. HTTP expone el body como stream lector y Request.Context controla cancelación de requests salientes. | Buen modelo de streaming/cancelación. El aliasing mutable requiere ownership separado en Ashe; no modelarlo como valor CoW. |
| Kotlin ByteArray / buffers | ByteArray es un arreglo mutable; para vistas, posición y capacidad existen abstracciones de buffer de plataforma. Ktor modela requests/responses con operaciones suspendibles y cuerpos que pueden leerse como stream. | Útil para la frontera JVM/móvil, inicialmente por copia. No implica CoW ni una abstracción multiplataforma de ownership compatible con Ashe. |
| Tokio/Reqwest Bytes y response body | Reqwest puede materializar el body completo o exponer lectura incremental; Tokio aporta I/O async. | Reusar dentro del provider privado. Un body bufferizado exige límites; streaming requiere backpressure, ownership de chunks y cancelación explícitos. |

**Recomendación y opciones descartadas.** Mantener Bytes como valor público independiente, con contenido inmutable salvo que exista una operación mutante exclusiva del propio valor. Recomiendo que duplicar el valor sea permitido y que una implementación pueda compartir storage inmutable y separarlo al mutar (CoW), sujeto a decisión de CORE sobre Copyable y sus costes. La semántica observable debe ser igual aunque la implementación cambie a slab, storage compartido, allocator distinto o copia. Capacidad, dirección y tipo de backing allocation no forman parte del contrato.

Modelo de coste que debe medirse antes de fijar implementación: con storage compartido, copiar un handle puede costar O(1) más retain/release; mutar por primera vez una copia compartida cuesta O(n) para separar; mutar storage único puede evitar esa copia. Un slice compartido puede retener una asignación mayor que el rango visible, mientras copiar un slice asigna y copia O(n) pero puede soltar el backing mayor. No hacer esa heurística parte de la semántica. CORE debe comparar bytes pequeños, grandes, repetidos, mutación después de copia y slices que viven más que el original, midiendo asignaciones, bytes retenidos y drops.

No recomiendo un alias público a Array<UInt8>: fijaría superficie, restricciones genéricas y evolución interna. Tampoco recomiendo semántica pública mutable compartida como Go slices: una escritura por un alias cambiaría valores observables y complicaría ownership entre tareas. Un handle siempre inmutable al estilo bytes::Bytes es viable, pero por sí solo no define cómo construir o editar buffers; si se elige, CORE debe especificar esas operaciones sin filtrar la representación. No recomiendo un ByteSlice prestado en el primer contrato: el análisis actual no permite prometer un préstamo que cruce await; primero basta con slicing propietario, que puede compartir o copiar según storage y lifetimes. No prometer zero-copy entre Ashe y C/Rust: permitirlo como optimización interna solo si cada lado conserva ownership y una devolución/destrucción inequívoca.

Para interoperabilidad, la primera frontera privada puede pasar pointer+length durante una llamada síncrona y copiar después de admitir la operación. El provider no conserva un borrow Ashe en una tarea. Una respuesta se copia al storage de Ashe antes de retirar el resultado. Rust no libera memoria que Ashe destruye ni a la inversa. Swift Data/Array<UInt8>, Go []byte y Kotlin ByteArray se adaptan inicialmente con copia explícita. Zero-copy futuro requiere un contrato de owner/release que sobreviva a la llamada, no un puntero persistente implícito; la ABI pública C actual sigue siendo scalar-only. OOM/recoverable allocation continúa sujeto al contrato general de CORE: IO debe tener errores de límites/admisión, pero no inventar un error público de allocator.

## 3. Propuesta de API HTTP

Propongo conceptos públicos de Ashe que no mencionen Reqwest ni Tokio: `Request`, `Response`, `Headers`, `HttpStatus` y un tipo de fallo de transporte. El provider selecciona internamente el único `Client` lazy del runtime existente. Crear un `Request` no abre conexiones; la operación empieza al ejecutarse el `Future` bajo el executor Ashe.

Los nombres y llamadas siguientes son un boceto de diseño, no sintaxis actualmente soportada:

```text
const response = try await HTTP.get(url: url, timeout: timeout)
switch response.status {
case 404:
    print("not found")
default:
    const body = response.body
}

const response = try await HTTP.post(
    url: url,
    headers: headers,
    body: requestBytes,
    timeout: timeout
)
```

#### Comparación de superficies HTTP

| Lenguaje / API | Request y response | Body, streaming y cancelación | Lección para Ashe |
| --- | --- | --- | --- |
| Rust http + Reqwest | Tipos de mensaje HTTP y builder del cliente; el provider separa request de response. | Body puede materializarse como bytes o consumirse en stream; future/cancelación pertenece al runtime Rust/provider. | Mantener tipos públicos de Ashe propios y usar Reqwest como adaptador reemplazable. |
| Swift Foundation URLRequest / URLSession | Request configurable y response con status/headers; async devuelve response junto con datos o bytes. | APIs de bytes pueden exponer una secuencia asíncrona; task cancellation se propaga por la tarea Foundation. | Una forma async de alto nivel puede ser sencilla; no importar URLSession ni su modelo de tarea al contrato Ashe. |
| Go net/http | Request, Response, Header y un Client reutilizable. 4xx/5xx son responses; el caller consume/cierra el body. | Response.Body es un reader incremental; Request.Context cancela la operación y su vida, incluido el body. | Reutilizar cliente/pool y hacer explícito quién consume/cierra. En Ashe la cancelación debe seguir siendo estructurada por el executor. |
| Kotlin Ktor Client | Builder de request y HttpResponse; estrategia de cliente/configuración reusable. | Coroutines suspenden la operación y la cancelación del Job interrumpe el trabajo; canales/body APIs permiten lectura incremental. | Adoptar ergonomía suspendible y control explícito del lifecycle sin exponer coroutine types ni un scheduler alternativo. |

#### Superficie recomendada y estado de sintaxis

Primera superficie propuesta: un Client lógico reusable; Request con método, URL, headers y body opcional Bytes; Response con status numérico, headers y body Bytes. GET y POST son conveniences sobre request/send. El ownership de `Client` es una decisión abierta: no se aprueba `Copyable`, dueño único, ni handle compartido. Separar en el diseño `Client`, pool, conexión, request/response, body/stream, buffers y provider handle; para cada recurso definir concurrencia, ownership, cierre y cancelación antes de fijar la API. El provider conserva HTTP status 4xx/5xx como respuestas. Headers aceptan duplicados y lookup ASCII case-insensitive; el contrato debe elegir si conserva orden. La respuesta inicial es bufferizada y limitada. Redirects se desactivan inicialmente para que 3xx siga siendo visible; retries automáticos se desactivan. TLS valida certificados y hostname con el trust store normal.

Errores de request inválido, transporte/TLS, timeout, capacidad/cierre y límite de body/headers deben ser distinguibles en un error HTTP tipado. Conversión UTF-8 pertenece a CORE y no se mezcla con status HTTP. Cancelación estructurada no se presenta como error de transporte: al salir/cancelar el taskgroup, el executor cancela y hace join; el provider conserva sus buffers hasta el acknowledgement de terminación. No se propone todavía cancelación externa ni un nuevo tipo de error de cancelación.

Los ejemplos anteriores son API hipotética completa. En el siguiente ejemplo, las formas de función async, parámetros copy/own, try await y taskgroup sí existen; Client, Response, Bytes.utf8String, HttpError y sus firmas son propuestas y no compilan hoy. El ejemplo usa `copy Client` solo para ilustrar una posible llamada con el lenguaje actual; no recomienda ni decide que `Client` sea `Copyable`.

~~~ashe
async fn loadBytes(client: copy Client, url: own String) throws HttpError -> Bytes {
    const response = try await client.get(url: url, timeoutMilliseconds: 30_000)
    return response.body
}

fn decode(bytes: borrow Bytes) throws ConversionError -> String {
    return try bytes.utf8String()
}

async fn loadPair(client: copy Client, leftURL: own String, rightURL: own String) throws HttpError {
    taskgroup {
        async const left = loadBytes(client: client, url: leftURL)
        async const right = loadBytes(client: client, url: rightURL)
        const leftBytes = try await left
        const rightBytes = try await right
        print(leftBytes.count)
        print(rightBytes.count)
    }
}
~~~

No propongo sintaxis streaming final. Como contrato de fase posterior, un lector pull que retorna a lo sumo un chunk acotado por llamada haría que el siguiente read sea el permiso de avanzar (backpressure); cancelar/drop del reader debe pedir cancelación al provider y conservar chunk/buffers hasta acknowledgement. Requiere una abstracción de secuencia/lector async que hoy no está aprobada. No usar un stream que haga buffering ilimitado por defecto.

GET/POST devuelven `Response` para cualquier status HTTP, incluidos 400, 404 y 500. Un status no es un error de transporte. `Response.body` es un `Bytes` propietario y acotado; leerlo como texto exige conversión UTF-8 explícita. La recomendación provisional para headers es preservar duplicados y hacer lookup ASCII case-insensitive; conservación de orden y codificación de valores siguen abiertas. No se propone cookie jar, redirect automático, retry, streaming en el primer slice, multipart, WebSocket ni parseo JSON.

Errores separados: construcción/validación del request; saturación/admisión; transporte; TLS/certificado; timeout; límite de headers/body; y conversión UTF-8. Cancelación de `taskgroup` sigue siendo la transición de control del contrato IO0 y ejecuta cleanup; no se convierte en un error HTTP ordinario. Si alguna API futura permite cancelación explícita de un request y la observa como resultado, ese outcome debe permanecer distinguible del error de transporte.

## 4. Ownership, presupuesto y cruce FFI

El camino actual tiene propiedades que debe conservar el siguiente slice:

1. Validar URL y límite solicitado antes de copiar o crear tarea.
2. Adquirir cupo común de operaciones y sublímites HTTP por runtime/proceso sin bloquear al owner.
3. Adquirir permiso de bytes antes de reservar o copiar buffers. No conservar punteros prestados de Ashe en Tokio.
4. Crear el trabajo solo después de que la admisión fue exitosa. Un rechazo revierte registro provisional.
5. Mantener URL/request body y respuesta dentro de presupuestos hasta que el task termine o `JoinSet` confirme cancelación/cleanup.
6. Reanudar y consumir el resultado solo en el owner thread; soltar recursos exactamente una vez.

Límites ya codificados en IO3-B1: 32 requests HTTP/runtime, 128/proceso, hasta 4 leases de Client HTTP; body de respuesta máximo 1 MiB; payload lógico de 16 MiB/runtime y 64 MiB/proceso; URL hasta 8 KiB. Las operaciones también consumen cupos comunes del provider. No son límites de sockets, memoria del allocator, RSS ni bytes que el programa conserva tras recibirlos. El límite de cuatro Clients no limita todos los drivers/runtimes Tokio: `start_http` crea/inserta un driver antes de que la admisión del Client pueda rechazar la request. El handoff registra este caso y el límite faltante.

El primer POST necesitaría un límite explícito de request body. El candidato sencillo para medir es 1 MiB/request, con response de hasta 1 MiB, y admisión por bytes para ambos lados. Si ambos coexisten, el presupuesto lógico por operación llega hasta 2 MiB antes de overhead. No se debe asumir ese valor final sin medir las cargas y la presión con 32/128 operaciones.

**Decisión pendiente que bloquea una promesa de bytes por runtime/proceso:** cuando un response se copia a `Bytes` propiedad del programa, esa memoria puede seguir viva mucho después de que el provider retire la operación. Un semáforo liberado al acabar GET solo limita buffers temporales de Rust; no limita todos los bodies que el programa retiene. Opciones:

| Opción | Ventaja | Coste/condición |
| --- | --- | --- |
| Copiar a storage normal de Ashe y retirar el permiso del provider | Frontera simple, sin lifetime cruzado. | Solo garantiza el presupuesto de memoria transitoria del provider; el programa puede conservar respuestas sin límite acumulativo. Debe declararse así. |
| Transferir un lease de bytes con el backing allocation de `Bytes` hasta el último drop | Puede mantener un presupuesto runtime/proceso mientras los clones compartan la asignación. | Requiere contratos de storage y operación compatibles integrados en main para owner, copy, error de construcción, cancelación y drop. No pasar punteros Rust ni añadir callbacks no versionados. |
| Copiar con doble presupuesto temporal y luego soltar staging | Puede acotar el pico de handoff si ambos buffers se cuentan mientras coexisten. | Sigue sin acotar el almacenamiento retenido luego de la transferencia. |

Recomendación: que CORE determine si `Bytes` puede portar un lease privado de almacenamiento sin acoplar su API pública a IO. Si no, IO debe formular la cota solo para almacenamiento del provider y registrar como no acotado por provider el almacenamiento que el programa conserve. No afirmar una cota absoluta de RSS.

### Headers, conexiones y timeouts

La configuración B1 usa no redirects, `retry::never()`, HTTP/1, 5 s de conexión, 30 s total, pool idle timeout de 15 s y máximo de 2 conexiones idle por host. Limita headers a 64 campos; el Hyper fijado tiene un buffer de lectura HTTP/1 de 417,792 B por conexión. Reqwest 0.13.5 no expone configuración de límite en bytes de headers. El conteo no reduce ese techo en bytes.

Los límites 32/runtime y 128/proceso acotan requests activos, no son un máximo general de sockets. `pool_max_idle_per_host(2)` se aplica por host y no crea una cota global cuando el programa toca una cantidad arbitraria de hosts. Para una afirmación de sockets se requiere un contrato separado y un mecanismo soportado por Reqwest; no construir un pool propio ahora. El diseño debe documentar que el pool tiene un límite por host y que la cardinalidad global de hosts no está acotada, o posponer una cota más fuerte hasta encontrar una opción madura.

La respuesta acumulada respeta el body limit, pero `response.chunk()` entrega un chunk antes de verificarlo contra el espacio restante. El tamaño temporal de chunks, buffers del parser/TLS y allocator queda fuera del presupuesto lógico exacto actual. El adapter FFI de prueba también exige que sus punteros de salida sean válidos y disjuntos y solo escribe length/status al tomar un resultado exitoso; una API pública debe envolverlo con salidas definidas en todos los errores.

El contrato propuesto para el primer API público separa límites verificables de memoria total: máximo cuatro runtimes/drivers HTTP vivos por proceso, con lease tomado antes de crear el driver; 32 requests por runtime y 128 por proceso; URL ≤8 KiB, request body ≤1 MiB y response body ≤1 MiB por operación, reservados juntos antes de copiar; payload lógico agregado ≤16 MiB/runtime y ≤64 MiB/proceso mientras el provider conserva la operación o un resultado aún no consumido. El cupo común del provider y sus colas siguen aplicándose además de esos sublímites. La capacidad agotada se informa antes de iniciar I/O; rollback libera toda reserva provisional. Cancelación retiene buffers y permisos hasta el acknowledgement del provider.

El límite de headers debe incluir cantidad y bytes y validarse antes de retener request headers; el response debe quedar por debajo del techo de parser de la versión fijada de Hyper y de cualquier límite público definido antes de implementar. Las conexiones/sockets, DNS, buffers internos de TLS/parser, allocator, stacks y RSS no tienen una cota absoluta demostrada. Los `Bytes` ya transferidos al programa Ashe quedan fuera del presupuesto del provider y requieren un contrato de memoria de CORE; no se afirma que 16/64 MiB limiten la memoria que un programa conserva. El detalle por categoría, el agotamiento y las reservas por fase están en el [handoff](IO3_B2_CORE_IO_HANDOFF.md).

## 5. Reuso, enlace y distribución

- Reusar `tokio_provider` y el driver `current_thread`; no crear runtime por request, `Client` por request ni scheduler paralelo.
- Reusar un Reqwest `Client` por runtime HTTP, lazy y con pooling. Mantener rustls y validación normal. La configuración común desactiva retries y redirects automáticos.
- El código actual sí limita leases de Client a cuatro, pero no tiene un cap global explícito de drivers/runtimes por proceso; un intento HTTP rechazado después de `build_driver` puede dejar el thread/runtime hasta `sink_close`. Esto impide afirmar un presupuesto global de threads/runtimes basado solo en esos cuatro leases.
- Mantener archive base Tokio y archive HTTP opcional. Los tests de enlace demuestran que sync no enlaza bridge, timer/async no HTTP enlaza solo base, y HTTP usa el archive HTTP. El CLI compila/empaqueta ambos archives; esa huella se mide separada de los consumers.
- No introducir feature/profile público de Cargo ni pedir Cargo/rustc al consumidor final. LLVM y Clang siguen siendo backend y linker de consumidores.

La medición final local de `main` inspeccionó los archives embebidos y compiló/ejecutó cuatro consumers con salida exacta en ambos perfiles. Host macOS ARM64, Rust 1.99.1 y Clang 22.1.8. Cada consumer tiene una sola muestra de build/run; los tiempos son descriptivos y no comparaciones pareadas.

| Artefacto | Debug bytes | Release bytes | Enlace observado |
| --- | ---: | ---: | --- |
| CLI `ashe` | 75,068,792 | 30,011,328 | El CLI embebe ambos archives para poder construir consumers. |
| Archive base Tokio | 21,040,936 | 7,190,184 | Sin Reqwest/rustls. |
| Archive HTTP | 37,435,744 | 18,192,688 | Reqwest/rustls. |
| Consumer síncrono | 34,392 | 33,688 | No contiene símbolo del bridge. |
| Consumer async sin networking | 2,685,256 | 2,666,360 | Contiene bridge base; sin Reqwest/rustls ni símbolo HTTP. |
| Consumer timer Tokio | 2,686,136 | 2,667,368 | Contiene bridge base; sin Reqwest/rustls ni símbolo HTTP. |
| Consumer privado HTTP/1 GET | 11,367,464 | 11,348,680 | Contiene `ashe_io_tokio_http_get` y cadenas/símbolos Reqwest/rustls. |

Se construyeron con el CLI Debug de 75,068,792 B y salida de consumer seleccionada por `--release`; cada uno terminó con status 0 y stderr vacío. El HTTP test usa el adaptador C privado y server loopback. El tamaño HTTP Release supera al consumer timer Release en 8,681,312 B para estos fixtures; no se generaliza a toda aplicación. Los archives ocupan 25,382,872 B juntos en Release y el `__TEXT,__const` del CLI es 25,813,016 B, lo que confirma que su archivo ejecutable almacena ambos. Esto describe el tamaño actual, no propone cambiar la distribución. No se midió un CLI contrafactual sin el archive HTTP. JSON, hashes y observaciones de símbolos están en [`async-distribution-main-20261227.json`](../benchmarks/results/async-distribution-main-20261227.json).

## 6. Benchmark async integrado

`benchmarks/results/async-final-main-matrix-20261227.json` se capturó en macOS 27.3.1 ARM64 con Rust 1.99.1 y Clang 22.1.8, commit fuente `fa2cb96b8ece89ad3f5fc66377aa83a917481f30`, antes de que #78, #93, #95 y #98 se integraran. Ejecutó 45 combinaciones (nueve formas × 1/8/16/32/64) y tres rondas alternadas. Antes del intervalo medido, cada combinación ejecutó `ashe run` con salida exacta, stderr vacío, status 0 y hash de fuente; el harness volvió a comprobar la identidad de fuente al perfilar. El registro marca `working_tree_dirty=true`; el hash del código del compilador y los hashes por fuente/LLVM identifican las entradas medidas, pero el resultado no se describe como un checkout limpio. El reporte Clang guarda el archivo crudo comprimido y su hash. `await_loop` mantiene el binario/IR constante mientras cambia su bound, separando concurrencia dinámica de fuente desenrollada. Esta evidencia caracteriza ese snapshot y no se atribuye a `main@b4269d6`.

Resumen de casos (tiempo de emisión es del emisor; check y RSS p50 se calculan de 3 muestras). El JSON tiene todos los p50/p95 y hashes:

| Forma | n | Fuente B | LLVM B | Bloques | Instrucciones | Emisión LLVM ms¹ | `ashe check` p50/p95 ms² | RSS p50/p95 MiB² |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Sync desenrollado | 64 | 3,414 | 13,295 | 45 | 360 | 0.447 | 6.67 / 6.94 | 5.67 / 5.72 |
| Await secuencial | 64 | 2,438 | 600,689 | 5,163 | 13,661 | 13.283 | 20.17 / 20.31 | 7.14 / 7.14 |
| Await loop, un await estático | 64 | 317 | 24,932 | 130 | 460 | 0.411 | 5.74 / 6.23 | 5.47 / 5.47 |
| Taskgroup + await all | 64 | 3,717 | 294,704 | 1,624 | 6,199 | 4.731 | 11.59 / 11.83 | 7.44 / 7.59 |
| Child async + await all simulado | 64 | 3,965 | 299,088 | 1,650 | 6,287 | 4.952 | 12.25 / 15.48 | 7.59 / 7.59 |
| Owned cleanup | 64 | 4,293 | 323,528 | 1,629 | 6,533 | 5.145 | 12.25 / 14.48 | 7.53 / 7.56 |
| Throws + cleanup | 64 | 4,548 | 425,666 | 2,094 | 8,885 | 21.638 | 30.71 / 31.00 | 11.62 / 11.66 |

¹ Una medida de emisión por combinación; no se calcula p95. ² Tres muestras; p95 nearest-rank equivale al máximo. El artefacto conserva las tres muestras, la salida esperada y hashes para reproducción. El trabajo de fuente desenrollada crece con la cantidad de awaits y estados, aunque no vuelve a la expansión de 81k bloques observada antes. `await_loop` muestra que variar el bound dinámico no añade bloques. Son observaciones de estos fixtures, no prueba de linealidad general. Clang `-O2` en el caso simulado actual recibió 299,088 B/1,650 bloques/6,287 instrucciones y emitió 650,565 B/1,245 bloques/8,218 instrucciones. No se repite una campaña cara de 128 s en este módulo porque ese input expandido ya no existe en el main integrado.

Evidencia emparejada incremental complementaria:

- #81 aislado en el mismo fixture fallible de 64 children: DWARF IR 7,721,984 → 513,304 B, bloques 34,410 → 2,094, instrucciones 146,276 → 8,885; `opt -passes=verify` pasó. Esto no atribuye valores a otros workloads.
- #74, en tres pares de Clang sobre el fixture fallible anterior a #81, redujo LLVM optimizado de 37,573,962 a 3,881,114 B. Runtime Debug/Release tuvo 30 muestras: p50/p95 4.144/4.712 vs 4.079/4.805 ms Debug y 4.082/4.512 vs 4.128/5.927 ms Release. Son commits y fixture históricos, no el resultado final actual.
- #86, seis pares intercalados del build full CLI de un fixture de 64 children (HEADs `cd7ae9b` vs `40fa7fe`): Debug p50 1.985 → 1.024 s, Release 3.756 → 1.793 s. RSS p50 138.1 → 84.6 MiB Debug y 215.7 → 122.7 MiB Release; binario p50 2,917,272 → 2,785,176 B Debug y 2,832,096 → 2,716,512 B Release. Salida SHA idéntica. Con seis muestras p95 es el máximo y hay variación amplia; no se midió ejecución ni cancelación para #86.
- `async-cleanup-final-64-20261226.json` conserva tres muestras de Clang no-DWARF del baseline vs cleanup de #71 (127.305 → 1.084 s p50) y un build CLI por perfil; no es comparación final ni resultado general de `ashe build`.

#70 elimina el `children.iter().position(...)` repetido y conserva el índice disponible en el recorrido. Se mantiene como corrección estructural dentro del baseline integrado; no hay en los resultados revisados una comparación de tiempo aislada que permita atribuirle una mejora porcentual. Las cifras de cada PR usan fixtures y pares que aíslan el cambio correspondiente; no se multiplican ni suman para fabricar una delta causal total de #70+#71+#74+#81+#86.

La cancelación masiva de 1,000 timers no se repitió para este snapshot. El test funcional existente cubre 1,000 timers con cancelación 10/50/100%, pero no constituye un benchmark cronometrado. Este documento no contiene una medición temporal post-#86 ni atribuye al workflow de CI evidencia de latencia. El intento histórico de más de diez minutos no es evidencia de fallo funcional ni se extrapola.

### Backlog: protocolo post-#86 para 1,000 operaciones

No ejecutar hasta que se autorice esa campaña y haya capacidad de almacenamiento suficiente. Reutilizar el fixture funcional existente. Comparar el parent de #86 con main integrado posterior a #86, con la misma fuente, host, toolchain, flags y límites; registrar los SHAs exactos, hashes de source/IR/binary, perfil Debug/Release y salida funcional esperada. Usar cinco pares alternados como mínimo cuando el costo sea razonable, conservar todas las muestras crudas y reportar mediana, p95 y dispersión. Cada compilación funcional debe salir con status 0, stdout exacto y stderr vacío antes de aceptar sus tiempos.

| Fase | Procedimiento reproducible |
| --- | --- |
| Frontend | Medir carga, lex/parse y análisis hasta el límite anterior a IR con el harness/instrumentación existente si separa esas fases; si no, reportar solo el tiempo agregado medible, sin atribuirlo al frontend. |
| Generación LLVM | Usar el emisor interno recuperable de #91 para guardar .ll; cronometrar lowering/emisión por separado cuando exponga ambas etapas, y archivar el .ll y SHA-256 por ronda. |
| Optimización | Medir la herramienta opt con pipeline y versión fijados sobre el .ll guardado; reportar tiempo, RSS y tamaño/bloques/instrucciones de entrada y salida. Si la ruta de producto usa Clang sin opt, medir además clang -O2 -c como etapa distinta y no llamarla tiempo puro de optimizador. |
| Linking | Reusar el mismo objeto generado para el par y medir la invocación de link por separado; guardar command line, librerías y tamaño/hash del ejecutable. |
| Ejecución | Correr el binario final con validación de status/stdout/stderr y medir wall, CPU, throughput y resultado en rondas alternadas. |
| Memoria | Capturar RSS máximo por cada fase con la herramienta nativa del host (por ejemplo, /usr/bin/time -l en macOS o /usr/bin/time -v en Linux), registrando unidades y plataforma; distinguir proceso de compilación y programa. |
| Cancelación | Instrumentar start de cancelación hasta el acknowledgement/join de los 1,000 hijos, además de shutdown total; medir p50/p95, y conservar el conteo de children terminados y recursos liberados. No inferir latencia desde el test funcional. |

Mantener separado el tiempo de ashe build completo para medir el costo de usuario. Usar targets aislados y no mezclar .ll Debug/Release ni binarios de hosts distintos. Esta es una especificación de campaña pendiente, no evidencia ni promesa de performance.

## 7. Límites de evidencia

La matriz actual es evidencia de compilación y validación funcional con el CLI Debug; sus tiempos no son comparación baseline/candidato. Los pares de #74/#81/#86 mantienen SHAs históricos y alcances separados. IO3-B1 sigue como runtime/provider baseline: a 32 GET admitidos reporta 3.254 ms wall interno, 3.370 ms CPU, RSS 10,288 KiB y wake-to-resume p50/p95 11.125/23.583 μs entre 1,280 observaciones. No hay p99 ni comparación semánticamente equivalente de otro proveedor. La distribución tiene una sola muestra de build y run por consumer/profile y no aporta p50/p95 ni una comparación contrafactual del CLI sin el archive HTTP.

La matriz integrada de `main` es una caracterización del estado actual. No es una comparación cuantitativa pareada de la mejora acumulada de #70/#71/#74/#81/#86; las cifras históricas de cada PR conservan su propio SHA y alcance.

#86 no tiene benchmark de latencia cancel/shutdown; sus seis pares miden build/RSS/tamaño. La cancellation helper cambia una ruta de ejecución y requiere medición emparejada antes de afirmar que no cambian sus costes. Tests y sanitizers demuestran corrección de casos cubiertos, no velocidad. La campaña de 1,000 timers permanece en backlog y no se ha ejecutado.

## 8. Criterios propuestos para un gate funcional posterior

Este documento no autoriza POST ni API pública. Antes de proponer una implementación, los contratos y decisiones que siguen deben estar documentados en main y la implementación debe tener autorización funcional explícita. Las propuestas de cambio pueden llegar mediante PRs independientes; no se requiere aprobación directa de un agente de otro componente:

1. `Bytes`: valor/CoW, índice/bounds, mutación, UTF-8, slice/borrow, error y drop; ninguna API afirma layout Rust o punteros estables.
2. Si el presupuesto runtime/proceso cubre solo buffers transitorios del provider o si un lease sigue al `Bytes` del consumidor hasta su último drop.
3. Request/response/error/status/headers API, con 4xx/5xx como respuestas y cancelación como control estructurado.
4. Máximos de request/response, bytes por op/runtime/proceso, cupo común de operaciones, headers y política de pool/conexiones sin confundirlos con RSS.
5. Timeouts, redirects/retries, certificados normales, server fixture local y TLS sin callbacks criptográficos propios.
6. Link condicional comprobado por símbolos/tamaño para sync, async sin HTTP, timers, HTTP y CLI Debug/Release.

Luego aceptar implementación solo con server local determinista; GET/POST; body binary y UTF-8 inválido; status 200/204/400/404/500; respuesta incompleta, lectura rota, headers/content-length/chunked y límites; admission full/recovery; cancelación en cada fase, carreras y shutdown; reuse Client/pool; TLS CA válida/no confiable/hostname/expirado/handshake/cancelación. Medir p50/p95/p99, throughput, CPU/RSS, tamaños, bytes temporales/retained, colas, conexiones observadas, cancelación y shutdown con workloads equivalentes y suficientes repeticiones. ASan/TSan/UBSan deben describir cobertura real; LSan solo donde la toolchain lo soporte.

**Dictamen:** GO como propuesta arquitectónica provisional, no como autorización de código funcional. El ownership de Bytes retenidos por el consumidor, la cota global de conexiones y las decisiones semánticas listadas arriba permanecen abiertos.

## 9. Fuentes primarias

Versiones fijadas por `crates/ashe-cli/io-bridge/Cargo.lock.in`: bytes 1.12.2, Reqwest 0.13.5, Hyper 1.13.1 y Tokio 1.54.2. Documentación oficial y archivos de código fuente:

- Rust `Vec<T>`: [API](https://doc.rust-lang.org/std/vec/struct.Vec.html); implementación `library/alloc/src/vec/mod.rs` en [rust-lang/rust](https://github.com/rust-lang/rust/blob/master/library/alloc/src/vec/mod.rs). Slices: [API](https://doc.rust-lang.org/std/primitive.slice.html), [Reference](https://doc.rust-lang.org/reference/types/slice.html).
- `bytes` 1.12.2: [`Bytes`](https://docs.rs/bytes/1.12.2/bytes/struct.Bytes.html), [`BytesMut`](https://docs.rs/bytes/1.12.2/bytes/struct.BytesMut.html), crate source [`src/bytes.rs`](https://docs.rs/crate/bytes/1.12.2/source/src/bytes.rs).
- Swift `Data`: [Foundation API](https://developer.apple.com/documentation/foundation/data), [swift-foundation `Data.swift`](https://github.com/swiftlang/swift-foundation/blob/main/Sources/FoundationEssentials/Data/Data.swift). Swift `Array`: [API](https://developer.apple.com/documentation/swift/array), [stdlib `Array.swift`](https://github.com/swiftlang/swift/blob/main/stdlib/public/core/Array.swift).
- Go: [specification, slice types](https://go.dev/ref/spec#Slice_types), runtime [`src/runtime/slice.go`](https://github.com/golang/go/blob/master/src/runtime/slice.go).
- Zig: [0.15.2 language reference, slices](https://ziglang.org/documentation/0.15.2/#Slices); allocator and ownership are explicit in surrounding standard-library APIs.
- Kotlin `ByteArray`: [Kotlin standard library API](https://kotlinlang.org/api/core/kotlin-stdlib/kotlin/-byte-array/); it is a primitive array type rather than a COW byte buffer.
- Tokio `ReadBuf`: [1.54.2 API](https://docs.rs/tokio/1.54.2/tokio/io/struct.ReadBuf.html), source [`tokio/src/io/read_buf.rs`](https://github.com/tokio-rs/tokio/blob/tokio-1.54.2/tokio/src/io/read_buf.rs).
- Reqwest 0.13.5: [`Response::bytes`](https://docs.rs/reqwest/0.13.5/reqwest/struct.Response.html#method.bytes), [`ClientBuilder`](https://docs.rs/reqwest/0.13.5/reqwest/struct.ClientBuilder.html), response source [`src/async_impl/response.rs`](https://github.com/seanmonstar/reqwest/blob/v0.13.5/src/async_impl/response.rs).
- Rust HTTP message types: [`http::Request`](https://docs.rs/http/latest/http/request/struct.Request.html) and [`http::Response`](https://docs.rs/http/latest/http/response/struct.Response.html). Reqwest's [`Response::chunk`](https://docs.rs/reqwest/0.13.5/reqwest/struct.Response.html#method.chunk) documents incremental body reads.
- Swift HTTP and bytes: [`URLRequest`](https://developer.apple.com/documentation/foundation/urlrequest), [`URLSession.bytes(for:delegate:)`](https://developer.apple.com/documentation/foundation/urlsession/bytes%28for:delegate:%29), and [`URLSession.AsyncBytes`](https://developer.apple.com/documentation/foundation/urlsession/asyncbytes).
- Go HTTP: [`net/http`](https://pkg.go.dev/net/http), [`Request.Context`](https://pkg.go.dev/net/http#Request.Context), and [`Response.Body`](https://pkg.go.dev/net/http#Response).
- Kotlin/JVM buffers and HTTP: [`java.nio.ByteBuffer`](https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/nio/ByteBuffer.html), [Ktor client requests](https://ktor.io/docs/client-requests.html), and [Ktor response bodies](https://ktor.io/docs/client-responses.html).

**Alcance de validación de enlaces:** se verificaron referencias locales del repositorio. No se comprobó reachability de URLs externas en esta ejecución: el entorno previamente rechazó la cadena de certificados CA durante esas solicitudes. No se desactivó TLS ni la validación de certificados; la presencia de una URL aquí identifica una fuente consultada/documentada, no garantiza que responda desde cualquier entorno.
