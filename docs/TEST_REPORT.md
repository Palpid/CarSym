# Informe de pruebas: primera ronda del Gauntlet Critic (H0)

Rama `feature/h0-viability`. Entorno: Linux, Godot 4.7.2.

```sh
export CARGO_TARGET_DIR=<directorio en un disco rápido> CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
bash ci/check.sh            # formato, clippy, tests, humo de Godot y G01
bash ci/g01-delete-godot.sh
```

Resultado: `ci/check.sh` termina con `PASSED: every check ran`, incluido `G01 PASS`. Con `CI=1 GODOT=/nonexistent/godot` termina con código 1 y lista la comprobación omitida.

## Hallazgos

| # | Hallazgo | Corrección | Evidencia (`cargo test -p ...`) | Estado | Commit |
|---|---|---|---|---|---|
| 1 | El analizador se colgaba con muchos atributos | Preanálisis lineal que limita atributos y espacios de nombres | `sim-map --test hostile` (antes: más de 60 s) | Corregido | 11e2aa9 |
| 2 | Vehículos que se atravesaban | Subpasos de Rapier según la velocidad de aproximación; el CCD de Rapier no barre un cuerpo CCD contra otro | `sim-physics --test tunnelling` (antes: 0,80 m de penetración a 75 m/s) | Corregido hasta 300 m/s de aproximación | 1254c37 |
| 3 | Una petición bloqueaba el servidor unos 70 min | Plazo de 60 s por petición, cancelación, cola de 32 | `sim-api --test budget`, `integration-tests --test mcp` | Corregido, con reservas | db54de5 |
| 4 | Eventos pendientes sin límite | Máximo 4 096 | `sim-core --test world` | Corregido | 659186c |
| 5 | Apariciones no válidas aceptadas | Validación en núcleo y física, `invalid_spawn` | `sim-physics --test spawn`, `sim-api --test session` | Corregido | 659186c |
| 6 | Se perdían los eventos a partir de 1 000 | `get_events`, `events_from`, historial de 20 000 | `sim-api --test events` | Corregido | c92db42 |
| 7 | El cortafuegos de dependencias era una lista negra | Lista blanca de dependencias directas y transitivas | `architecture-tests` (antes: `sdl3` pasaba) | Corregido | aa95290 |
| 8 | Campos desconocidos aceptados | `deny_unknown_fields` en todas las entradas | `sim-api --test strictness` | Corregido | ebaf0a3 |
| 9 | Peticiones MCP en cadena reordenadas | Un único trabajador y orden fijado en el transporte | `integration-tests --test mcp pipelined` (antes: `stale_input`) | Corregido | db54de5 |
| 10 | Carriles de rampa desaparecían | Se incluyen con su tipo; `paramPoly3` documentado como no soportado | `sim-map --test hostile` | Corregido | 11e2aa9 |
| 11 | La validación solo miraba la entrada de cada carril | Comprobación exacta de todo el carril, con coste acotado | `sim-map --test hostile` | Corregido | 11e2aa9 |
| 12 | Especificaciones aceptadas que volcaban | Límites de vuelco lateral y de cabeceo | `sim-physics --test stability` (antes: 12 de 36 volcaban) | Corregido para terreno llano | c50d210 |
| 13a | Paso de tiempo sin mínimo | Mínimo 0,0001 s | `sim-core --test world` | Corregido | 659186c |
| 13b | `ci/check.sh` no ejecutaba G01 ni resumía omisiones | Ejecuta G01, imprime `SKIPPED` y falla con `CI=1` | comandos de arriba; `ci/check.sh` dos veces seguidas | Corregido; la reutilización del directorio de G01 requirió `tar --touch` | 89a8a75 y el commit de este informe |
| 13c | Tras un fallo la tecla de reinicio no funcionaba | El fallo detiene la conducción, no la lectura de entrada | `ci/godot-smoke.sh` | Corregido | 89a8a75 |
| 13d | Segundo bloque `<right>` ignorado y `planView` discontinuo aceptado | Se rechazan | `sim-map --test hostile` | Corregido | 11e2aa9 |
| 13e | Claves JSON repetidas en `simctl session` | Se rechazan | `sim-api --test strictness` | Corregido | ebaf0a3 |
| 13f | `arguments` de texto devolvía "método no encontrado" | `-32602` | `integration-tests --test mcp not_an_object` | Corregido | db54de5 |
| 13g | Errores de sintaxis MCP sin respuesta | Documentado: decisión del SDK `rmcp` | `docs/MCP_REFERENCE.md` | No corregido | |

## Calidad de la evidencia

- Los puntos 4, 5 y 13a tienen tests escritos antes del código, pero usan símbolos nuevos y no se ejecutaron en rojo por separado.
- En el punto 10, y en `validate()` y el límite total de atributos, el rojo fue solo de compilación (API nueva).
- Los puntos 10 y 11 se prueban en `sim-map`; no hay un test específico a través de `sim-api`.

## Rendimiento

`cargo run --release -p sim-physics --example throughput`, medianas en ticks por segundo. La máquina tiene bastante ruido.

| Momento | 1 vehículo | 100 vehículos |
|---|---|---|
| Antes de la ronda | 142 310 | 2 749 |
| Comparación seguida, antes de los subpasos | 123 650 | 2 447 |
| Comparación seguida, con subpasos | 111 150 y 128 704 | 2 254 y 2 312 |
| Final de la ronda | 123 019 y 129 147 | 2 528 y 2 045 |

El banco de pruebas no incluye pares que se aproximan a gran velocidad: esos ticks pueden ejecutar hasta 128 pasos de Rapier.

## Pendiente

- Un paso no se puede interrumpir y no se ha medido el peor caso (128 vehículos rápidos, 1 024 obstáculos, 128 subpasos).
- El plazo cubre la simulación; la importación de mapas y los diagnósticos solo están acotados por tamaño.
- Una cola MCP llena puede acumular más de 30 minutos de trabajo; no hay límite para respuestas sin leer.
- Colisiones por encima de 300 m/s de aproximación o con pasos mayores de 1/30 s: sin probar.
- Las claves repetidas se rechazan en `simctl session`, no en mensajes MCP.
- `paramPoly3` sigue sin soporte.

# H1: apariciones, instantáneas, cortafuegos y superficie de calzada

Rama `feature/h1-first-simulator`.

## Endurecimiento (H1-1)

| Hallazgo | Corrección | Rojo observado | Commit |
|---|---|---|---|
| Altura de aparición sin límite | Apoyo bajo cada rueda, como máximo 1 m sobre el reposo (`invalid_spawn`) | `sim-physics --test spawn`: la aparición lejos de toda superficie se aceptaba | b24c8a7 |
| La instantánea listaba hasta 4 096 eventos | Mismo máximo que cualquier respuesta, con `events_total` | `sim-api --test events`: 5 eventos con un máximo de 2 | 8aaf41a |
| Ruedas dentro de una caja baja o de otro coche | La comprobación de solape llega hasta la parte baja de las ruedas | `sim-physics --test spawn`: ambas apariciones se aceptaban | 0434b85 |
| El cortafuegos miraba solo el nombre del paquete | Exige además el registro de crates.io | `architecture-tests`: sin violaciones para otro origen | 71c85d1 |

## Superficie de calzada (H1-2)

Commits 584f443 (malla), ff13083 (física), f1ec648 (API) y 0f61f07 (sonda).

| Comprobación | Tolerancia u observación | Test |
|---|---|---|
| Carriles de conducción sobre la malla, según el muestreo de `sim-map` | 0,012 m | `sim-map --test surface` (rojo: 6 de 6) |
| Colina, curva con clotoides e intersecciones, siguiendo el eje del carril | Error de altura de 0,008 a 0,017 m; desvío lateral de hasta 0,62 m (giro en intersección); sin colisiones | `sim-physics --test road` |
| Coche frenado en una pendiente del 8 % | Rapier solo: 1,04 m por minuto; compensación posterior al controlador: 0,31 m; anterior al controlador: menos de 0,01 m | `sim-physics --test road` |
| Caída de 10 a 400 m sobre la malla | No la atraviesa | `sim-physics --lib` |
| Paginación, límites y pendientes imposibles | | `sim-api --test maps_files_scenarios` |
| Misma salida por API, CLI, MCP y Godot en un mapa con pendiente | Idéntica byte a byte | `integration-tests --test equivalence` |

Los tests de `sim-api` e `integration-tests` de esta tarea se escribieron junto con el código: no se observó su rojo antes de implementar.

La causa del deslizamiento: el controlador lee las velocidades antes de aplicar la gravedad, así que el freno responde un paso tarde.

## Sonda local con Town01

Mapa real de CARLA, no incluido en el repositorio. `cargo run --release -p sim-physics --example drive_map -- <Town01.xodr>`.

- 122 carreteras, 12 intersecciones, 124 carriles de conducción.
- 134 parches, 16 379 vértices, 23 725 triángulos; ninguna intersección sin rellenar.
- Importación y validación: 15 a 24 ms. Generación de la malla: 5 a 14 ms. Creación del mundo físico: unos 15 ms.
- 38 199 puntos de carril y rodadas sobre la malla: ninguno sin superficie; diferencia de altura menor de 0,0001 m.
- 160 uniones entre carriles: salto máximo 0,0004 m.
- 124 recorridos (72 por intersecciones), 24 362 m: error de altura máximo 0,008 m, desvío lateral máximo 0,69 m, sin colisiones ni fallos.
- Town01 es plano: las pendientes solo se han probado con los mapas de `tests/fixtures`.

La primera ejecución dio 9 fallos, por un defecto del controlador de la sonda: se atascaba en el punto de unión entre dos carriles, que retrocede una fracción de milímetro. La malla y la física no se cambiaron.

## Rendimiento

| Caso | 1 vehículo | 100 vehículos |
|---|---|---|
| Suelo plano (`--example throughput`) | 130 044 ticks/s | 2 532 ticks/s |
| Town01 (`--example drive_map`) | 81 000 a 91 000 ticks/s | 1 050 a 1 220 ticks/s |

Mapa sintético de 60 km con 4 carriles (240 000 triángulos), por `simctl session`: `validate_map` 31 ms, `create_world` 225 ms, unos 79 MB de memoria residente. Un mapa de 1 000 km se rechaza con `limit_exceeded` en unos 75 ms.

