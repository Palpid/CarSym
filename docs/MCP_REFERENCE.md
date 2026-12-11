# Referencia del servidor MCP (`sim-mcp-server`)

Servidor MCP por **stdio**, construido con el SDK oficial de Rust (`rmcp`). Cada herramienta es una operación de `sim-api`, la misma capa que usa `simctl`; el servidor no ejecuta la CLI ni otros procesos. No hay transporte HTTP.

```sh
cargo build --release -p mcp-server
./target/release/sim-mcp-server --root /ruta/a/mapas-y-escenarios
```

La salida estándar solo contiene mensajes del protocolo; los diagnósticos van a la salida de error.

## Configuración de un cliente

```json
{
  "mcpServers": {
    "carsym": {
      "command": "/ruta/a/CarSym/target/release/sim-mcp-server",
      "args": ["--root", "/ruta/a/CarSym/tests/fixtures"]
    }
  }
}
```

`--root` es el único directorio en el que las herramientas pueden nombrar archivos: se leen de él mapas, escenarios, paquetes y grabaciones, y en él se escriben los paquetes y grabaciones nuevos. Sin esa opción no se toca ningún archivo nombrado y el contenido debe enviarse en línea (`xodr` o `inline`). Los mapas incluidos e instalados siguen accesibles por su `id`.

Los mapas se instalan en el directorio de datos del usuario (`docs/MAP_FORMAT.md`); la variable de entorno `CARSYM_DATA_DIR` lo cambia.

## Herramientas

| Herramienta | Modifica sesión | Función |
|---|---|---|
| `get_capabilities` | no | Operaciones, límites, limitaciones y modo de acceso a archivos |
| `run_diagnostics` | no | Comprobaciones de importación de mapas y repetibilidad |
| `validate_map` | no | Valida un mapa OpenDRIVE |
| `get_map_info` | no | Carreteras, carriles, conexiones y puntos de aparición |
| `list_maps` | no | Mapas incluidos e instalados |
| `get_map_package` | no | Manifiesto, mapa y puntos de aparición de un paquete |
| `validate_map_package` | no | Comprueba un archivo de paquete |
| `create_map_package` | escribe | Crea un paquete desde un directorio; no sobrescribe |
| `install_map_package` | escribe | Valida e instala un paquete local |
| `list_vehicles` | no | Vehículos que un mundo puede usar, con valores provisionales |
| `list_vehicle_catalogue` | no | Catálogo de vehículos (solo datos): nombres genéricos, medidas, masa y procedencia |
| `create_world` | sí | Crea una sesión con un mundo y semilla explícita |
| `destroy_world` | sí | Destruye la sesión |
| `spawn_actor` | sí | Añade un vehículo en una posición o un carril |
| `destroy_actor` | sí | Elimina un vehículo |
| `list_actors` | no | Estado de todos los vehículos |
| `inspect_actor` | no | Estado de un vehículo |
| `control_vehicle` | sí | Acelerador, freno, dirección y marcha |
| `advance_simulation` | sí | Avanza un número de ticks y devuelve los eventos |
| `get_events` | no | Pagina el historial de eventos e indica los descartados |
| `get_world_snapshot` | no | Estado observable completo |
| `get_road_surface` | no | Pagina la malla de calzada sobre la que circulan los vehículos de un mundo |
| `get_obstacles` | no | Barreras y obstáculos con los que chocan los vehículos |
| `save_recording` | escribe | Guarda las entradas y hashes de un mundo creado con `record` |
| `replay_recording` | no | Reproduce una grabación y señala la primera divergencia |
| `open_replay` | sí | Crea una sesión alimentada por una grabación |
| `run_scenario` | no | Ejecuta un escenario en un mundo temporal |
| `enable_traffic` | sí | Llena los carriles del mapa de un mundo con vehículos IA (1 a 2 048, el tope `max_traffic_vehicles`) a partir de una semilla; los cercanos a un vehículo gestionado tienen cuerpo físico y se pueden golpear (`near_radius`, `far_radius`, `wreck_seconds` opcionales); su número sigue una curva de demanda por hora del día (`start_hour`, `time_scale`, `profile`/`profile_path` opcionales; por defecto una estimación genérica etiquetada `estimate`) |
| `get_traffic` | no | Pose, velocidad, carril y estado (`driving`/`wrecked`) de cada vehículo IA, los choques de vehículos gestionados contra ellos (`collisions`), sus semáforos, la hora simulada con `demand_factor`, `target_vehicles` y `profile_source`, y un hash de su estado |
| `enable_signals` | sí | Pone semáforos de tiempo fijo (planes sintéticos, desde una semilla) en los cruces del tráfico de un mundo, o los quita |
| `get_signals` | no | Estado de cada semáforo, tiempo hasta su próximo cambio y origen del plan (`plan_source`) |

