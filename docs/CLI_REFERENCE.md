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
| `simctl map validate <ARCHIVO>` | `validate_map` | Importa un mapa OpenDRIVE y evalúa todos sus carriles |
| `simctl map info <ARCHIVO>` | `get_map_info` | Carreteras, carriles, conexiones y puntos de aparición |
| `simctl scenario run <ARCHIVO>` | `run_scenario` | Ejecuta un escenario declarativo |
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
| 3 | Valor, mapa o escenario no válido | `invalid_argument`, `invalid_map`, `unsupported_map`, `unsupported_elevation`, `invalid_scenario`, `unstable_timestep`, `stale_input` |
| 4 | No encontrado | `unknown_session`, `unknown_actor`, `unknown_lane`, `file_not_found` |
| 5 | Límite de recursos | `limit_exceeded` |
| 6 | Acceso denegado | `path_not_allowed`, `file_access_disabled` |

En `simctl session` el proceso sigue atendiendo líneas después de un error y termina con el código del primer fallo.

## Modo sesión

Cada línea es un objeto con `op`, los argumentos de la operación y, opcionalmente, `api_version` (hoy `1`) y `request_id`, que se devuelve tal cual. Las líneas vacías se ignoran. `create_world` devuelve el `session_id` que las demás operaciones exigen.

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
| `validate_map`, `get_map_info` | `map`: `{"path":…}` o `{"xodr":…}` |
| `create_world` | `seed`, `timestep_seconds?` (1/60), `map?`, `obstacles?`: `[{"center":[x,y,z],"half_extents":[x,y,z],"yaw?":0}]` |
| `destroy_world`, `list_actors`, `get_world_snapshot` | `session_id` |
| `spawn_actor` | `session_id`, `at`: `{"pose":{"x","y","z?","yaw"}}` o `{"lane":{"road","section","lane","s?"}}` |
| `destroy_actor`, `inspect_actor` | `session_id`, `actor_id` |
| `control_vehicle` | `session_id`, `actor_id`, `throttle?` (0), `brake?` (0), `steer?` (0), `gear?` (1), `tick?` (el actual) |
| `advance_simulation` | `session_id`, `ticks` |
| `run_scenario` | `scenario`: `{"path":…}` o `{"inline":{…}}` |

`control_vehicle` fija el estado completo de los mandos a partir de `tick`: un campo omitido vuelve a su valor por defecto. `steer` positivo gira a la izquierda. Las unidades son metros, radianes y segundos; el mundo es diestro con Z hacia arriba.

Los esquemas JSON completos de entrada y salida son los que publica el servidor MCP en `tools/list`.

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

Los vehículos aparecen en el orden declarado antes del primer paso. Los `inputs` se refieren a ellos por `name`; si dos coinciden en actor y `tick`, gana el último. El resultado incluye la instantánea final, los eventos, el `actor_id` de cada nombre y los ticks completados. Hay un ejemplo en `tests/fixtures/scenarios/two_cars.json`.

## Archivos

La CLI lee cualquier archivo que el usuario pueda leer, siempre con un tamaño máximo. Las rutas relativas parten del directorio de trabajo, salvo la ruta del mapa dentro de un archivo de escenario, que parte del directorio de ese archivo.

## Límites

| Límite | Valor |
|---|---|
| Sesiones simultáneas | 8 |
| Actores por sesión | 128 |
| Ticks por petición o escenario | 36 000 |
| Entradas en cola por actor | 256 |
| Obstáculos | 1 024 |
| Entradas por escenario | 10 000 |
| Mapa | 4 MiB y 200 000 nodos XML |
| Línea de petición o archivo de escenario | 8 MiB |
| Eventos listados por respuesta | 1 000 (`events_total` indica el total) |
| Carreteras y carriles listados | 2 000 (`truncated` lo indica) |

## Limitaciones actuales

- La física solo tiene suelo plano en `z = 0` y los obstáculos declarados.
- Un mapa aporta datos de carriles y puntos de aparición; no añade superficie ni colisiones. No se puede aparecer en carriles con elevación.
- Hay una sola especificación de vehículo, con valores provisionales no medidos de un coche real.
- No hay tráfico, semáforos, sensores, meteorología, repetición ni benchmarks.
- No hay opciones de tiempo máximo ni de cancelación en la CLI; interrumpir el proceso descarta las sesiones.
- La repetibilidad solo se afirma para la misma compilación en la misma plataforma.