## Pendiente

- Peralte, altura de bordillos, terreno y marcas viales.
- Intersecciones en pendiente con carriles solapados: sin mapa de prueba que lo mida.
- Mapas reales con elevación: ninguno probado.
- El dibujo de la malla en Godot.
- El primer paso de un mundo tiene la fase amplia de colisiones vacía (anterior a esta tarea).

## Paquetes de mapa (H1-3)

Commits 6d7e8c8 (`sim-assets`) y a4866b8 (API, CLI y MCP).

| Comprobación | Observación | Test |
|---|---|---|
| Formato, hashes, límites, rutas, enlaces, ejecutables y archivos desconocidos | Rojo con implementación vacía: 10 de 10 | `sim-assets --test package` |
| Instalación atómica y directorio de datos | Rojo con implementación vacía: 7 de 7 | `sim-assets --test store` |
| Operaciones y reglas de `--root` por API, CLI y MCP | El rojo de `sim-api` fue solo de compilación; los tests de CLI y MCP se escribieron después del código | `sim-api --test packages`, `simctl`, `integration-tests --test mcp` |
| `carsym-circuit`: vuelta completa en ambos sentidos y los 4 giros, con los 3 vehículos | Desvío lateral menor de 1 m, error de altura menor de 0,08 m, sin colisiones | `sim-api --test circuit` |
| Sonda del circuito (`--example drive_map`) | 4 377 triángulos, 0 puntos sin superficie, 18 recorridos (2 822 m), altura 0,012 m, lateral 0,49 m | |

## Godot (H1-4)

Commit 95942c6. `bash ci/godot-smoke.sh`:

- Del menú a la conducción; la malla dibujada tiene los mismos triángulos que `get_road_surface`.
- Una vuelta guiada (3 296 fotogramas) sobre la malla dibujada: error de altura 0,008 m, desvío lateral 0,35 m, cota máxima 8,00 m.
- Cámaras, teclado, mando, fallo y reinicio, vuelta al menú, instalación de un paquete y conducción en él.
- G03 sobre `carsym-circuit`: instantánea idéntica por API, CLI, MCP, peticiones de Godot y bucle de dibujo.

El puente (`driver.rs`) tuvo un rojo solo de compilación; las escenas y el test de humo se escribieron juntos, sin rojo previo.

Capturas con ventana (menú, exterior e interior), no incluidas en el repositorio. Defectos que se ven:

- El coche son cajas; las ruedas casi no se ven desde atrás.
- El interior es esquemático: sin puertas ni retrovisores, el capó es una losa roja y la cabecera ocupa buena parte de arriba.
- Sin marcas viales: los dos sentidos no se distinguen y el aparcamiento azul puede parecer agua.
- La calzada elevada flota sobre el césped, sin terraplén ni barreras.
- Las aceras terminan en corte recto en la intersección.
- Los puntos de salida se muestran por su nombre interno.

No probado: un mando físico, el diálogo de archivos con el ratón, ni que una persona conduzca.

## Distribución Linux sin conexión (H1-5)

```sh
bash ci/package-linux.sh   # dist/carsym-0.1.0-linux-x86_64.tar.gz y su .sha256
bash ci/dist-smoke.sh      # extrae el paquete y lo prueba aislado
```

Para jugar: extraer el paquete y ejecutar `./carsym.x86_64` (instrucciones en su `LEEME.txt`).

El paquete (37 MB, 95 MB extraído) lleva el juego (`carsym.x86_64`, `carsym.pck`, `libgodot_bridge.so`), `simctl`, `sim-mcp-server`, el mapa incluido como paquete, un mapa de ejemplo para instalar, `LEEME.txt`, licencias, SBOM y `SHA256SUMS`. El empaquetado falla si un binario conserva símbolos o depuración, si aparece una ruta de la máquina de compilación o un fichero inesperado, o si una crate no cumple la política de licencias.

| Comprobación | Resultado |
|---|---|
| `ci/check.sh` | `PASSED: every check ran`, incluidos el humo de Godot y G01 |
| Dos empaquetados seguidos | Mismo SHA-256 del `.tar.gz`, tras fijar `uid` y `unique_id` en `main.tscn`; no probado desde una caché de cargo vacía ni en otra máquina |
| Aislamiento | `bwrap`: sin red (solo `lo`), entorno vacío, HOME y XDG temporales, sin cargo, rustc ni godot en PATH; ocultos el HOME real, el repositorio, `/tmp` y el directorio de compilación |
| Juego `--headless` | Arranca y sale sin errores; del menú al circuito, conduce (16 m en 3 s), vuelve, instala `hill-junction`, conduce en él y se cierra con el botón Salir |
| `simctl` y MCP | `doctor` sano; la misma instantánea en `carsym-circuit` por ambos; cada uno instala el mapa de ejemplo en su directorio temporal |
| Con pantalla (X11, Radeon RX 580) | Capturas del menú y de la conducción revisadas: correctas, con los gráficos esquemáticos ya descritos |

El juego se conduce añadiendo a la copia extraída un `override.cfg` que carga `ci/dist-assets/smoke_dist.gd`, porque la plantilla oficial ignora `--script`. Ese fichero no se distribuye. El diálogo de archivos se sustituye por su señal.

### Requisitos de glibc

| Binario | glibc mínima |
|---|---|
| `carsym.x86_64` (plantilla oficial) | 2.28 |
| `libgodot_bridge.so`, `simctl`, `sim-mcp-server` | 2.35 |

El mínimo del paquete es 2.35 (Ubuntu 22.04, Debian 12). Quedan fuera las distribuciones con 2.34 o anterior.

### Límites de esta evidencia y pendiente

- Es un **entorno limpio, no una máquina limpia**: mismo núcleo y mismas bibliotecas del sistema que la compilación. G07 queda pendiente de una máquina sin herramientas de desarrollo, y no se ha probado ninguna otra distribución.
- Sin paquete para Windows (pospuesto).
- Sin firma: las sumas detectan daños, no el origen.
- Sin probar: mando físico, diálogo de archivos con el ratón, conducción por una persona, Wayland nativo.
- Como cualquier juego de Godot, un `override.cfg` junto al ejecutable cambia su configuración y puede cargar scripts.
- Licencia propia sin elegir: el paquete no se puede redistribuir todavía.

## Grabación y reproducción (H1-7, G08)

| Comprobación | Observación | Test |
|---|---|---|
| Grabar, reproducir, primera divergencia, reproducción por pasos, archivos hostiles y límites | Rojo solo de compilación (API nueva); 8 de 8 en verde | `sim-api --test replay` |
| `simctl replay run` | Rojo: subcomando desconocido | `simctl --test cli` |
| La misma partida grabada por CLI y por MCP | Archivos idénticos byte a byte; reproducción idéntica por API, CLI y MCP | `integration-tests --test replay` |
| Partida grabada en Godot, reproducida por API, CLI y MCP | Hashes e instantánea final idénticos | `ci/godot-smoke.sh` |
| Grabaciones de CLI y MCP reproducidas en Godot | Sin divergencia; instantánea idéntica | `ci/godot-smoke.sh` |
| Guardar con la tecla G y reproducir desde el menú | Rojo: sin menú de grabaciones | `ci/godot-smoke.sh` |

Todo en una misma máquina y compilación (Linux x86_64). No se afirma nada entre plataformas ni entre compilaciones. Un mando físico no se ha probado.

## Hallazgos del Critic (H1-8)

| Hallazgo | Corrección | Rojo observado | Commit |
|---|---|---|---|
| `map install` de una tubería se quedaba colgado | Solo archivos normales en todos los modos | Más de 10 s sin responder | 33ca59b |
| Coste de comprobar carriles y superficie sin acotar | Se carga al presupuesto de trabajo | Mapa con muchas secciones: 5,58 s | 222b12c |
| `validate_map` aceptaba un mapa sin carreteras | `invalid_map` | Se aceptaba | 222b12c |
| Ids como `con` o `nul` válidos | Se rechazan los nombres de dispositivo | Se aceptaban | 1f775ee |
| Temporales `.partial` sin limpiar | Se borran al instalar, pasada una hora | Seguían allí | 1f775ee |
| Listar mapas los importaba todos | El listado no importa; cada carga valida | Un mapa defectuoso se marcaba al listar | 53a55a2 |
| Sin barreras: el coche caía de la calzada elevada | Barreras y obstáculos en el paquete, como geometría del núcleo | Rojo solo de compilación | 730e4e5 |

Mapas adversos tras acotar el coste (compilación de lanzamiento): 111 ms, 120 ms y 359 ms (este último rechazado por el límite).

### H1-9: arreglos de la ronda 2

| Hallazgo | Corrección | Rojo observado | Commit |
|---|---|---|---|
| Un coche que roza una barrera con 1-6 grados pierde 14-22 m/s y gira hasta 100 grados | Las cajas unidas de una barrera ignoran los contactos sobre las caras de junta (`BoxObstacle::joined`, gancho de contactos de Rapier) | Cadena de tramos de 3 m: pérdida de 9 a 20 m/s en un tick en los 3 vehículos; una caja larga, menos de 0,15 m/s | ver `git log` |
| Un `destroy` de un actor inexistente descontaba un vivo y eludía el límite de 128 | Las órdenes se validan con ids reales; el reproductor cuenta solo órdenes aceptadas y aplica el límite; tope de vehículo-pasos | La grabación hostil se aceptaba | ver `git log` |
| `checkpoint_interval` enorme con `checkpoints: []` se aceptaba | El intervalo debe ser el de la compilación | Se aceptaba | ver `git log` |

Prueba de deslizamiento: `sim-physics --test barrier` (sedán, compacto y furgoneta; 1, 2, 4 y 6 grados; 14 y 22 m/s; sin dirección) compara la cadena con una caja larga.

## Semáforos (H2-3)

Tests: `sim-traffic --test signals` (10), `--test throughput`, `sim-api --test traffic`, y los de CLI y MCP citados en `docs/CAPABILITY_MATRIX.md`. Cubren: ciclo del plan y exclusión de fases verdes, determinismo con `state_hash` (incluye semáforos), ningún vehículo cruza una línea de parada en rojo (propiedad sobre 10 minutos, circuito y cruce sintético de 4 ramales, 3 semillas), cola en rojo y reanudación en verde, ámbar (para quien puede frenar con deceleración cómoda, pasa quien no), exclusión del cruce con verde, ausencia de bloqueo en 30 minutos (cruce y circuito) y validación de entradas.

