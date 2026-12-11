# Referencia de la CLI (`simctl`)

`simctl` es la línea de comandos del simulador. Funciona sin pantalla, GPU ni Godot. No contiene lógica de simulación: convierte argumentos o líneas de entrada en peticiones de `sim-api`, la misma capa que usa el servidor MCP.

```sh
cargo build --release -p simctl
./target/release/simctl --help
```

## Comandos

| Comando | Operación | Descripción |
|---|---|---|
| `simctl capabilities` | `get_capabilities` | Operaciones implementadas, límites y limitaciones |
| `simctl doctor` | `run_diagnostics` | Comprueba la importación de mapas y la repetibilidad de la física |
| `simctl map list` | `list_maps` | Mapas incluidos e instalados |
| `simctl map validate <ARCHIVO>` | `validate_map` o `validate_map_package` | Un mapa OpenDRIVE, o un paquete si termina en `.carsymmap` |
| `simctl map info <MAPA>` | `get_map_package` o `get_map_info` | Un paquete por su `id`, o un archivo OpenDRIVE. Un `id` no tiene puntos ni barras: un archivo sin extensión se escribe `./nombre` |
| `simctl map pack <DIRECTORIO> <SALIDA.carsymmap>` | `create_map_package` | Crea un paquete; no sobrescribe |
| `simctl map install <ARCHIVO>` | `install_map_package` | Valida e instala un paquete local para el usuario |
| `simctl vehicle list` | `list_vehicles` | Vehículos que un mundo puede usar: tres a mano y los conducibles del catálogo |
| `simctl vehicle catalogue` | `list_vehicle_catalogue` | El catálogo de vehículos: nombres genéricos, medidas, masa y procedencia (`docs/VEHICLE_CATALOGUE.md`) |
| `simctl scenario run <ARCHIVO> [--events-from N]` | `run_scenario` | Ejecuta un escenario declarativo; `--events-from` salta los primeros N eventos |
| `simctl replay run <ARCHIVO>` | `replay_recording` | Reproduce una grabación y la compara; sale con 3 si diverge |
| `simctl session` | todas | Lee una petición JSON por línea de la entrada estándar |

No hay estado oculto entre invocaciones: ningún mundo sobrevive al proceso. El trabajo de varios pasos se hace con un archivo de escenario o con `simctl session`.

## Salida

Cada respuesta es una línea JSON en la salida estándar:

```json
{"api_version":1,"ok":true,"op":"create_world","result":{"session_id":"s-1","seed":7,"timestep_seconds":0.016666666666666666}}
{"api_version":1,"ok":false,"op":"list_actors","error":{"code":"unknown_session","message":"unknown session `s-9`","hint":"create_world returns the session_id to use"}}
```

`--help` y `--version` son las únicas salidas de texto.

## Códigos de salida

| Código | Significado | `error.code` |
|---|---|---|
| 0 | Correcto | |
| 1 | Fallo interno o de entrada/salida; `doctor` con alguna comprobación fallida | `internal`, `io_error` |
| 2 | Uso incorrecto o petición mal formada | `invalid_request`, `unsupported_version`, `unknown_operation` |
| 3 | Valor, mapa, escenario o grabación no válidos; reproducción que diverge | `invalid_argument`, `invalid_recording`, `unsupported_recording`, `recording_mismatch`, `invalid_map`, `unsupported_map`, `invalid_package`, `unsupported_package`, `invalid_scenario`, `unstable_timestep`, `stale_input`, `invalid_spawn` |
| 4 | No encontrado | `unknown_session`, `unknown_actor`, `unknown_lane`, `unknown_map`, `file_not_found` |
| 5 | Límite de recursos | `limit_exceeded`, `deadline_exceeded` |
| 6 | Acceso denegado | `path_not_allowed`, `file_access_disabled` |

En `simctl session` el proceso sigue atendiendo líneas después de un error y termina con el código del primer fallo.

## Modo sesión

Cada línea es un objeto con `op`, los argumentos de la operación y, opcionalmente, `api_version` (hoy `1`) y `request_id`, que se devuelve tal cual. Las líneas vacías se ignoran. Un campo desconocido, a cualquier profundidad, o una clave repetida producen `invalid_request`. `create_world` devuelve el `session_id` que las demás operaciones exigen.

