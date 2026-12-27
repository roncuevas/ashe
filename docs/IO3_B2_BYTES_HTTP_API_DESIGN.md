# IO3-B2 — Bytes y superficie HTTP pública

**Estado:** propuesta de diseño, sin implementación ni autorización funcional. El nombre IO3-B2 es provisional; el roadmap actual solo nombra IO3 como slice y IO3-B1 como prueba privada de GET. Este documento no concede GO de HTTP público ni GO global de v0.9.

**Base de la evidencia de profiling:** `main` en `fa2cb96b8ece89ad3f5fc66377aa83a917481f30`, con #70, #71, #74, #81, #82 y #86 integrados. La matriz conserva SHA de fuente, CLI, emisor, harness, fixtures y LLVM; es un snapshot histórico, no una medición del `main` actual.

**Base documental actualizada:** este diseño se reconcilió con `main@b4269d6`, que ya integra #78, #93, #95 y #98. `CORE_LANGUAGE_II.md` y `CORE_2_NUMERICS.md` están en `main`: CORE define `Bytes` como tipo público independiente, permite `Array<UInt8>` como representación interna provisional y descarta un alias público permanente. Siguen abiertas la superficie pública (decisión 6a), la ubicación en el prelude y las reglas concretas de representación, ownership y mutación. Esas decisiones de diseño no implementan `Bytes` ni autorizan su API. CORE conserva la propiedad del tipo y sus enums compartidos; el contrato de transporte y los cambios compartidos a `Type` requieren acuerdo CORE/IO. Véase el [handoff CORE/IO](IO3_B2_CORE_IO_HANDOFF.md).

## 1. Dictamen de estado

IO3-B1 implementa y endurece un GET privado HTTP/1 con Reqwest 0.13.5, rustls y servidor loopback determinista. Reutiliza el executor C/LLVM, la ready queue, el wake sink y el runtime Tokio `current_thread`. El `Client` es lazy y reutilizado por runtime. El proveedor conserva admisión acotada, cancelación estructurada y verificación TLS normal. No hay API HTTP pública, POST, tipos públicos de headers/body, streaming público ni JSON automático.

`UInt8` ya está representado y probado en el código integrado. `Bytes` aún no aparece como tipo público en los enums de semántica/IR ni en el registro de builtins. El material CORE no integrado solo fija la independencia como dirección aprobada; no fija `Copyable`, mutabilidad, prelude, layout ni API. IO no añadirá otra representación pública.

La siguiente entrega propuesta es un gate documental conjunto CORE/IO para `Bytes` y la superficie HTTP. Solo después de aprobar ese contrato y comprobar los puntos de aceptación de §8 se propondría un PR funcional acotado.

## 2. Contrato de `Bytes` para acordar con CORE

### Semántica propuesta

- Valor público independiente, una secuencia ordenada de valores `UInt8` sin supuesto de UTF-8.
- Asignación y paso por valor conservan semántica de valor. El almacenamiento puede compartirse internamente hasta una mutación, que aplica CoW y preserva la independencia observable. La decisión sigue los valores `Array` actuales.
- `count` es la cantidad de bytes. La capacidad y la dirección son privadas, pueden cambiar al mutar y no se prometen estables entre llamadas.
- La secuencia se materializa contiguamente cuando el bridge privado necesita pointer+length; el contrato público no expone ni promete ese layout o un puntero persistente.
- Las operaciones de lectura y escritura se rigen por las reglas de índices de Ashe. Un acceso ordinario fuera de rango conserva la semántica trap existente; una forma checked devuelve `Result`/error sin exponer el almacenamiento.
- Una vista prestada no puede sobrevivir a la vida del dueño. Para el primer API, un subrango que no pueda expresar un borrow seguro se devuelve como un `Bytes` propietario, copiando. No introducir ahora un tipo público `ByteSlice` ni asumir que el sistema actual prueba un borrow a través de `await`.
- Conversión `String`→`Bytes` usa UTF-8 explícitamente. `Bytes`→`String` valida UTF-8 y falla con un error de conversión distinto; nunca reemplaza ni descarta bytes inválidos silenciosamente.
- La representación puede comenzar con `Array<UInt8>` si CORE confirma layout, CoW y coste. El contrato no fija esa representación; tampoco promete zero-copy.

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

La sintaxis de inicializadores, métodos mutantes, igualdad y errores requiere una decisión de CORE. Para el gate de transporte solo hace falta acordar cómo construir, leer y transferir un valor propietario; `capacity`, `reserve`, `append`, slice prestado y `Hashable` no son prerequisitos del primer GET/POST.

### Alternativas contrastadas