Honestidad sobre el orden: **los tests se escribieron después de la implementación; no hubo RED previo**. En su lugar se comprobaron dos mutaciones (revertidas): (1) con `signal_stops` sin el caso rojo fallan `vehicles_queue_at_red_and_resume_on_green` y `a_signal_does_not_hold_the_junction_while_a_car_waits_at_red`, y las pruebas de propiedad siguen pasando porque la red de seguridad de `advance` (nunca entrar en rojo) las cubre; (2) quitando además esa red fallan también `nobody_crosses_a_stop_line_on_red_on_the_circuit`, `nobody_crosses_a_stop_line_on_red_at_a_crossing` y `amber_stops_those_who_can_and_lets_through_those_who_cannot`. El circuito solo tiene un cruce en T; el cruce de 4 ramales es un mapa sintético de los tests (`tests/common`).

Rendimiento (`cargo run --release -p sim-traffic --example throughput`, mediana de 5, 6 000 pasos): ver `docs/TRAFFIC_MODEL.md`.

## Tráfico IA (H2-2)

Tests de `sim-traffic` (`--test model`, `--test throughput`) y de `sim-api --test traffic`; se escribieron junto al código y se comprobó con una mutación que muerden (sin la regla de exclusión del cruce fallan `two_vehicles_are_never_in_the_same_junction_on_different_lanes` y `vehicles_of_one_lane_never_overlap_on_the_circuit`). No se ejecutaron en rojo antes de la implementación. Rendimiento y límites: `docs/TRAFFIC_MODEL.md`.

## Importador OSM del Eixample (H2-4)

Tests: `osm2xodr` (`--lib`: proyección, 3; `--test import`: 13; `--test traffic`: 6, ahora 9 con los de H2-10) y dos en `sim-traffic --test model`. Cubren: ida y vuelta y escalas de la proyección (contra longitudes de grado conocidas y haversine); recuentos del fixture 2x2 (6 vías usadas y 3 descartadas, 13 carreteras, 9 cruces, 36 conexiones), carga en `sim-map` y en `sim-assets`, un sentido con `oneway=-1`, carriles por `lanes`, movimientos recto y giro de un cruce de dos calles de un sentido, bytes idénticos con la misma entrada (`.xodr` y `.carsymmap`), recorte por caja, rechazo de XML mal formado, DTD, coordenadas y ids inválidos, límites de tamaño (bytes, nodos XML, nodos, vías, nodos por vía, extensión) y vías degeneradas sin pánico; tráfico y semáforos 20 000 pasos sobre el fixture y sobre la rejilla sintética de 4x4 manzanas, con y sin semáforos, 60 y 120 coches, sin pánico y sin coches parados de por vida.

**Honestidad sobre el orden:** los tests del importador **se escribieron después del código; no hubo RED previo** (la primera ejecución ya pasó, salvo errores de los propios tests). Mutaciones comprobadas y revertidas: sin invertir las vías `oneway=-1` falla `the_reversed_oneway_runs_against_its_node_order`; con el punto de contacto de las conexiones cambiado fallan 6 tests de `--test import`; sin el caso de giro recto (`STRAIGHT = 0`) fallan 7.

**Extracto real:** desde H2-10 existe y se prueba; ver la sección «Tráfico sobre el Eixample real (H2-10)» más abajo. En `ci/check.sh` (clona el repositorio, sin `data/raw/`) `real_eixample_extract_runs_if_present` imprime `SKIPPED: ... absent` y pasa sin comprobar nada; solo comprueba algo en una copia de trabajo que tenga `data/raw/eixample.osm`.

**Hallazgos en `sim-traffic` (con RED observado):** la rejilla sintética mostró coches parados cientos de segundos (con 120 coches y sin semáforos, 314 s de 333). Causas y correcciones en `crates/sim-traffic/src/traffic.rs`: (1) un vehículo en cola detrás de otro con destino distinto reservaba el cruce y la cabeza no podía reservarlo nunca; (2) un flujo hacia una conexión dejaba sin turno a las otras; (3) ganaba el que paraba más cerca de la línea. Tests: `a_follower_cannot_hold_the_junction_against_the_head_of_its_queue` (rojo observado: el vehículo 2 se quedaba parado 120 s; verde con la corrección) y `a_waiting_vehicle_is_not_starved_by_a_stream_for_another_connection` (rojo observado quitando la regla del pelotón: 0 vehículos en cola cuando el rival entra). La prioridad por antigüedad no tiene test propio: se comprobó midiendo la mayor parada con la rejilla (de 277 s a 49 s con 60 coches, 1 000 s simulados en lanzamiento) y la cubre `--test traffic` de `osm2xodr`.

## Tráfico sobre el Eixample real (H2-10)

**Qué falló.** `real_eixample_extract_runs_if_present` sobre el extracto real (Geofabrik 2026-12-10, caja de unas 4x4 manzanas, 68 vías, 42 cruces): parada máxima 319,9 s (la prueba entera), velocidad media 1,00 m/s, 135 salidas. La rejilla sintética pasaba.

**Diagnóstico (instrumentado, no supuesto).** Con un volcado temporal del estado de `Traffic` (reservas de cruce, coche por coche) al final de la prueba y en el primer coche con más de 150 s parado: (1) 13 coches con un cruce reservado y parados con el centro a 1,2-2,2 m del inicio de carriles de 2,8 a 6,2 m, esperando el cruce siguiente: carriles más cortos que un coche, que no liberan el cruce de atrás, en anillo; (2) el coche 52, siempre el primero de su carril durante más de 300 s, mientras el cruce atendía a otros en cada verde: el desempate se reiniciaba con cada rojo y ordenaba por distancia a la línea; (3) cruces de dos arterias de seis carriles con conexiones de 31 m y diez carriles compitiendo, atendidas de una en una. No es topología importada rota: el grafo de carriles tiene 24 carriles en su mayor componente (6 %), pero casi todo es tráfico de paso y no causa paradas (`docs/OSM_IMPORT.md`).

**Correcciones** (`crates/sim-traffic`), la parada máxima y la velocidad media del test real (150 coches, semáforos, extracto sin recortar) tras cada una: original 319,9 s / 1,00 m/s; liberar el cruce en carriles cortos, 314,3 s / 1,76; contar la espera a través del rojo, 199,0 s / 1,82; conexiones que no chocan a la vez, 99,8 s / 3,50. Con la caja del paquete (lo que ejecuta el test ahora): 89,4 s / 3,51 m/s, 588 salidas. Los umbrales del test no cambian (150 s y 2,0 m/s).

**Tests nuevos, con la mutación comprobada** (cada uno falla al revertir su corrección):

| Test | Qué comprueba | Mutación (observada) |
|---|---|---|
| `osm2xodr --test traffic junctions_closer_than_a_vehicle_is_long_do_not_lock` | un bloque de cruces a 18 m en una trama de calles de doble sentido, 40 coches, sin semáforos, parada menor de 60 s | sin `clear_distance`: parada de 314 s con velocidad media 1,4 m/s (con la corrección, 22 s y 9,1 m/s) |
| `sim-traffic --test signals the_vehicle_that_waited_longer_goes_first_after_a_red` | dos coches esperando un rojo en conexiones que chocan: entra primero el que llegó antes aunque pare más lejos | sin contar la espera a través del rojo: "vehicle 2 went first although 1 had been waiting longer" |
| `sim-traffic --test model movements_that_do_not_cross_share_the_junction_and_crossing_ones_never_do` | los dos sentidos de una recta están dentro a la vez, perpendiculares nunca, y con 40 coches durante 600 s nunca coinciden los dos ejes | con "un cruce sirve una conexión" (`admits` solo la misma): "west and east did not share it"; con todo permitido: "crossing movements are inside together: [9, 12]" |
| `sim-traffic --test model two_vehicles_inside_a_junction_never_touch` | en el circuito, dos coches dentro de un cruce nunca a menos de 2 m (sustituye a `two_vehicles_are_never_in_the_same_junction_on_different_lanes`, que ya no es una propiedad del modelo) | n/a |
| `sim-traffic --test signals green_does_not_bypass_the_junction_exclusion` (adaptado) | con semáforos, los ejes que se cruzan nunca están dentro a la vez | n/a |
| `osm2xodr --test traffic a_two_way_lattice_is_one_connected_core`, `sim-map --test topology connectivity_finds_the_lanes_traffic_can_keep_driving_on` | conectividad del grafo de carriles (nueva `LaneGraph::connectivity`) | sin mutación |

**Resúmenes digeridos (`sim-traffic --test equivalence`).** Cambian, y se volvieron a registrar, **solo** los de «circuito + semáforos» y «cruces + demanda + semáforos» (8 de 12). El de rectas con reposición, sin cruces, conserva el valor original. No se pudo evitar: ya la sola regla de espera por el rojo mueve el estado de los semáforos, y las conexiones concurrentes cambian qué coche cruza cuándo; además el estado del cruce se resume ahora como lista de conexiones activas. El resto de tests de `sim-traffic` pasan sin tocar, salvo los dos adaptados de la tabla (el del circuito y el de semáforos con exclusión), cuya propiedad antigua, «un solo carril de conexión dentro del cruce», ya no es del modelo.

**No cubierto / honestidad.** (1) No hubo RED previo de verdad para los fixtures: se diagnosticó con el extracto real y los tests se escribieron después, y se comprobó que fallan al revertir. (2) El test del extracto real no corre en `ci/check.sh` (sin `data/raw/`); se ejecutó a mano: `cargo test --release -p osm2xodr --test traffic real_eixample -- --nocapture` (sin `SKIPPED`). (3) El interbloqueo físico en anillo de calles de un sentido con manzanas de menos de dos coches a alta densidad (fixture de bloques de 24 m, 40 coches: unos 270 s) **sigue sin resolverse y no tiene test**. (4) No se ha visto en Godot. (5) La concurrencia de conexiones se decide por distancia entre líneas centrales de 2,4 m, no por el cuerpo; no se midió contra datos reales.

## Godot: tráfico y semáforos (H2-7)