```sh
simctl session <<'END'
{"op":"create_world","seed":7}
{"op":"spawn_actor","session_id":"s-1","at":{"pose":{"x":0,"y":0,"yaw":0}}}
{"op":"control_vehicle","session_id":"s-1","actor_id":1,"throttle":1.0,"gear":1}
{"op":"advance_simulation","session_id":"s-1","ticks":120}
{"op":"get_world_snapshot","session_id":"s-1"}
END
```

| `op` | Argumentos (`?` = opcional) |
|---|---|
| `get_capabilities`, `run_diagnostics` | ninguno |
| `validate_map`, `get_map_info` | `map`: `{"path":…}`, `{"xodr":…}` o `{"package":ID}` |
| `list_maps`, `list_vehicles` | ninguno |
| `get_map_package` | `id` |
| `validate_map_package`, `install_map_package` | `path` |
| `create_map_package` | `source` (directorio), `output` (`.carsymmap` que no exista) |
| `get_road_surface` | `session_id`, `from_patch?` (0) |
| `get_obstacles` | `session_id` |
| `enable_traffic` | `session_id`, `seed`, `vehicles` (1 a `max_traffic_vehicles`, 2 048); opcionales `near_radius` (5 a 200 m, 40), `far_radius` (`near_radius` + 1 a 400 m, 60) y `wreck_seconds` (1 a 120 s, 10); demanda por hora (H2-5): `start_hour` (0 a menos de 24, 8), `time_scale` (0 a 3 600, 1) y `profile` o `profile_path` (perfil propio) |
| `get_traffic` | `session_id` |
| `enable_signals` | `session_id`, `mode` (`synthetic` u `off`), `seed?` (0), `green_seconds?` (5 a 120, 20), `amber_seconds?` (1 a 10, 3), `all_red_seconds?` (0 a 10, 2), `junctions?` (hasta 256 ids de cruce; por defecto todos los de al menos dos carriles de entrada) |
| `get_signals` | `session_id` |
| `create_world` | `seed`, `timestep_seconds?` (1/60), `map?`, `vehicle?` (`sedan`), `record?` (false), `obstacles?`: `[{"center":[x,y,z],"half_extents":[x,y,z],"yaw?":0,"pitch?":0}]` |
| `destroy_world`, `list_actors`, `get_world_snapshot` | `session_id` |
| `spawn_actor` | `session_id`, `at`: `{"pose":{"x","y","z?","yaw"}}` `{"lane":{"road","section","lane","s?"}}` o `{"spawn_point":NOMBRE}` (solo con un mapa de paquete) |
| `destroy_actor`, `inspect_actor` | `session_id`, `actor_id` |
| `control_vehicle` | `session_id`, `actor_id`, `throttle?` (0), `brake?` (0), `steer?` (0), `gear?` (1), `tick?` (el actual) |
| `advance_simulation` | `session_id`, `ticks` |
| `get_events` | `session_id`, `from?` (0), `limit?` (1 000 como máximo) |
| `run_scenario` | `scenario`: `{"path":…}` o `{"inline":{…}}`, `events_from?` (0) |
| `save_recording` | `session_id`, `path?` (archivo nuevo; sin él la grabación va en la respuesta) |
| `replay_recording`, `open_replay` | `recording`: `{"path":…}` o `{"inline":{…}}` |

`control_vehicle` fija el estado completo de los mandos a partir de `tick`: un campo omitido vuelve a su valor por defecto. `steer` positivo gira a la izquierda. Las unidades son metros, radianes y segundos; el mundo es diestro con Z hacia arriba.

Los esquemas JSON completos de entrada y salida son los que publica el servidor MCP en `tools/list`.

## Paquetes de mapa y vehículos

El formato, la validación y el directorio de instalación están en `docs/MAP_FORMAT.md`. Incluido viene `carsym-circuit`.

```sh
simctl map list
simctl map info carsym-circuit
simctl session <<'END'
{"op":"create_world","seed":1,"map":{"package":"carsym-circuit"},"vehicle":"compact"}
{"op":"spawn_actor","session_id":"s-1","at":{"spawn_point":"salida"}}
END
```

