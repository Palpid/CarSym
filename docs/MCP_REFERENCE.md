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

`--root` es el único directorio del que se pueden leer mapas y escenarios. Sin esa opción no se lee ningún archivo y el contenido debe enviarse en línea (`xodr` o `inline`).

## Herramientas

| Herramienta | Modifica sesión | Función |
|---|---|---|
| `get_capabilities` | no | Operaciones, límites, limitaciones y modo de acceso a archivos |
| `run_diagnostics` | no | Comprobaciones de importación de mapas y repetibilidad |
| `validate_map` | no | Valida un mapa OpenDRIVE |
| `get_map_info` | no | Carreteras, carriles, conexiones y puntos de aparición |
| `create_world` | sí | Crea una sesión con un mundo y semilla explícita |
| `destroy_world` | sí | Destruye la sesión |
| `spawn_actor` | sí | Añade un vehículo en una posición o un carril |
| `destroy_actor` | sí | Elimina un vehículo |
| `list_actors` | no | Estado de todos los vehículos |
| `inspect_actor` | no | Estado de un vehículo |
| `control_vehicle` | sí | Acelerador, freno, dirección y marcha |
| `advance_simulation` | sí | Avanza un número de ticks y devuelve los eventos |
| `get_world_snapshot` | no | Estado observable completo |
| `run_scenario` | no | Ejecuta un escenario en un mundo temporal |

Todas publican `inputSchema` y `outputSchema`. Los argumentos y el formato de escenario se describen en `docs/CLI_REFERENCE.md`.

Flujo habitual: `get_capabilities`, `create_world`, `spawn_actor`, `control_vehicle`, `advance_simulation`, `get_world_snapshot`, `destroy_world`.

## Errores

- Un rechazo de la aplicación llega como resultado de herramienta con `isError: true` y, en el texto, un objeto `{"code","message","hint"}`. Los códigos son estables dentro de la versión 1 de la API (tabla en `docs/CLI_REFERENCE.md`).
- Una herramienta inexistente produce un error JSON-RPC `-32602`.
- Una línea que supera el máximo se descarta sin cargarla en memoria y se responde con `-32600` cuando se puede recuperar su `id`; la conexión sigue abierta.

## Sesiones, concurrencia y cancelación

- Cada sesión tiene un identificador (`s-1`, `s-2`, …) que no se reutiliza. Un mundo no puede afectar a otro.
- Las sesiones viven en el proceso del servidor y desaparecen al cerrar la conexión.
- Las peticiones se ejecutan de una en una sobre el estado compartido, incluso si pertenecen a sesiones distintas. El orden entre peticiones enviadas sin esperar respuesta no está garantizado.
- `notifications/cancelled` detiene `advance_simulation` y `run_scenario` antes del siguiente tick. En `advance_simulation` los ticks ya completados se conservan.

## Seguridad

- No hay ejecución de código ni de procesos, ni escritura de archivos.
- Con `--root`, se rechazan las rutas absolutas, las que salen del directorio con `..`, los enlaces simbólicos que apuntan fuera y todo lo que no sea un archivo normal. Los mensajes de error no revelan la ruta real del directorio.
- La comprobación de la ruta y la apertura del archivo son dos pasos: no protege frente a un proceso local que pueda escribir dentro del directorio raíz y sustituya enlaces entre ambos. El directorio raíz debe ser de confianza.
- Los límites de recursos son los de `docs/CLI_REFERENCE.md` y los informa `get_capabilities`.
- El número de peticiones pendientes de respuesta no está limitado: un cliente que envíe muchas sin esperar hace crecer la memoria del servidor.
- No hay autenticación: el transporte stdio confía en el proceso que arranca el servidor.

## Limitaciones actuales

Las mismas de la CLI: suelo plano, mapas solo como datos de carriles, un tipo de vehículo, y sin tráfico, sensores, meteorología, repetición ni benchmarks. Tampoco hay recursos ni prompts MCP.