**Qué se ha verificado (automático).**

- `godot-bridge --lib` (5 tests nuevos en `driver.rs`): lo que llega a Godot es lo que da el núcleo (ids, posición `[x, z, -y]`, rumbo, velocidad, largo) sobre 40 coches y 300 fotogramas; los semáforos se colocan en las líneas de parada que da el núcleo y su color por fotograma coincide con `get_signals` durante 33 s con al menos dos colores distintos; un mundo con grabación devuelve el error del núcleo y sigue funcionando; el límite de 2 048 (antes 256) y que un mundo nuevo no tiene tráfico; misma semilla, mismo tráfico.
- `sim-api --test traffic`: `stop_line` presente, finito y distinto por semáforo.
- `ci/godot-smoke.sh` (Godot sin ventana, ahora con `_check_traffic`, `_check_traffic_refused_in_replay` y `_check_traffic_on_the_grid`): `T`, `]`, `[`, `R`, `G`, Esc y un mapa nuevo; los coches y las lámparas dibujados coinciden uno a uno con `get_traffic` (posición, rumbo, color); cifras del HUD (`modo synthetic`, leyenda sintética); en una reproducción el núcleo rechaza el tráfico y el HUD lo dice; sobre la rejilla sintética, 100 y 200 coches y 110 semáforos que cambian de color. G01 (`ci/g01-delete-godot.sh`) sigue pasando.
- `osm2xodr --synthetic-grid` y `ci/make-synthetic-grid.sh` (valida el paquete: `valid`, `MIT`, id).
- `docs/CAPABILITY_MATRIX.md` regenerada: `enable_traffic`, `get_traffic` y `enable_signals` pasan a "juego"; `get_signals` sigue en NO porque el juego lee las señales de `get_traffic`.

**Orden de los tests:** se escribieron junto al código, **sin RED previo**. El smoke de Godot encontró tres errores de la propia prueba (no del juego): el renderizador vacío de `--headless` no guarda el contenido de un `MultiMesh`, así que no se puede leer lo dibujado de vuelta (se compara con lo enviado al `MultiMesh`, no con lo que haría la GPU); una pulsación repetida en el mismo fotograma no cuenta como nueva (`await process_frame` entre teclas); y al recién activar el tráfico los coches están parados.

**Rendimiento:** ver `docs/TRAFFIC_MODEL.md` (200 coches y 110 semáforos: 0,47 ms por fotograma en release y 1,35 ms en depuración, sin GPU).

**Lo que NO se ha podido verificar: nada de lo visual.** No hay capturas de pantalla ni nadie ha visto el resultado: no se sabe si los coches se ven bien, si la escala es la adecuada, si las lámparas se distinguen desde la cámara de persecución, si los coches parecen deslizarse (se dibuja el último tick sin interpolar) ni cuál es la tasa de fotogramas con ventana y GPU. Lista de comprobación manual para quien lo pruebe (`cargo build`, `ci/build-godot-bridge.sh debug linux`, abrir `apps/godot-project` con Godot 4.7):

1. Circuito, "Conducir", `T`: aparece el HUD "Tráfico: 40 coches ... Semáforos: 3, modo synthetic" y la leyenda de planes sintéticos. El coche del jugador vuelve a la salida.
2. En el cruce en T (hay 3 semáforos, uno por rama de entrada): al acercarse, un poste a la derecha del carril con la lámpara roja arriba y la verde abajo; una barra blanca en la línea de parada. Los coches deben parar antes de la barra con rojo, arrancar en verde y no entrar a la vez desde ramas con verde y rojo contrarios.
3. Los colores de las lámparas cambian solos (verde 20 s, ámbar 3 s, todo-rojo 2 s por fase) y los contadores del HUD cuadran con lo que se ve.
4. Los coches miran hacia donde avanzan (morro con cabina, no marcha atrás) y siguen los carriles, también en las curvas.
5. `]` y `[` cambian 10 coches; con demasiados, el HUD muestra el límite del núcleo y no pasa nada más.
6. `R` conserva el tráfico y reinicia; `G` con tráfico muestra "No se pudo guardar la grabación: the world is not recorded"; `T` otra vez lo quita y `G` vuelve a guardar; Esc y volver a conducir no deja coches.
7. Menú, "Instalar mapa desde archivo…", `synthetic-grid.carsymmap` (`ci/make-synthetic-grid.sh`), "Conducir", `T`, `]` hasta unos 200: unos 110 semáforos; ¿se ve fluido? ¿cuántos fotogramas por segundo da `Engine`/el monitor de Godot con GPU?
8. Grabación: conducir, `G`, Esc, reproducir; `T` en la reproducción muestra la negativa del núcleo y no rompe nada.
9. El jugador atraviesa los coches (límite conocido, no es un fallo nuevo).

**Pendiente:** sustitución visible de coches que desaparecen (H2-6 no la resolvió), interpolación entre ticks, reunir los fotogramas por segundo reales con ventana.

## Escala del tráfico (H2-6)

Tests: `sim-traffic --test equivalence` (1) y `sim-api --test traffic_cap` (4); ajustados `sim-api --test traffic` y `godot-bridge --lib` por el nuevo tope de 2 048.

- `equivalence`: el estado del tráfico (hash cada 500 pasos y todos los vehículos bit a bit al final) a lo largo de 3 000 pasos con cuatro semillas y tres escenarios (circuito con semáforos; ocho cruces con demanda a 600x, semáforos; ocho rectas de 300 m con reposición continua y un actor externo). Los 12 valores se registraron con la implementación **anterior** al índice por carril y no cambiaron: ningún golden se tocó. Mutación comprobada: quitar la línea que añade un coche recién colocado al índice rompe el test.
- `traffic_cap`: el tope por defecto es 2 048 y cabe en el núcleo; 2 048 coches se aceptan, avanzan y se leen, y 2 049 dan `limit_exceeded` sin dejar tráfico; un `Limits` propio (10) manda; un `Limits` por encima de lo que admite el núcleo se rechaza con `limit_exceeded`, no con un pánico. Mutación comprobada: cambiar `>` por `>=` en la comprobación del tope hace fallar dos de los cuatro.
- Smoke de Godot: ahora 100, 200, 1 000 y 1 500 coches en la rejilla (antes 100 y 200); con 1 000 o más el núcleo repone menos de lo pedido, así que se admite hasta un 10 % menos y se compara con `get_traffic`.
- Tiempos: solo en `cargo run --release -p sim-api --example traffic_physics -- scale|breakdown` y `ci/godot-smoke.sh` (que imprime y no afirma). **No se añadió ninguna prueba con reloj** al conjunto normal. Cifras y límites: `docs/TRAFFIC_MODEL.md`, «Escala (H2-6)».
- Tests escritos después del código (sin RED previo), salvo que `equivalence` se escribió y fijó **antes** de la optimización a propósito.
- Sin verificar: fluidez visual en GPU, más de 1 500 coches en Godot, otra máquina, P2P.

## Choques con el tráfico (H2-9)

Tests: `sim-physics --test props` (8), `sim-traffic --test bodies` (11), `sim-api --test traffic_collisions` (6), uno en `apps/cli/tests/cli.rs` y otro en `tests/integration/tests/mcp.rs` (mismo choque por CLI y MCP). Cubren: un cuerpo cinemático sigue sus objetivos con exactitud, se retira lo no listado, validación y topes (`MAX_PROPS` 256, extensiones, masa, NaN, id repetido, no crear libre, no cambiar tamaño, sin cambiar nada al rechazar), el impulso de un choque contra un cuerpo cinemático y que no genera eventos del mundo, que un cuerpo liberado conserva su velocidad y se para solo, que las ruedas no ruedan sobre cuerpos, determinismo con cuerpos; en tráfico, propiedad de proximidad con histéresis (12 semillas, paseo aleatorio del vehículo gestionado: dentro de `near` siempre hay cuerpo, fuera de `far` nunca, entre ambos no cambia, y sin cuerpo previo no se obtiene más allá de `near`), tope de cuerpos (los más cercanos), validación de radios, tiempo, umbral, tope e historial, siniestro que bloquea y desaparece y se sustituye, seguidores que frenan detrás sin tocarlo y reanudan, la reserva del cruce que se libera al golpear al que la tiene (el otro cruza con el siniestro aún en pie), historial acotado, determinismo con golpes, 30 minutos con un siniestro cada 25 s en un cruce sin bloqueo; en la API, el golpe de un jugador (semilla 1, un coche, a pleno gas desde atrás) con su evento y que el coche pasa a siniestro, que pasado `wreck_seconds` desaparece y se sustituye, cuerpos según proximidad con los radios configurados, validación de parámetros, determinismo con choques (mismo hash y mismos eventos) y 10 minutos en el circuito con 100 coches y un jugador que choca (11 golpes) sin que el tráfico se pare y sin siniestros ni cuerpos al final.

**Honestidad sobre el orden:** no hubo RED previo de verdad: los tipos y operaciones no existían, y los tests se escribieron junto al código. Lo que sí se observó en rojo en la primera ejecución: (1) en `sim-physics --test props`, 3 tests fallaron por un error real del código, no de los tests: la marca del suelo (`u128::MAX`) tiene todos los bits a 1 y se tomaba por un cuerpo de tráfico, de modo que las ruedas no veían el suelo y el suelo contaba como contacto con un cuerpo; (2) tres tests de `sim-traffic --test bodies` fallaron por errores de los propios tests (el gestionado no acompañaba al coche y el seguidor no tenía tiempo de llegar), corregidos.

**Mutaciones comprobadas (revertidas):** (a) sin liberar la reserva del cruce al golpear, falla `a_wreck_in_a_junction_releases_the_reservation` (la primera versión de ese test **no mordía** y se endureció: ahora el siniestro dura 120 s y el otro coche debe cruzar en 30 s); (b) sin el líder-siniestro (`wreck_leader`), falla `followers_stop_behind_a_wreck_and_go_on_when_it_is_gone`; (c) tomando cuerpos hasta `far` en lugar de `near`, falla `bodies_follow_proximity_with_hysteresis` (la primera versión no mordía; se añadió la comprobación de «sin cuerpo previo, no más allá de `near`»); (d) olvidando `apply_bodies`, fallan los dos tests de golpe de `traffic_collisions`; (e) sin colocar los cuerpos antes del paso, fallan esos dos y `bodies_follow_the_proximity_of_managed_vehicles`; (f) con la histéresis a `near` en lugar de `far` para conservar el cuerpo, falla `bodies_follow_proximity_with_hysteresis`.