`list_vehicles` da primero `sedan` (el de por defecto), `compact` y `van`, valores elegidos a mano, no medidos de un coche real, y después los vehículos de cuatro ruedas del catálogo (por ejemplo `electric-sedan`, `fire-truck`), con sus medidas, su masa y la fila del catálogo en `catalogue`. Todos llevan `placeholder: true`: la suspensión, los neumáticos y el motor son valores provisionales (los del catálogo, derivados de su clase). `list_vehicle_catalogue` lista las 39 filas, también las de dos ruedas, que no se pueden conducir (`drivable: false`). Todos los vehículos de un mundo son del mismo tipo. Los escenarios admiten el mismo campo `vehicle`.

## Eventos

`advance_simulation` lista como máximo 1 000 eventos y da el total en `events_total`. `get_events` pagina el historial de la sesión: cada evento tiene una posición desde el inicio; la respuesta trae `events`, `from` (posición del primero), `next` (donde seguir), `total` y `dropped`. La sesión conserva los 20 000 más recientes; si se pide una posición ya descartada, `from` es mayor que lo pedido. Un evento se registra en el paso que sigue a su causa: un vehículo recién creado aún no aparece. En `run_scenario`, que no deja sesión, se pagina repitiendo la ejecución con `events_from`.

## Apariciones, especificaciones y pasos de tiempo

- `spawn_actor` y los escenarios rechazan con `invalid_spawn` un vehículo hundido en la calzada o en el suelo, sin apoyo bajo alguna rueda (como máximo 1 m por debajo de la altura de reposo), o cuyo chasis o ruedas se solapan con un obstáculo o con otro vehículo.
- Sin `z`, un vehículo se apoya en la superficie más alta bajo ese punto (la calzada o el suelo), con el cabeceo y el balanceo de la pendiente. En un puente hay que dar `z` para elegir el nivel inferior.
- En un carril, sin `s`, aparece a media longitud de vehículo del extremo por donde entra el tráfico, y se apoya en la calzada de ese carril.
- Una especificación de vehículo (las propias solo son accesibles como biblioteca) se rechaza si la adherencia lateral o las fuerzas de motor, marcha atrás o freno pueden volcarlo en terreno llano.
- `timestep_seconds` tiene un mínimo de 0,0001.
- Se admiten como máximo 4 096 eventos pendientes entre dos pasos; después, crear o destruir actores devuelve `limit_exceeded`.

## Mapas

Entran en el grafo los carriles `driving`, `entry`, `exit`, `onRamp`, `offRamp`, `connectingRamp` y `bidirectional`; cada carril informa su `lane_type` y los `bidirectional` conectan en ambos sentidos. `validate_map` comprueba cada carril en toda su longitud, no solo en la entrada, con un máximo de 1 000 000 de pasos. Un mapa sin carreteras no es válido. Se rechazan las líneas de referencia discontinuas (más de 0,05 m o 0,01 rad), los bloques `planView`, `lanes`, `left`, `right` o `center` repetidos, un DTD, más de 64 atributos en un elemento, más de 64 declaraciones de espacios de nombres y más de 1 000 000 de atributos en total. La geometría `paramPoly3` no está soportada.

## Superficie de calzada

Al crear un mundo con mapa se genera una malla de triángulos con la elevación, los anchos de carril y el `laneOffset`. Es la misma que usa la física y la que devuelve `get_road_surface`; no hay otra geometría. `validate_map` también la genera y resume su tamaño en `surface`.

- Cada parche (`patches`) lleva `source`, `vertices` (`[x,y,z]` en el sistema del mundo), `triangles` (índices locales al parche, sentido antihorario visto desde arriba) y `kinds`, uno por triángulo: `driving`, `shoulder`, `sidewalk`, `biking`, `parking`, `median`, `other` o `junction`.
- La respuesta trae `surface_version` (hoy 1), los totales, `ground_z` (el suelo plano infinito bajo la malla) y `next_patch` mientras queden parches. Una respuesta contiene parches completos hasta 20 000 vértices, y al menos uno. Sin mapa la lista está vacía.
- La calzada es horizontal en sentido transversal: no se aplican el peralte ni `<height>` de los carriles, así que los bordillos quedan a ras.
- Las intersecciones se rellenan entre carriles solo si sus alturas difieren en 0,1 m como máximo; `validate_map` lista las demás en `unfilled_junctions`.
- Se rechazan con `invalid_map` pendientes superiores al 100 % y con `limit_exceeded` los mapas de más de 500 000 triángulos.