Todas publican `inputSchema` y `outputSchema`. Los argumentos y el formato de escenario se describen en `docs/CLI_REFERENCE.md`.

Flujo habitual: `get_capabilities`, `create_world`, `spawn_actor`, `control_vehicle`, `advance_simulation`, `get_world_snapshot`, `destroy_world`.

## Errores

- Un rechazo de la aplicación llega como resultado de herramienta con `isError: true` y, en el texto, un objeto `{"code","message","hint"}`; `deadline_exceeded` añade `completed_ticks`. Los códigos son estables dentro de la versión 1 de la API (tabla en `docs/CLI_REFERENCE.md`).
- Una herramienta inexistente, o `arguments` que no es un objeto, produce un error JSON-RPC `-32602`.
- Una línea que no es JSON se ignora sin respuesta. Es una decisión del SDK `rmcp` (evita bucles de errores) que su API de transporte no permite cambiar sin reemplazar el transporte. JSON válido con forma incorrecta recibe `-32600`.
- Las claves repetidas dentro de un mensaje MCP las resuelve el SDK quedándose con una; solo `simctl session` las rechaza.
- Una línea que supera el máximo se descarta sin cargarla en memoria y se responde con `-32600` cuando se puede recuperar su `id`; la conexión sigue abierta.

## Sesiones, concurrencia y cancelación

- Cada sesión tiene un identificador (`s-1`, `s-2`, …) que no se reutiliza. Un mundo no puede afectar a otro.
- Las sesiones viven en el proceso del servidor y desaparecen al cerrar la conexión.
- Las llamadas a herramientas se ejecutan de una en una, en el orden de llegada, incluso si pertenecen a sesiones distintas.
- Pueden esperar hasta 32 llamadas mientras se ejecuta otra; las que no caben se rechazan con `limit_exceeded`. Una llamada cancelada que aún esperaba no se ejecuta, pero ocupa su sitio hasta que le llega el turno.
- Cada petición puede simular durante 60 s como máximo. Una cola llena de peticiones largas puede ocupar el servidor más de 30 minutos si no se cancelan.
- `notifications/cancelled` detiene `advance_simulation`, `run_scenario` y `replay_recording` antes del siguiente tick. En `advance_simulation` los ticks ya completados se conservan.

## Seguridad

- No hay ejecución de código ni de procesos. Solo tres herramientas escriben archivos: `create_map_package` y `save_recording` (con `path`), un archivo nuevo dentro de `--root`, e `install_map_package`, un paquete validado en el directorio de mapas del usuario. Las tres exigen `--root`.
- El contenido de un paquete nunca se ejecuta y sus nombres no se usan como rutas.
- Con `--root`, se rechazan las rutas absolutas, las que salen del directorio con `..`, los enlaces simbólicos que apuntan fuera y todo lo que no sea un archivo normal. Los mensajes de error no revelan la ruta real del directorio.
- La comprobación de la ruta y la apertura del archivo son dos pasos: no protege frente a un proceso local que pueda escribir dentro del directorio raíz y sustituya enlaces entre ambos. El directorio raíz debe ser de confianza.
- Los límites de recursos son los de `docs/CLI_REFERENCE.md` y los informa `get_capabilities`.
- La cola de herramientas está limitada; las demás peticiones del protocolo (`tools/list`, `ping`) no pasan por ella, y no hay límite para las respuestas que un cliente deje sin leer.
- No hay autenticación: el transporte stdio confía en el proceso que arranca el servidor.

## Limitaciones actuales

Las mismas de la CLI: calzada sin peralte, bordillos ni terreno, tres vehículos provisionales, y sin sensores, meteorología ni benchmarks; el tráfico solo tiene cuerpo físico cerca de un vehículo gestionado (`docs/TRAFFIC_MODEL.md`). La reproducción solo vale para la misma compilación y plataforma. Tampoco hay recursos ni prompts MCP.