**No cubierto:** la visualización en Godot (no cambió; el smoke de Godot se ejecuta en `ci/check.sh`, y nadie ha visto a un jugador chocar con tráfico en pantalla), choques con más de un vehículo gestionado a la vez en la API (solo en la medida de rendimiento, que no choca), curvas cerradas y cruces con siniestros contra física real (en el cruce solo hay prueba con contactos sintéticos, y en el circuito, con un cruce en T, 11 golpes reales). Rendimiento: ver `docs/TRAFFIC_MODEL.md`.

## Demanda por hora del día (H2-5)

Tests: `sim-traffic --test demand` (15: la curva, el reloj, el controlador y los pesos por carretera), `sim-api --test traffic_demand` (9: valores por defecto, hora de inicio, reloj con vuelta de medianoche, perfil en línea y por fichero, peticiones inválidas, mundo grabado, determinismo), uno en `apps/cli/tests/cli.rs`, uno en `tests/integration/tests/mcp.rs` (con el esquema de salida) y la comprobación del puente en `crates/godot-bridge` (la hora y el origen del perfil llegan como los da el núcleo). El smoke de Godot comprueba que el HUD dice la hora, el porcentaje de demanda y `perfil: estimate`. Cubren: forma de la curva (picos a las 8 h y a las 18 h, valle de madrugada, subida y bajada monótonas, cierre en medianoche), validación (24 valores, rango, `attribution` obligatoria si el origen no es `estimate`), el número de coches siguiendo el objetivo a lo largo de un día acelerado, que se añaden o retiran como mucho uno por paso, que nada aparece ni desaparece a menos de 80 m de un vehículo gestionado, que no se retira ningún coche que esté en un cruce, que un siniestro dura su tiempo aunque la demanda caiga a cero, y mismo resultado con la misma semilla.

**Honestidad sobre el orden:** los tests se escribieron **después** del código y pasaron a la primera: no hubo RED observado. Para compensarlo se hicieron mutaciones.

**Mutaciones comprobadas (revertidas):** (a) quitar el filtro de distancia a vehículos gestionados al retirar: falla `nothing_appears_or_disappears_near_a_managed_vehicle`; (b) quitar el filtro de cruce y de reserva al retirar: la primera versión del test **no mordía** (con 12 coches y una sola semilla casi nunca había uno cruzando); se endureció (6 semillas, 14 coches, 180 s a 3 600x) y ahora falla con `removed from junction`; (c) cambiar el cierre de la curva en medianoche (`(i + 1) % 24` por `min(23)`): falla `the_curve_wraps_at_24_hours_and_is_continuous_across_midnight`.

(d) limitar a un coche por pulso de 0,25 s también la reposición en finales de carretera: falla `vehicles_that_leave_at_a_dead_end_are_replaced_as_fast_as_in_plain_traffic` (la primera versión del controlador lo hacía y el smoke de Godot sobre la rejilla lo detectó: 94 coches de 100 y 186 de 200; esa prueba se añadió después).

**No cubierto:** no hay mutación del filtro «sin reserva» (`held`) al retirar, que el test de cruce no distingue de estar dentro; los siniestros no pueden retirarse por demanda por construcción (no son agentes), así que ese test solo vigila una regresión que cambie eso; no hay datos reales con los que contrastar la curva (por eso es una estimación etiquetada); nadie ha visto en una pantalla la línea de hora del HUD.

**Rendimiento** (release, misma máquina, mediana de cinco ejecuciones de 6 000 pasos, línea base = `4b0b7a0` antes de H2-5 con la misma orden): `throughput` con 200 coches en 8 rectas, 136 308 ticks/s antes y 142 679 después (otra ejecución posterior, con la máquina más cargada: 121 000 a 123 000); circuito con 100 coches, 151 314 y 155 684; 200 coches con 8 cruces y semáforos, 70 563 y 71 337. Con la demanda activa (día a 600x desde las 8 h, tope 200): 158 000 a 163 000 ticks/s, más que sin ella porque hay menos coches de media. `traffic_physics` (JSON, 200 coches, 0 gestionados): 28 405 antes y 26 876 después (con demanda activa por defecto; dentro del ruido entre ejecuciones, ~5 %). Sin diferencia material.

## Mapa Town05 de CARLA (H3-3, H3-4)

**Límites.** `max_map_bytes` 16 MiB y `max_package_bytes` 32 MiB (antes 4 y 8) en `sim-assets` y `sim-api`; tests nuevos `sim-assets --test package the_default_limits_are_the_documented_ones` y `a_map_exactly_at_the_size_limit_is_accepted_and_one_byte_more_is_refused` (un mapa de 16 MiB exactos se acepta y se relee; uno de 16 MiB + 1 byte da `limit_exceeded`). `schema_version` no cambia (razonamiento en `docs/MAP_FORMAT.md`).

**Conversor** (`carla2carsymmap`, 10 tests): el minificador es determinista e idempotente, escapa el texto y no toca ids ni nombres; el redondeo a 10 cifras significativas da un grafo de carriles equivalente (carreteras, cruces, carriles y enlaces idénticos, longitud total a menos de 1 cm, extensión a menos de 1 mm, malla a menos del 0,1 %), tanto en el fixture como en `Town05` real, donde además se comprueba que 6 cifras **no** lo son; el paquete es válido, con atribución de CARLA, reproducible, y sus puntos de aparición están en carriles largos y con sucesor de carreteras normales. Hallazgo: redondear a 4 decimales (la propuesta inicial) no importa (carretera 19 discontinua), 5 tampoco (escalón de elevación en la 37) y 6 cambia la malla un 5 %; por eso son cifras significativas (`docs/CARLA_IMPORT.md`).

**Tráfico** (`apps/carla2carsymmap/tests/traffic.rs`, release): 100 coches 41,9 s de mayor parada y 5,34 m/s; 200 coches 81,0 s y 4,48 m/s, 0 salidas, sin `SKIPPED`. Con `simctl session` (semilla 7, 19 980 pasos, muestreo a 1 Hz): 5,37 y 4,30 m/s, 36 y 82 s, unos 36 700 y 19 700 pasos por segundo. Cifras y límites: `docs/TRAFFIC_MODEL.md`.

**Refactor de tests sin cambio de comportamiento.** La ejecución de tráfico y sus criterios (`run`, `check`) pasaron de `osm2xodr/tests/traffic.rs` a `osm2xodr/tests/common/traffic_run.rs`, que incluyen ambos conversores; los 8 tests de `osm2xodr --test traffic` siguen pasando. `osm2xodr::pack::pack_with_spawns` se extrajo de `pack` para que ambos conversores escriban el paquete con el mismo código.

**No cubierto / honestidad.** (1) Los tests con `Town05` real no corren en `ci/check.sh` (clona el repositorio, sin `data/raw/`): imprimen `SKIPPED: ... absent` y pasan; se ejecutaron a mano (`cargo test --release -p carla2carsymmap -- --nocapture`, sin `SKIPPED`). (2) El conversor no tiene RED previo para el redondeo: se descubrió al probarlo sobre el mapa real. (3) La copia de `Town05` no está verificada idéntica a la de CARLA 0.9.15. (4) El propietario no ha visto el mapa en Godot.


## Señales y objetos de CARLA (H3-8)

**Tests nuevos.** `sim-map --test objects` (10: lectura con ids generados, ninguna cadena de autoría en el resultado, clasificación de objetos, orden independiente del documento, entrada mal formada con error tipado, ids duplicados y controles colgantes, límites exactos y superados, XML hostil, validación contra las carreteras); `sim-assets --test objects` (5: ida y vuelta byte a byte y reproducible, un paquete sin objetos idéntico al anterior, entrada y manifiesto deben coincidir, hash alterado, límites de bytes y de cantidad); `carla2carsymmap` (convert: 4 nuevos, minify: 1, traffic: 1); `sim-traffic --test map_signals` (6: carriles y orden de fases de los controladores, las fases no coinciden en verde, una referencia mete una carretera en la fase de su señal, señal sobre carretera de acceso según hacia dónde mira, sin controladores o con el interruptor apagado el plan es el sintético de siempre, determinismo); `sim-api --test packages` (1: `summary.objects`).

**Town05 real** (sin `SKIPPED`): 59 señales, 211 referencias, 53 controladores y 138 objetos; paquete 1.1.0 de 2 010 112 bytes con `map.objects.json` de 108 708 bytes, idéntico byte a byte en dos ejecuciones; ninguna de las cadenas `Sign_Stop`, `Signal_3Light`, `SimpleCrosswalk`, `Stencil`, `RoadRunner`, `userData`, `vectorLane` aparece en el paquete. Tráfico (semilla 7, 20 000 pasos): 150 cabezas en 21 cruces; con el mapa, 111 vienen del mapa (15 cruces) y 39 son sintéticas, hasta 4 fases. 100 coches: 41,9 s de mayor parada y 5,34 m/s con plan sintético; 73,3 s y 4,18 m/s con el del mapa. 200 coches: 81,0 s y 4,48 m/s; 73,7 s y 3,92 m/s. Los semáforos sintéticos de los demás mapas no cambian (los tests de `sim-traffic` y de `osm2xodr` pasan igual, incluido el de equivalencia).

**No cubierto / honestidad.** (1) Un lector anterior a este cambio rechaza un paquete con `map.objects.json`; no puede ignorarlo (`docs/MAP_FORMAT.md`). (2) Los tests con `Town05` real no corren en un clon limpio (`SKIPPED`). (3) Las duraciones de las fases siguen siendo supuestos; `turnRelation` se guarda pero el tráfico no lo usa. (4) `docs/TRAFFIC_MODEL.md` aún dice que `sim-map` no lee señales (fuera del alcance de esta tarea). (5) El puente de Godot sigue etiquetando todo `synthetic`. (6) No se midió el rendimiento en release de las 200 unidades con señales del mapa; el trabajo por paso es el mismo (consultas por carril).

## Manifiesto de activos (H3)