## Obstáculos y barreras

`get_obstacles` lista las cajas fijas de un mundo: `index` (el que nombran los eventos de colisión), `kind` (`request`, las de `create_world`; `barrier` y `obstacle`, las del paquete), `center`, `half_extents`, `yaw` y `pitch`. Primero van las de la petición.

## Semáforos

`enable_signals` exige tráfico ya activado (`enable_traffic`; si no, `invalid_argument`) y se rechaza en mundos con `record` o en reproducción. `mode: "synthetic"` genera para cada cruce un plan de dos fases de tiempo fijo, con desfase sembrado; `mode: "off"` los quita. Valores fuera de rango, cruces desconocidos o un mapa sin cruces dan `invalid_argument`; un modo desconocido o un campo extra, `invalid_request`. Volver a llamar sustituye los semáforos, y repetir `enable_traffic` los pierde. `get_signals` (y el campo `signals` de `get_traffic`) devuelve por cada línea de parada: `junction`, `lane`, `stop_line` (pose `x`, `y`, `z`, `yaw` del final de la línea central del carril, con el rumbo del tráfico que se detiene; H2-7), `phase` (0 o 1), `state` (`green`, `amber` o `red`), `seconds_to_change` y `plan_source`. **`plan_source` es siempre `synthetic`**: no existen ciclos reales y `sim-map` no lee `<signal>`/`<controller>` de OpenDRIVE (el valor `map` está reservado en el contrato, pero ninguna operación lo produce). Los semáforos entran en `state_hash`. Reglas: `docs/TRAFFIC_MODEL.md`.

## Tráfico

`enable_traffic` pone `vehicles` coches IA en los carriles del mapa del mundo; `advance_simulation` los mueve a la vez que el mundo y `get_traffic` los lee: `id`, `lane`, `junction`, `distance`, `pose` (sistema del mundo; `z` es la altura de la calzada), `speed`, `acceleration`, `length`, `width` y `desired_speed`, más `tick`, `despawned` y `state_hash` (FNV-1a de 64 bits del estado completo, 16 cifras hexadecimales). Mismo mapa, semilla, número de vehículos y pasos dan el mismo `state_hash`. Llamar otra vez a `enable_traffic` sustituye el tráfico. Se rechaza con `invalid_argument` sin mapa (`unknown_lane`), en un mundo con `record`, con 0 vehículos o con más de los que caben, y con `limit_exceeded` por encima del límite. Reglas y límites del modelo: `docs/TRAFFIC_MODEL.md`.

**Choques con vehículos gestionados (H2-9).** Un coche de tráfico a menos de `near_radius` metros de un vehículo gestionado (cualquier actor del mundo: jugador, otro jugador o API) tiene un cuerpo físico hasta que queda a más de `far_radius` de todos; los demás siguen siendo agentes ligeros. Si un vehículo gestionado lo golpea con un impulso de al menos 300 N·s, el coche sale de su carril y se queda como siniestro (`status: "wrecked"`) `wreck_seconds` segundos; luego se retira y otro lo sustituye en otro punto. `get_traffic` añade a cada vehículo `status` y `physical`, y al conjunto `physics` (radios, tiempo, tope de cuerpos, umbral de impulso), `bodies`, `wrecks`, `collisions` (los últimos `max_traffic_collisions` = 256 choques, del más antiguo al más nuevo: `tick` del tráfico, `traffic_id`, `actor_id`, `impulse` en N·s) y `collisions_total`. `enable_traffic` devuelve `physics`. Radios o tiempo fuera de rango dan `invalid_argument` y conservan el tráfico anterior. El tráfico sigue rechazado en mundos con `record` o en reproducción; los choques no entran en ninguna grabación. Detalle: `docs/TRAFFIC_MODEL.md`.