| Referencia primaria | Modelo existente | Aplicación y coste para Ashe |
| --- | --- | --- |
| Rust `Vec<u8>` y `&[u8]` | `Vec` posee buffer contiguo mutable con `len`/`capacity`; slice es una vista prestada. | Buen modelo para layout y vista, pero `Vec` no aporta CoW. No exponer su layout ni lifetime por C. |
| `bytes::Bytes` 1.12.2 / `BytesMut` | `Bytes` es un handle inmutable clonable y segmentable que comparte almacenamiento; `BytesMut` ofrece mutación exclusiva y congelación. | Adecuado dentro de Rust/Hyper para reducir copias. No usarlo como ABI ni equiparar sus clones/slices con la semántica pública Ashe sin prueba. |
| Swift `Data` y `Array<UInt8>` | Tipos de valor; las implementaciones estándar usan storage optimizado y CoW en mutaciones. | Referencia cercana a la semántica deseada. No garantiza que el almacenamiento sea contiguous/stable durante cualquier borrow. |
| Go `[]byte` | Descriptor de vista sobre un backing array; asignar o cortar puede compartir bytes mutables. | Eficiente, pero aliasing observable no coincide con valor CoW de Ashe. |
| Zig `[]const u8` / `[]u8` | Slices prestados; el owner y allocator se gestionan aparte. | Buena guía para distinguir vista de propiedad, pero no es un tipo propietario público equivalente a `Bytes`. |
| Kotlin `ByteArray` | Array mutable de bytes en JVM/Native, copias explícitas. | Interop sencilla por copia y sin CoW de lenguaje. Útil para la frontera móvil, no para decidir la semántica Ashe. |
| Tokio/Reqwest `Bytes` y `Response::bytes()` | Tokio/Hyper usan `Bytes` para buffers; Reqwest puede recolectar el body en `Bytes`, o usar streams cuando se habilitan. | Reusar en Rust privado; la superficie Ashe puede permanecer independiente y acotada. `Response::bytes()` materializa el body entero, por lo que exige límite antes y durante la lectura. |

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

GET/POST devuelven `Response` para cualquier status HTTP, incluidos 400, 404 y 500. Un status no es un error de transporte. `Response.body` es un `Bytes` propietario y acotado; leerlo como texto exige conversión UTF-8 explícita. Headers preservan duplicados; el orden de recepción solo se garantiza si CORE/IO lo eligen. Si no, se documenta un multimap de valores por nombre sin orden estable. No se propone cookie jar, redirect automático, retry, streaming, multipart, WebSocket ni parseo JSON.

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
| Transferir un lease de bytes con la backing allocation de `Bytes` hasta el último drop | Puede mantener un presupuesto runtime/proceso mientras los clones CoW compartan la asignación. | Requiere contrato conjunto CORE/IO para dueño, clone, COW, error de construcción, cancelación y drop. No pasar punteros Rust ni añadir callbacks no versionados. |
| Copiar con doble presupuesto temporal y luego soltar staging | Puede acotar el pico de handoff si ambos buffers se cuentan mientras coexisten. | Sigue sin acotar el almacenamiento retenido luego de la transferencia. |

Recomendación: que CORE determine si `Bytes` puede portar un lease privado de almacenamiento sin acoplar su API pública a IO. Si no, IO debe formular la cota solo para almacenamiento del provider y registrar como no acotado por provider el almacenamiento que el programa conserve. No afirmar una cota absoluta de RSS.

### Headers, conexiones y timeouts

La configuración B1 usa no redirects, `retry::never()`, HTTP/1, 5 s de conexión, 30 s total, pool idle timeout de 15 s y máximo de 2 conexiones idle por host. Limita headers a 64 campos; el Hyper fijado tiene un buffer de lectura HTTP/1 de 417,792 B por conexión. Reqwest 0.13.5 no expone configuración de límite en bytes de headers. El conteo no reduce ese techo en bytes.

Los límites 32/runtime y 128/proceso acotan requests activos, no son un máximo general de sockets. `pool_max_idle_per_host(2)` se aplica por host y no crea una cota global cuando el programa toca una cantidad arbitraria de hosts. Para una afirmación de sockets se requiere un contrato separado y un mecanismo soportado por Reqwest; no construir un pool propio ahora. El diseño debe documentar que el pool tiene un límite por host y que la cardinalidad global de hosts no está acotada, o posponer una cota más fuerte hasta encontrar una opción madura.

La respuesta acumulada respeta el body limit, pero `response.chunk()` entrega un chunk antes de verificarlo contra el espacio restante. El tamaño temporal de chunks, buffers del parser/TLS y allocator queda fuera del presupuesto lógico exacto actual. El adapter FFI de prueba también exige que sus punteros de salida sean válidos y disjuntos y solo escribe length/status al tomar un resultado exitoso; una API pública debe envolverlo con salidas definidas en todos los errores.