`ci/check-assets-manifest.sh --self-test` (en `ci/check.sh`): comprobación sobre el árbol real (9 registros: `carsym-circuit` y `hill-junction` con 3 ficheros cada uno, `town05-package`, `eixample-package`, `carla-vehicles`) y 23 tests de `tests/assets-manifest/` sobre repositorios desechables en `$TMPDIR` (nunca en `assets/`). Cubren cada modo de fallo: fichero sin registro, hash erróneo o fichero cambiado, `restricted` o `pending_verification` distribuyéndose, contenido de terceros `unknown` distribuyéndose, bandera `ships_in_distribution` distinta de lo que empaqueta `package-linux.sh` o de lo incrustado con `include_str!`, carta citada (tres formas, en un registro y en una exclusión), marca en un campo legible (y no en `source`), campos desconocidos o ausentes, valores fuera de enum, claves repetidas, orden y forma canónica, y salida distinta de cero por línea de órdenes.

**Mutaciones comprobadas (revertidas, copias del comprobador en `target/tmp`):** 16 mutaciones, una por guarda (comparación del hash, activo sin registro, restringido distribuyéndose, carta, marcas, distribuido sin registro, bandera frente a paquete, registro que dice distribuirse sin estarlo, tercero desconocido distribuyéndose, detección de `include_str!`, detección de `map pack`, campos desconocidos, forma canónica, claves repetidas, orden, razón de exclusión); todas hacen fallar al menos un test. Sobre el árbol real, además: un hash alterado, `carla-vehicles` marcado `restricted` y un `assets/extra.txt` sin registro hacen fallar el comprobador, y al restaurar vuelve a pasar.

**No cubierto / honestidad.** (1) `ci/package-linux.sh` no se ejecutó (necesita Godot con plantillas de exportación): solo se añadió la llamada al comprobador, que se ejercita sin él. (2) El comprobador mira ficheros de origen, no el contenido del `.carsymmap` ya empaquetado. (3) `carla-vehicles` queda `open` por los ids de blueprint con nombres de fabricante. Límites y alcance: `docs/ASSETS_MANIFEST.md`.

## Extractor de arte, etapa 1: texturas y materiales (H3-9)

`apps/carla-art` (27 tests, 3 ficheros). **Formatos** (`tests/format.rs`, 7): el decodificador zlib lee bloques fijos, almacenados y dinámicos (el dinámico es una salida de zlib de referencia y la suma Adler-32 prueba que se decodificó exacta), respeta el límite de salida y falla con error tipado ante suma, cabecera o corte erróneos; 2 000 entradas con bytes cambiados y todos los cortes no hacen entrar en pánico; el PNG se acepta solo con firma, trozos y CRC-32 correctos hasta `IEND` (todos los cortes se rechazan); las tablas y las propiedades de un paquete construido a mano se leen (versiones 522 y 518, con el registro de importación de 36 y de 28 bytes), y 3 000 paquetes dañados, todos los cortes y recuentos enormes dan error sin pánico. **Contenido** (`tests/content.rs`, 10): nombres de parámetro a ranuras fijas; una instancia de material con textura, escalares y colores y su padre; un material maestro con valores por defecto, `TwoSided` y modo de mezcla; lectura de materiales dañados sin pánico; la fuente PNG de una textura se encuentra en bruto y en el contenedor zlib por trozos, y una fuente que no es PNG, un tamaño distinto o un límite superado dan error tipado; la lista de marcas es idéntica a `BRANDS` de `crates/sim-assets/tests/catalogue.rs` (lee ese fichero); exclusión de vehículos, marcas, logotipos y matrículas (también en camel case); el contenedor es determinista, hace ida y vuelta y rechaza nombres con ruta, datos sobrantes, cortes, sumas rotas, límites y falta de `MANIFEST.json` al final. **Tubería** (`tests/pipeline.rs`, 10): sobre tarballs sintéticos (también `.tar.gz` por el `gzip` del sistema) el cierre del mapa conserva solo los materiales y texturas del mapa (no los de otro mapa), un coche y una textura con marca quedan fuera y se cuentan, dos pasadas dan el mismo paquete byte a byte, el paquete no contiene ningún nombre original (la correspondencia solo está en el fichero local de mapeo), una palabra prohibida en un texto generado hace fallar la construcción sin dejar fichero, el presupuesto de texturas se cumple, un tar y paquetes dañados dan error o se cuentan sin abortar, y `verify` rechaza un paquete alterado. El test con datos reales (`the_real_town05_package_verifies_when_present`) verifica `data/raw/carla-content/art/town05.carsymart` y su SHA-256 de origen, y escribe `SKIPPED: ... is absent` si no existe (en `ci/check.sh`, que clona el repositorio, se salta).

**Con los datos reales** (una pasada por el tarball de 21,6 GB, 36,5 min con dos extracciones a la vez en el mismo disco, 814 s de CPU): 44 711 entradas, 40 036 paquetes leídos, 0 sin poder leer; 2 833 paquetes excluidos por la lista (2 545 de vehículos); cierre de Town05 de 1 640 mallas y 163 materiales, de los que salen **160 materiales y 303 texturas** (420 730 119 bytes de PNG, 421 128 704 bytes en total). Dos extracciones completas dan el mismo fichero (SHA-256 `586c226c...a429e89`, `cmp` idéntico, y el mapeo también). Los 303 PNG se abren con Pillow y sus dimensiones son las del JSON; solo contienen los trozos `IHDR`, `IDAT` e `IEND` (ni texto ni rutas); ni `materials.json`, ni el manifiesto ni `LICENSES` contienen `Town05` ni rutas `Static/`. `carla-art verify` da `ok: 305 files, 303 textures, 160 materials`.

**No cubierto / honestidad.** (1) Las texturas no se redimensionan ni se recodifican (el paquete pesa 421 MB); (2) la lista de exclusión es de nombres, no de píxeles: un logotipo con nombre inocente no se detecta, y por eso el paquete sigue `pending_verification`; (3) la salida de 138 texturas cuya fuente no es PNG (alturas de 16 bits, por ejemplo) se omite; (4) los materiales se describen por sus parámetros, no por su grafo, y solo 3 llevan rugosidad y 1 metalicidad porque casi todos usan el mapa ORM empaquetado; (5) no se hizo mutación sistemática de los lectores; (6) nada se ha visto en Godot (la etapa 1 no tiene presentación).

## Extractor de arte, etapa 2 (spike): geometría de mallas estáticas (H3-9)

`apps/carla-art/src/mesh.rs` (lector propio del modelo fuente de una `StaticMesh` sin cocinar; `carla-art probe-mesh`). **Pruebas**: 13 unitarias (`src/mesh.rs`) y 4 de integración (`tests/mesh.rs`) sobre una malla hecha a mano (un tetraedro, nunca bytes de CARLA): lee posiciones, UV, normales, triángulos, grupos y nombres de ranura; las estadísticas dan el volumen y el área exactos del tetraedro y volumen positivo tras la conversión de ejes (Y negada, centímetros a metros); las ranuras libres de un contenedor (al final y en medio) se cierran y una referencia a una ranura libre, un bit fuera de rango, un índice fuera de rango, una posición no finita, un recuento enorme o negativo y todos los cortes dan error tipado; cada byte cambiado (tres valores) y 4 000 paquetes dañados no hacen entrar en pánico; un paquete con dos modelos fuente, sin fuente, sin malla o con más de 16 modelos se lee o da su error.

**Con datos reales** (5 mallas no excluidas del tarball, solo en `data/raw/` y `target/tmp`): las cinco se recuperan con índices válidos, sin NaN, sin vértices sin usar y cajas en metros plausibles (papelera 0,64 x 0,57 x 0,85; casa adosada 9,87 x 8,95 x 7,39); detalle en `docs/CARLA_IMPORT.md`. **No cubierto**: solo cinco muestras, ningún polígono de más de tres lados, un solo modelo fuente por muestra, sin comparación con un lector independiente, sin render en Blender o Godot (solo vistas dibujadas con matplotlib), y las mallas no se añadían aún al formato `.carsymart` (ver la sección siguiente).

## Extractor de arte, etapa 2: mallas en el paquete (H3-9)

`apps/carla-art` (formato `.carsymart` versión 2; `src/meshpack.rs`, `verify`, `export-mesh`). **Pruebas** (64 en el crate, todas con mallas hechas a mano, nunca bytes de CARLA): el blob `CSM1` hace ida y vuelta en el marco del proyecto (metros, Z arriba, caras antihorarias; el volumen con signo sigue siendo positivo), los vértices de esquina idénticos se funden, la codificación es determinista, todos los cortes y 3 valores por byte dan error tipado sin pánico, y la puerta de cordura nombra cada fallo (índice fuera de rango, ranura fuera de rango, no finito, caja que no cuadra, caja demasiado grande, vacío); un polígono guardado solo con su contorno (sin contenedor de triángulos) se triangula y mira hacia arriba, un polígono cóncavo en L se cubre con área exacta, y los arrays de atributos indexados por id con huecos se leen igual que los compactos; la tubería sobre tarballs sintéticos empaqueta las mallas del cierre del mapa con su tabla de ranuras hacia los ids de material (una ranura sin material da `null`), no lee las mallas de otro mapa ni de vehículos, cuenta por motivo las que no se pueden leer (sin fuente, fuente cortada, tipo de atributo desconocido) y los polígonos de más de tres lados, falla con error tipado si un nivel llega después de la malla que coloca (y `--all-meshes` lo resuelve), descarta al escribir una malla que no pasa la puerta, y `verify` resume todas las mallas defectuosas por motivo, rechaza un paquete de versión 1 con un error claro, un manifiesto con totales falsos y un byte cambiado en un blob; dos extracciones del mismo tarball sintético dan el mismo paquete byte a byte. El test con datos reales (`the_real_town05_package_verifies_when_present`) imprime `SKIPPED` si falta el paquete o si es de la versión 1.