**Demanda por hora (H2-5).** El número de coches sigue una curva del día: `vehicles` es el tope (factor 1) y el objetivo es `round(vehicles × factor(hora))`. La hora simulada empieza en `start_hour` y avanza `time_scale` segundos de día por segundo simulado con `advance_simulation`. Sin `profile` ni `profile_path` se usa la curva genérica incorporada, **una estimación inventada, no una medida** (en Open Data BCN no hay aforos horarios del Eixample, `docs/DATA_LICENSES.md`): sale como `profile_source: "estimate"`. Un perfil propio es `{"source", "attribution", "hourly": [24 valores de 0 a 1], "segment_weights"?: {carretera: 0 a 100}}`; todo `source` distinto de `estimate` exige `attribution`; no se admiten `profile` y `profile_path` a la vez (el fichero se lee con el acceso a ficheros del servidor). `enable_traffic` y `get_traffic` devuelven `hour`, `demand_factor`, `target_vehicles`, `profile_source`, `profile_attribution` (si la hay), `segment_weights_source`, `time_scale` y `removed_by_demand`. Se añade o retira como mucho un coche cada 0,25 s simulados, nunca a menos de 80 m de un vehículo gestionado, y nunca un siniestro ni un coche dentro o con reserva de un cruce. Valores fuera de rango dan `invalid_argument`; el tráfico sigue rechazado en mundos con `record` o en reproducción. Detalle y límites: `docs/TRAFFIC_MODEL.md`.

## Grabación y reproducción

Una grabación guarda las **entradas** de un mundo, no sus estados: semilla, paso de tiempo, vehículo, mapa (`id`, versión y SHA-256 del paquete), obstáculos de la petición y cada aparición, retirada y cambio de mandos con su tick; además, el hash del estado y de los eventos cada 60 ticks y al final.

```sh
simctl session <<'END'
{"op":"create_world","seed":4,"record":true,"map":{"package":"carsym-circuit"}}
{"op":"spawn_actor","session_id":"s-1","at":{"spawn_point":"salida"}}
{"op":"control_vehicle","session_id":"s-1","actor_id":1,"throttle":0.6}
{"op":"advance_simulation","session_id":"s-1","ticks":600}
{"op":"save_recording","session_id":"s-1","path":"vuelta.carsymrec"}
END
simctl replay run vuelta.carsymrec
```

- Solo se graba un mundo creado con `record: true`, sin mapa o con un paquete: un archivo `.xodr` suelto no se puede identificar después.
- `replay_recording` ejecuta la grabación en un mundo temporal y devuelve `matched`, la primera `divergence` (`kind`: `state`, `events` o `command`; `tick`; `last_matching_tick`), los hashes esperados y obtenidos y la instantánea final.
- `open_replay` crea una sesión que `advance_simulation` alimenta desde la grabación; informa en `replay` y rechaza mandos, apariciones y retiradas.
- **Solo la misma compilación en la misma plataforma.** Otra versión de la aplicación, otro sistema o arquitectura dan `unsupported_recording`; otro contenido del mapa, `recording_mismatch`. Dos compilaciones distintas con el mismo número de versión no se distinguen y pueden divergir.
- El archivo es JSON con `format: "carsym-recording"` y `version: 1`, y se trata como no fiable: campos desconocidos, desorden, puntos de control ausentes o tamaños excesivos se rechazan. Las órdenes se comprueban como las tomaría el mundo: solo se puede quitar o conducir un vehículo que existe, el límite de 128 vivos a la vez se aplica también al reproducir, y el intervalo de puntos de control debe ser el de esta compilación (60 ticks), de modo que no se puede elegir uno tan largo que no exija ninguno.
- Límites: 36 000 ticks, 50 000 órdenes y 8 MiB. Al llegar al máximo la grabación se cierra y se marca `truncated`.

## Escenarios

```json
{
  "version": 1,
  "seed": 42,
  "timestep_seconds": 0.016666666666666666,
  "map": { "path": "../opendrive/flat.xodr" },
  "obstacles": [{ "center": [60.0, -1.75, 1.0], "half_extents": [0.5, 3.0, 1.0] }],
  "spawns": [
    { "name": "ego", "at": { "lane": { "road": "1", "section": 0, "lane": -1, "s": 10.0 } } }
  ],
  "inputs": [{ "tick": 30, "actor": "ego", "throttle": 1.0, "gear": 1 }],
  "ticks": 480
}
```