El contrato propuesto para el primer API público separa límites verificables de memoria total: máximo cuatro runtimes/drivers HTTP vivos por proceso, con lease tomado antes de crear el driver; 32 requests por runtime y 128 por proceso; URL ≤8 KiB, request body ≤1 MiB y response body ≤1 MiB por operación, reservados juntos antes de copiar; payload lógico agregado ≤16 MiB/runtime y ≤64 MiB/proceso mientras el provider conserva la operación o un resultado aún no consumido. El cupo común del provider y sus colas siguen aplicándose además de esos sublímites. La capacidad agotada se informa antes de iniciar I/O; rollback libera toda reserva provisional. Cancelación retiene buffers y permisos hasta el acknowledgement del provider.

El límite de headers debe incluir cantidad y bytes y validarse antes de retener request headers; el response debe quedar por debajo de un techo de parser de la versión fijada de Hyper y del límite público acordado. Las conexiones/sockets, DNS, buffers internos de TLS/parser, allocator, stacks y RSS no tienen una cota absoluta demostrada. Los `Bytes` ya transferidos al programa Ashe quedan fuera del presupuesto del provider y requieren un contrato de memoria propio de CORE; no se afirma que 16/64 MiB limiten la memoria que un programa conserva. El detalle por categoría, el agotamiento y las reservas por fase están en el [handoff CORE/IO](IO3_B2_CORE_IO_HANDOFF.md).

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

La cancelación masiva de 1,000 timers no se repitió para este snapshot. El test funcional existente cubre 1,000 timers con cancelación 10/50/100%, pero no constituye un benchmark cronometrado. PR #91 documenta el origen causal anterior a #86 y recupera un método reproducible para emitir LLVM; no aporta una medición temporal post-#86. No se atribuye al workflow de CI evidencia de latencia. El intento histórico de más de diez minutos no es evidencia de fallo funcional ni se extrapola.

## 7. Límites de evidencia

La matriz actual es evidencia de compilación y validación funcional con el CLI Debug; sus tiempos no son comparación baseline/candidato. Los pares de #74/#81/#86 mantienen SHAs históricos y alcances separados. IO3-B1 sigue como runtime/provider baseline: a 32 GET admitidos reporta 3.254 ms wall interno, 3.370 ms CPU, RSS 10,288 KiB y wake-to-resume p50/p95 11.125/23.583 μs entre 1,280 observaciones. No hay p99 ni comparación semánticamente equivalente de otro proveedor. La distribución tiene una sola muestra de build y run por consumer/profile y no aporta p50/p95 ni una comparación contrafactual del CLI sin el archive HTTP.

La matriz integrada de `main` es una caracterización del estado actual. No es una comparación cuantitativa pareada de la mejora acumulada de #70/#71/#74/#81/#86; las cifras históricas de cada PR conservan su propio SHA y alcance.

#86 no tiene benchmark de latencia cancel/shutdown; sus seis pares miden build/RSS/tamaño. La cancellation helper cambia una ruta de ejecución y requiere medición emparejada antes de afirmar que no cambian sus costes. Tests y sanitizers demuestran corrección de casos cubiertos, no velocidad. La campaña de 1,000 timers queda pendiente de coordinación.

## 8. Criterios propuestos para un gate funcional posterior

No iniciar POST ni API pública hasta que CORE e IO acuerden por escrito:

1. `Bytes`: valor/CoW, índice/bounds, mutación, UTF-8, slice/borrow, error y drop; ninguna API afirma layout Rust o punteros estables.
2. Si el presupuesto runtime/proceso cubre solo buffers transitorios del provider o si un lease sigue al `Bytes` del consumidor hasta su último drop.
3. Request/response/error/status/headers API, con 4xx/5xx como respuestas y cancelación como control estructurado.
4. Máximos de request/response, bytes por op/runtime/proceso, cupo común de operaciones, headers y política de pool/conexiones sin confundirlos con RSS.
5. Timeouts, redirects/retries, certificados normales, server fixture local y TLS sin callbacks criptográficos propios.
6. Link condicional comprobado por símbolos/tamaño para sync, async sin HTTP, timers, HTTP y CLI Debug/Release.

Luego aceptar implementación solo con server local determinista; GET/POST; body binary y UTF-8 inválido; status 200/204/400/404/500; respuesta incompleta, lectura rota, headers/content-length/chunked y límites; admission full/recovery; cancelación en cada fase, carreras y shutdown; reuse Client/pool; TLS CA válida/no confiable/hostname/expirado/handshake/cancelación. Medir p50/p95/p99, throughput, CPU/RSS, tamaños, bytes temporales/retained, colas, conexiones observadas, cancelación y shutdown con workloads equivalentes y suficientes repeticiones. ASan/TSan/UBSan deben describir cobertura real; LSan solo donde la toolchain lo soporte.

**Recomendación:** GO para revisión del diseño conjunto CORE/IO, no para código funcional todavía. El ownership de los bytes del consumidor frente al presupuesto runtime/proceso y la cota global de conexiones permanecen abiertos.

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