**Con los datos reales** (una pasada, 27,7 min, dos extracciones a la vez): 1 640 de 1 640 mallas del cierre de Town05 empaquetadas, 0 omitidas, 23 más excluidas por la lista de exclusión; 426 088 vértices, 385 705 triángulos, 13 483 958 bytes de mallas, 2 040 ranuras (221 sin material extraído); paquete de 436 812 288 bytes, SHA-256 `5f3d1342...1f1f2`, idéntico byte a byte en las dos extracciones; `carla-art verify` correcto, 0 mallas rechazadas. El 99,993 % de los triángulos tiene la normal geométrica de acuerdo con la normal guardada (valida marco y orden de los vértices). Tres mallas leídas de vuelta del paquete y dibujadas con matplotlib (un bloque de 8,4 x 8,6 x 17,4 m, una torre de 18 x 18 x 41 m y un tramo de calzada curvo de 127 x 156 m) son reconocibles. **Lo que encontró la primera pasada real**: solo 627 de 1 640 mallas se leían; dos diseños que las cinco muestras del spike no tenían (polígonos con contorno y sin contenedor de triángulos; atributos indexados por id) se corrigieron con fixtures. **No cubierto**: las colocaciones de las mallas (nota de diseño en `docs/ART_PACKAGE.md`), UV1/UV2, niveles de detalle distintos del 0, texturas sin redimensionar, ningún render en Blender o Godot, y los vehículos (H3-10).

## Extractor de arte, etapa 3: colocaciones de las mallas (H3-11)

`apps/carla-art` (formato `.carsymart` versión 3; `src/xform.rs`, `level.rs`, `blueprint.rs`, `placement.rs`, `verify`). **Pruebas** (9 nuevas en `tests/placements.rs`, todas con niveles y Blueprints hechos a mano, nunca bytes de CARLA): una malla asimétrica cae donde dice la rotación del editor (guiñada de 90 grados, espejo con escala negativa, cadena de `AttachParent`, componente instanciado con matrices por instancia, poste de un Blueprint con plantilla heredada del padre y material sobrescrito); cada componente que no se puede colocar se cuenta por motivo; dos extracciones dan el mismo paquete byte a byte; los diseños de instancias inusuales (tamaño de elemento, cuenta enorme, bulk cortado, matriz no afín) son omisiones tipadas; un nivel o Blueprint dañado en cualquier corte o con un byte cambiado no produce pánico; `verify` rechaza colocaciones malas por motivo y los paquetes de versión 1 y 2 con un error claro; las matemáticas (rotación fila-vector, escala no uniforme bajo rotación, espejo, cizalla) siguen las convenciones del editor; un Blueprint que llega después de la malla que usa se resuelve con la segunda lectura del tarball y da las mismas colocaciones y mallas; y el test con datos reales (`the_real_town05_package_has_placements_when_present`) imprime `SKIPPED` si falta el paquete o es de versión anterior.

**Con los datos reales** (dos extracciones a la vez, 46,7 min cada una, SHA-256 `bb264e5d...de49` idéntico, paquete de 694 613 504 bytes; `carla-art verify` correcto): 12 380 colocaciones (5 002 de Blueprints, 2 101 de actores de malla estática, 5 277 de follaje), 1 630 mallas distintas, 44 descartadas por malla excluida; sin colocar: `engine_mesh` 66, `no_mesh` 64, `instanced_without_instances` 24, `blueprint_denied` 8, `scale_out_of_range` 1 (la cúpula del cielo). Frente al `.xodr` de Town05: mediana de 14,1 m al eje de calle más cercano, 60,4 % a menos de 20 m; de las 872 mallas de la carpeta de edificios, el 87,8 % está a menos de 30 m de una calle y solo el 0,3 % encima de una. El dibujo cenital y un render ensamblado de 330 m (`target/tmp/an/`) muestran farolas y muros siguiendo las calzadas y los edificios en sus manzanas. **Lo que encontró la primera pasada real**: 21 mallas se vieron antes del Blueprint que las coloca (ahora una segunda lectura del tarball), la cúpula del cielo rechazada por la puerta de cordura (ahora omisión tipada) y los niveles duplicados `Town05`/`Town05_Opt` (ahora `--levels`). **No cubierto**: componentes añadidos por script de construcción y splines sin datos, el terreno (Landscape), los ajustes de follaje, ningún render en Godot.

## Godot: arte de Town05 (H3-12)

Visor opcional del paquete `.carsymart` (`apps/godot-project/art_loader.gd`, lector en `crates/godot-bridge/src/art/`; diseño y decisiones en `docs/ART_PACKAGE.md`, «Godot loader»). Solo presentación: sin colisión, la simulación no lo conoce, y sin paquete no cambia nada (el menú ni siquiera muestra la opción).

**Pruebas.** Rust (`cargo test -p godot-bridge`, 24 con `art::tests` más 1 de datos reales; maquetas hechas a mano, nunca bytes de CARLA): contenedor (cada corte y cada byte alterado de un archivo y de un blob dan error o una malla válida, nunca un pánico; nombres, duplicados, datos finales, tipo no regular, límites de entrada, de total y de número de entradas, tamaño que miente), blobs `CSM1` (longitud exacta, índices fuera de rango, NaN, recuento enorme sin reservar, índices de 4 bytes), tablas (versión 1, 2 y 4 rechazadas con error tipado, mallas o materiales desconocidos, escala cero, JSON roto, hash que no coincide), matemáticas del transform (`posición + R * (escala * p)` contra una rotación escrita aparte, con espejos y escalas desiguales, convertida al marco de Godot), **orientación de las caras** (un tetraedro dibujado por las matrices es de cara frontal para Godot, en sentido horario, tanto normal como espejado; la variante equivocada queda del revés), tangentes (el binormal de Godot sigue la V con espejos), agrupación por malla, espejo, materiales sobrescritos y celda, y radio. Godot sin pantalla (`tests/art_smoke.gd`, contra un paquete sintético que construye la propia prueba con `art_fixture.gd`): errores del lector, buffers de instancias (posición, giro de 90 grados con escala doble, espejo), calidades (baja lee solo el color base y reduce 512 px a 256 con mipmaps y compresión por bloques; completa lee color, normal y ORM y usa `ORMMaterial3D`), presupuesto de texturas a cero (todas omitidas, colores planos), radio, ranura nula en gris neutro, material enmascarado de dos caras, ausencia de colisión, menú sin paquete sin opción, con paquete con opción y créditos en el HUD, paquete de otro mapa como nota en el HUD y la conducción sigue. Datos reales: `tests/art_real.rs` y `tests/art_real.gd` (imprimen `SKIPPED` sin `data/raw`). `ci/check-assets-manifest.sh --self-test`: 24 pruebas (una nueva: el arte local no puede entrar en la exportación).

**Medidas con los datos reales** (paquete de 662 MB, `Town05`, esta máquina; la biblioteca de la extensión en `release` salvo donde se dice; el disco y la caché de páginas cambian mucho los tiempos de la calidad completa).

| | Bajo | Completo |
|---|---|---|
| Colocaciones / grupos / mallas / materiales | 5 413 / 1 858 / 1 644 / 146 | 11 739 / 2 256 / 1 698 / 172 |
| Texturas leídas | 104 (5 MiB) | 338 (204-214 MiB, comprimidas) |
| Tiempo de carga sin pantalla (arranque de la conducción aparte) | 1,1-1,3 s | 5 s con la caché caliente; 10-20 s si hay que leer 400 MB del disco |
| Hilo principal en mallas / texturas | 0,3 s / 4 ms | 0,5 s / 30 ms |
| Paso más largo del cargador (presupuesto 5 ms) | 15-27 ms | 22-62 ms (la malla de 36 000 vértices y 18 ranuras) |
| Memoria estática de Godot sin pantalla | 76 MiB | 290 MiB |
| Memoria del renderizador (llvmpipe) texturas / búferes | 16 / 30 MiB | 215 / 41 MiB |
| Fotograma de la simulación con el arte ya cargado, sin pantalla (renderizador ficticio) | 6,9 ms, igual que sin arte | 6,9 ms |
| Fotograma con renderizado por software (llvmpipe, **sin GPU**, 1280x720) | 0,56 s (1,9 M primitivas, 1 026 llamadas) en la vista de persecución; 1,07 s (3,6 M) en la aérea | 2,0 s (9,4 M primitivas, 2 000 llamadas) en persecución; 2,7 s (11,2 M) aérea |

Con la biblioteca en `debug` (la que usa el CI) las mallas cuestan unas siete veces más en el hilo principal (2-3 s en total, pasos de hasta 280 ms por la malla grande) y por eso el límite de la prueba de congelación es holgado (600 ms). El primer fotograma tras empezar la conducción tarda unos 170-220 ms con o sin arte (la escena); después, el peor fotograma durante la carga fue de 120 ms con `debug`. **Honestidad:** no hay GPU en esta máquina, así que no se ha medido la tasa de fotogramas real; los números de llvmpipe solo acotan el trabajo (millones de primitivas por fotograma, sin LOD ni oclusión). `Completo` con 400 m es pesado; `CARSYM_ART_RADIUS` lo reduce. Los datos reales aparecieron reconocibles (edificios, farolas, vallas, aparcamientos, árboles, marcas viales) en cuatro vistas (`target/tmp/shots/`, no versionadas).

**Hallazgos de la ejecución real, corregidos.** (1) Las texturas decodificadas en el grupo de hilos del motor y comprimidas a la vez se atascaron en una ejecución: ahora usan `Thread` propios. (2) Remuestrear con filtro cúbico costaba 140 ms por textura de 2048 px (21 ms con el trilineal) y la carga pasó de 10 s a 1 s en la calidad baja. (3) Sin compresión por bloques, la calidad completa pedía 773 MiB de texturas. (4) Las mallas de carretera y acera del paquete parpadeaban (z-fighting) con la carretera de la simulación: se dibuja 5 cm más abajo. (5) Fuera de la caja de las colocaciones se veía el fondo oscuro del cielo: el suelo del arte llega 1 500 m más allá. (6) Los gdext no permiten llamar a clases de la extensión desde otro hilo: el volteo del canal verde de los mapas de normales (que Unreal escribe hacia abajo) se resolvió con tangentes de signo elegido en lugar de tocar píxeles.

**No cubierto.** La comprobación visual del propietario en Godot con una GPU real (queda como subtarea sin marcar en `odd/tasks/h3-carla-maps.md`); algunas superficies salen más claras, oscuras o planas que en el editor de CARLA porque el grafo de expresiones de los materiales no se evalúa (tintes, nieve, colores de vértice) y los metales sin reflexión salen oscuros; bandas negras junto a algunas fachadas (mallas del paquete con material oscuro, no investigadas); no hay LOD, terreno, vehículos ni colisión.