Los vehículos aparecen en el orden declarado antes del primer paso. Los `inputs` se refieren a ellos por `name`; si dos coinciden en actor y `tick`, gana el último. El resultado incluye la instantánea final, los eventos, el `actor_id` de cada nombre y los ticks completados. Hay ejemplos en `tests/fixtures/scenarios/two_cars.json` (suelo plano) y `hill_drive.json` (con mapa y pendiente).

## Archivos

La CLI lee cualquier archivo normal que el usuario pueda leer, siempre con un tamaño máximo; tuberías, dispositivos y directorios se rechazan con `path_not_allowed`. Solo escribe archivos nuevos (paquetes de `map pack` y grabaciones de `save_recording`) y el directorio de mapas del usuario (`map install`). Las rutas relativas parten del directorio de trabajo, salvo la ruta del mapa dentro de un archivo de escenario, que parte del directorio de ese archivo.

## Límites

| Límite | Valor |
|---|---|
| Sesiones simultáneas | 8 |
| Actores por sesión | 128 |
| Vehículos de tráfico por mundo | 2 048 |
| Cuerpos físicos de tráfico por mundo (siniestros incluidos) | 64 |
| Choques de tráfico guardados por mundo | 256 |
| Ticks por petición o escenario | 36 000 |
| Tiempo de simulación por petición | 60 s |
| Entradas en cola por actor | 256 |
| Obstáculos de una petición | 1 024 |
| Cajas de barreras y obstáculos de un paquete | 2 048 |
| Entradas por escenario | 10 000 |
| Grabación | 36 000 ticks, 50 000 órdenes y 8 MiB |
| Trabajo de una grabación | 1 000 000 de vehículo-pasos (vehículos vivos sumados paso a paso) |
| Mapa | 16 MiB y 200 000 nodos XML |
| Paquete de mapa | 32 MiB |
| Línea de petición o archivo de escenario | 8 MiB |
| Eventos listados por respuesta | 1 000 (`events_total` indica el total) |
| Eventos conservados por sesión | 20 000 |
| Carreteras y carriles listados | 2 000 (`truncated` lo indica) |
| Triángulos de calzada por mapa | 500 000 |
| Vértices por respuesta de `get_road_surface` | 20 000 (parches completos, de 4 096 como máximo) |

## Limitaciones actuales

- Sin mapa el suelo es plano en `z = 0`; con mapa, bajo la calzada hay un suelo plano 0,1 m por debajo de su punto más bajo. No hay terreno; los únicos obstáculos son cajas (las barreras son cadenas de cajas).
- Sin peralte, bordillos con altura ni marcas viales. Donde se solapan carriles de una intersección en pendiente a distinta altura se pisa el más alto, lo que puede dejar pequeños escalones.
- El controlador de vehículo de Rapier no retiene un coche en pendiente: solo se compensa cuando está frenado y casi parado (velocidad en el plano de 0,1 m/s como máximo). Sin freno rueda cuesta abajo; no hay freno motor.
- Hay tres vehículos con valores provisionales no medidos de coches reales; no se admiten especificaciones propias.
- Los paquetes de mapa solo contienen OpenDRIVE: sin decorado, sin firma y sin desinstalación.
- El tráfico son agentes de carril; solo los coches cercanos a un vehículo gestionado tienen cuerpo físico (y un coche golpeado se vuelve un siniestro temporal), y el tráfico no entra en las grabaciones; los semáforos son opcionales, de tiempo fijo y sintéticos; no hay sensores, meteorología ni benchmarks. Detalle en `docs/TRAFFIC_MODEL.md`.
- Una petición que supera su tiempo termina con `deadline_exceeded` y `completed_ticks`. En `advance_simulation` esos ticks quedan aplicados y la sesión sigue siendo utilizable; sus eventos se leen con `get_events`. Hasta dónde llega depende de la máquina. El tiempo se comprueba entre pasos: un paso en curso no se interrumpe.
- No hay opciones para cambiar ese tiempo ni para cancelar en la CLI; interrumpir el proceso descarta las sesiones.
- Las colisiones entre vehículos se han probado hasta 300 m/s de velocidad de aproximación, con pasos de 1/60 y 1/30 s. Por encima, o con pasos mayores, no hay garantía.
- La repetibilidad solo se afirma para la misma compilación en la misma plataforma.