### Pantalla de carga, cierre seguro, HUD mínimo y créditos (H3-12b)

**Causa del error «Object is locked and can't be freed».** Los hilos de texturas ejecutaban `_decode.bind(job)`, un método del propio nodo del cargador; mientras un hilo ejecuta un método de un objeto, ese objeto queda bloqueado. Al volver al menú con decodificadores en marcha (durante la carga, o justo al terminar) `_art.free()` fallaba y dejaba nodo e hilos vivos. Arreglo: los hilos ejecutan `Worker.decode` (un `RefCounted` con todo lo compartido), `cancel()` los para y los une (0,1-1 ms con el paquete sintético; 0,15-1,0 s de Esc a menú en mitad de la carga completa real) y el juego saca el nodo del árbol y lo libera con `queue_free()`.

**Pruebas (`bash ci/godot-smoke.sh`, sin pantalla).** `tests/art_loading.gd`: seis cargadores liberados con decodificadores en marcha (el nodo se libera de verdad, sin hilos ni objetos que sobren; el código anterior falla y escribe el error del motor), `cancel()` dos veces, salir del árbol a mitad, Esc y botón Cancelar en mitad de la carga (el camino original `_process -> open_menu -> _clear_art`), Esc justo después de terminar, pantalla de carga (solo nombre del mapa, barra y porcentaje; sin créditos ni avisos; el progreso no baja; la simulación no avanza ni un tick mientras está), la pantalla se va al 100 %, tiempo agotado o sin progreso (cae a conducir sin arte, con mensaje, el suelo llano vuelve y la conducción funciona) y **determinismo**: una conducción de 180 pasos con arte y otra sin arte dan el mismo tick, la misma posición y la **misma grabación byte a byte**. Con el paquete real además mide y comprueba Esc a mitad de la carga completa (dos veces). `tests/credits.gd`: la pantalla «Créditos» se abre desde el menú y se cierra con Esc, con Atrás del mando y con «Volver»; nada de créditos en el cuerpo del menú, el HUD ni la pantalla de carga; los nombres y enlaces coinciden con `docs/DATA_LICENSES.md` y `docs/THIRD_PARTY_NOTICES.md`. `tests/smoke.gd` y `tests/art_smoke.gd` se adaptaron al HUD nuevo.

**HUD al conducir.** Una línea (velocidad, marcha, choques o estado de la reproducción) y solo lo que hay que decir: la nota de grabación, las negativas del núcleo y, con tráfico, una línea (coches y «planes de semáforos SINTÉTICOS»). F1 muestra la ayuda y el detalle de tráfico. Quitado del HUD por defecto: las tres líneas de ayuda, las líneas del arte (crédito, «pendiente de verificación», estado del cargador, «Arte no disponible»), «Tráfico: desactivado» y las líneas largas de semáforos y demanda.

**Tiempo con la pantalla de carga** (Town05 real, extensión `release`, sin pantalla, caché del disco caliente; **máquina con carga de fondo de otros procesos, 6-11 de carga media, así que las cifras varían mucho**): bajo, **1,4-1,6 s** (13,9 s la primera vez con la caché fría); completo, **10-22 s** (extremos 7,6 y 38 s en otras tandas con la máquina más cargada); desde el clic hay unos 0,25 s más (arrancar el mundo). Esperar al 100 % incluye las mallas y las texturas de lo que está a menos de 120 m (97 de 104 texturas en bajo, 267 de 338 en completo); el resto sigue cargándose después (0,1 s en bajo, 1-7 s en completo). Presupuesto de 5 ms o de 30 ms por fotograma: sin diferencia medible (el tiempo lo manda la decodificación de texturas en los hilos, no el hilo principal); 8 decodificadores en vez de 4 tampoco ayudaron, y se descartaron. Con la extensión `debug` (la del CI) bajo tarda 2-6 s y completo 13-26 s. Peor fotograma durante la carga: 190-300 ms (el paso de la malla grande). No se midió con una GPU real.

**No cubierto / honestidad.** (1) El aspecto de la pantalla (barra, textos) solo se comprobó por sus propiedades, no a ojo; la repetición del propietario en Godot sigue pendiente. (2) El presupuesto de 30 ms no demostró ser más rápido que el de 5 ms; se mantiene porque no cuesta nada con la pantalla puesta. (3) El tiempo agotado se probó con un umbral de sin-progreso de 50 ms, no con uno real de 30 s. (4) Al empezar la conducción, `bridge.start` y `ArtPackage.groups` bloquean 0,25-2 s con el menú aún visible antes de que salga la pantalla de carga (ya ocurría con el arte). (5) `cargo fmt --all --check` falla hoy por cambios sin confirmar de otra tarea en `apps/carla-art` (no mío).

## Ciudad 3D con OSM2World (H3-14)

Pruebas de la investigación (ver `docs/CITY_VISUALS.md`): alineación con el `.xodr` (mediana vértices de pared a contorno OSM 1,2 mm; desplazamiento óptimo de carreteras (-0,03; +0,06) m; tejados sobre calzada 0,04 %); generación determinista (dos ejecuciones de OSM2World solo difieren en el orden de objetos; tras `city_frame.py` el glb `cc0` es idéntico byte a byte); comprobador de exportación con prueba negativa para `*local-carla*` fuera de `data/raw/`. Render headless con Godot y xvfb (llvmpipe), sin GPU.

## Godot: ciudad de OSM (H3-15)

`tests/city_smoke.gd` (cabecera y marco de la ciudad, origen del mapa leído del `.carsymmap`, rechazo de una ciudad en otro marco con solo un aviso en el log, caja alineada con las mallas de la carretera, carreteras de OSM2World descartadas, sin colisión, liberación segura mientras carga y sin objetos huérfanos, opción de menú solo si existen los ficheros y solo los estilos presentes, pantalla de carga, Esc y Cancelar, retirada por tiempo, grabación idéntica byte a byte con y sin ciudad), `tests/city_real.gd` (ciudad real de `data/raw`; `SKIPPED` sin ella), `tests/credits.gd` ampliado y las pruebas negativas del límite de exportación (`tests/assets-manifest`). Todo con glb y paquetes sintéticos construidos en la prueba. Mediciones con llvmpipe (no es una GPU) y la comprobación del orden de canales: `docs/CITY_VISUALS.md` ("Godot node", "Channel order"). Pendiente: revisión visual y tiempos en la RX 580 del propietario.

### H3-10: vehicle art (local use only)

Tests (`apps/carla-art`): 6 unit tests of the assembler (four wheels with distinct roles and the project frame, determinism, typed skips for wheel count / size / no body, flipped winding, seam triangles stay with the body), 11 integration tests in `tests/vehicles.rs` (a hand-built package verifies and reads back to OBJ; the containment fields; nine bad-vehicle gates; truncation and byte-flip damage; path gate `data/raw/` and `..`; package-name gate; the CLI refuses without `--i-accept-local-only`, outside `data/raw/` and with a wrong name; `--help` text; skeletal reader against hostile and pseudo-random payloads and a static mesh; a real-data test that prints SKIPPED without `data/raw`). `tests/assets-manifest`: 26 tests, including a negative test that fails on `vehicles*.carsymart` in `apps/godot-project`, `dist/`, `docs/` and the root, on a preset that includes it, on a script that names it, and on a `yes_trademarks` record that is not restricted or ships.

Real data (pinned tarball, 62 min and ~20 min per pass depending on machine load): two full extractions byte-identical, package SHA-256 `9ef5fa43dad0c136f4744a21e0fa72854d213ba95a2321734f44dbe78fec34ae`; `carla-art verify` ok (39 vehicles, 431 files, 246 textures, 175 materials, 181 meshes, 1 176 824 vertices, 1 423 654 triangles). The Town05 package is untouched (its manifest has no `kind`; `verify` dispatches on the manifest kind). A matplotlib view of three vehicles read back from the package (fire truck, compact hatchback, cruiser) shows the wheels at their pivots. Not covered: the Godot rendering of vehicles (H3-13), and the textures of the 78 references absent from the tarball.

## Godot: vehículos de CARLA (H3-13)

Tests: `crates/godot-bridge/src/art/tests.rs` (5 new: vehicle package opens with its vehicles and no placements, wrong version or kind, inconsistent tables, cuts) and `tests/art_real.rs` (real package, skips without it); `apps/godot-project/tests/vehicle_art.gd` (synthetic package: reader frames, finding the package, loader and shared meshes, model choice, the car, traffic transforms read back, menu, loading screen, Esc, stall fallback, wrong-kind fallback, recordings byte-identical with and without the art; plus the real package), run by `ci/godot-smoke.sh`; `tests/credits.gd` extended.

Real package (`vehicles-full-1.carsymart`, 39 vehicles, found by the largest-`vehicles*` rule; llvmpipe, debug build of the extension, warm cache, machine loaded): opened in 30-70 ms; the player's model plus the six-model traffic palette (7 models, 28 wheels) built in 0.8 s at Bajo (16 textures, 0.9 MiB) and 2.2-3.8 s at Completo (38 textures, 36 MiB); worst main-thread step 190-200 ms (one model with a 62 000-triangle body is built in one step; behind the loading screen). In the game with `xvfb-run` and OpenGL on llvmpipe (`tests/vehicle_shot.gd`, 4x4 grid, 200 traffic vehicles, Bajo): loading screen up 0.9 s for the player's vehicle and 1.9-2.7 s when traffic brings in the palette; worst frame during the screen 420-510 ms. Frame time with the vehicles on screen 130-200 ms (llvmpipe, 0.85 M primitives, 180-200 draw calls). First attempt, without a body range, drew every vehicle as a model: 21.7 M primitives and 1.1-1.6 s per frame, which is why bodies are limited to 120 m of the player and wheels to 90 m (the vehicles have no level of detail). Recording byte-identity with and without art: `tests/vehicle_art.gd` (180 steps, steering and braking), same bytes. Screenshots (chase, front, side, rear, interior, traffic) were looked at: real bodies with separate wheels, the interior view sits inside the model (steering wheel, dashboard). Not done: a real-GPU run and the visual check of the colours (bodies read dark: the paint tint of the master materials is not evaluated) are the owner's.
