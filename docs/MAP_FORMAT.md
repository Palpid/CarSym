# Formato de paquete de mapa (`schema_version` 1 y 2)

Un mapa es **un solo archivo** `*.carsymmap`. Lo valida e instala `crates/sim-assets`, sin conexión y sin ejecutar nada de su contenido.

## Contenedor

Un archivo tar `ustar` POSIX **sin compresión** con exactamente tres entradas en la raíz:

| Entrada | Contenido |
|---|---|
| `manifest.json` | Identidad, procedencia, límites, puntos de aparición y hashes |
| `map.xodr` | Mapa OpenDRIVE (ver las reglas de importación en `docs/CLI_REFERENCE.md`) |
| `LICENSES` | Textos de licencia y atribución |

Se eligió un archivo único frente a un directorio porque se copia y se selecciona como una pieza, y porque sustituirlo al instalar es un único `rename` atómico. Se eligió `ustar` sin compresión porque se puede inspeccionar con `tar -tvf`, nada se expande al leerlo y no exige dependencias nuevas. A cambio, los paquetes ocupan más y los recursos binarios (sectores, texturas, previsualización) requerirán otra `schema_version`.

## `manifest.json`

```json
{
  "id": "hill-junction",
  "version": "1.0.0",
  "schema_version": 1,
  "source_commit": "none: original test fixture",
  "license": "MIT",
  "attribution": "CarSym project",
  "min_app_version": "0.1.0",
  "bounds": { "min": [0.0, -4.0, 0.0], "max": [100.0, 50.0, 4.8] },
  "spawn_points": [{ "name": "salida", "road": "1", "section": 0, "lane": -1, "s": 5.0 }],
  "files": [
    { "path": "map.xodr", "bytes": 5120, "sha256": "…" },
    { "path": "LICENSES", "bytes": 73, "sha256": "…" }
  ]
}
```

| Campo | Regla |
|---|---|
| `id` | 1 a 64 letras minúsculas, cifras o guiones; empieza por letra o cifra. Es el nombre del archivo instalado |
| `version`, `min_app_version` | `mayor.menor.parche`. Se rechaza un paquete que pida una aplicación posterior |
| `source_commit`, `license`, `attribution` | Texto no vacío de 500 bytes como máximo |
| `bounds` | Caja de la malla de calzada, en metros; se comprueba contra el mapa (tolerancia 0,05 m) |
| `spawn_points` | De 1 a 64, nombres únicos; cada uno debe caer sobre un carril de conducción |
| `files` | Tamaño y SHA-256 en minúsculas de `map.xodr` y `LICENSES` |
| `barriers` | Opcional, solo con `schema_version` 2: barreras de seguridad |
| `obstacles` | Opcional, solo con `schema_version` 2: otros objetos fijos |

Un campo desconocido o repetido invalida el paquete. Los hashes detectan daños; **no hay firma**, así que no demuestran quién hizo el paquete.

## Barreras y obstáculos (`schema_version` 2)

Se declaran en coordenadas de carretera. El núcleo las convierte en cajas, que son a la vez la geometría de colisión y lo que dibuja el juego (`get_obstacles`).

```json
"barriers": [{ "road": "5", "s_start": 0.0, "s_end": 163.7, "t": -6.2, "height": 1.2, "width": 0.4 }],
"obstacles": [{ "road": "1", "s": 35.0, "t": -6.0, "length": 1.0, "width": 1.0, "height": 1.0 }]
```

- `t` son metros a la izquierda de la línea de referencia, hasta el centro del objeto (máximo 200).
- Una barrera se parte en tramos rectos de 3 m como máximo que siguen la elevación; sus extremos se solapan y bajan 0,3 m bajo la calzada. Los tramos de una misma barrera van marcados como unidos (`joined`): la física ignora los contactos que empujan sobre las caras de extremo compartidas, de modo que un coche que roza la barrera desliza por ella sin engancharse en las juntas. La geometría dibujada y la de colisión siguen siendo las mismas cajas.
- Tamaños entre 0 (excluido) y 50 m. El tramo `s_start`–`s_end` y el punto `s` deben estar dentro de la carretera.
- Un mapa admite 2 048 cajas en total (`max_map_boxes`).
- Las versiones de la aplicación que solo conocen `schema_version` 1 rechazan estos paquetes como no soportados.

## Validación

Se rechaza, antes de usar nada:

- entradas con ruta (`/`, `\`, `..`), ocultas, repetidas, ausentes o con otro nombre;
- enlaces simbólicos o duros, directorios, dispositivos y cabeceras extendidas;
- entradas con permiso de ejecución;
- cabeceras con suma de control errónea, archivos truncados o datos tras el final;
- un paquete de más de 32 MiB, un manifiesto de más de 64 KiB, un mapa de más de 16 MiB o un `LICENSES` de más de 256 KiB;
- hashes o tamaños que no coinciden;
- un mapa que el importador rechaza, sin carreteras, o cuya calzada supera 500 000 triángulos;
- barreras u obstáculos fuera de la carretera, de tamaño no válido o por encima del límite de cajas;
- un `id` que sea un nombre de dispositivo de Windows (`con`, `prn`, `aux`, `nul`, `com0`–`com9`, `lpt0`–`lpt9`).

El listado (`list_maps`, el menú del juego) es deliberadamente barato: comprueba el contenedor, el manifiesto y los hashes, pero no importa el mapa. Un mapa listado puede rechazarse al cargarlo; cada carga lo valida por completo.

## Límites de tamaño (cambio de H3)

| Límite | Antes | Ahora |
|---|---|---|
| Paquete | 8 MiB | 32 MiB |
| `map.xodr` | 4 MiB | 16 MiB |
| Manifiesto, `LICENSES`, nodos XML (200 000), atributos (1 000 000), triángulos (500 000) | sin cambios | sin cambios |

Motivo: el `Town05` oficial de CARLA ocupa 4,65 MB y no cabía (`docs/CARLA_IMPORT.md`). Se decidió reducir el `.xodr` al empaquetar **y** subir el tope con moderación (4x en el mapa, 4x en el paquete: un mapa de 16 MiB sigue cabiendo en memoria sin sorpresas y el resto de topes, que acotan el trabajo real, no cambian). La validación sigue rechazando todo lo que pase de ahí: los tests fijan los valores y comprueban que un mapa de exactamente 16 MiB se acepta y que uno de un byte más se rechaza con `limit_exceeded`.

Un mapa enviado **en línea** (MCP, línea de petición de la CLI) sigue acotado por la línea de petición de 8 MiB, que no cambia: los mapas y paquetes de más de 8 MiB solo entran como archivo (`--root` en MCP, ruta en la CLI).

**`schema_version` no sube.** La versión describe la **estructura** del paquete (entradas, campos del manifiesto, qué significan), y eso no cambia: un paquete de `schema_version` 1 o 2 válido antes sigue siéndolo con los límites nuevos, byte a byte, y un lector con los límites nuevos acepta todo lo que aceptaba el anterior (los límites solo se ensanchan). Subirla rechazaría sin motivo a lectores que entienden el formato. Coste asumido: un paquete de más de 4 MiB en un mapa que lo lee una aplicación anterior se rechaza con `limit_exceeded` («bytes in map.xodr»), que es un error claro y no un malentendido del formato.

## Instalación

Los mapas instalados se guardan en el directorio de datos del usuario, nunca junto al ejecutable:

| Sistema | Directorio |
|---|---|
| Linux | `$XDG_DATA_HOME/carsym/maps` o `~/.local/share/carsym/maps` |
| Windows | `%APPDATA%\carsym\maps` (sin probar) |
| macOS | `~/Library/Application Support/carsym/maps` (sin probar) |

La variable `CARSYM_DATA_DIR` (ruta absoluta) sustituye al directorio `carsym`. CLI, MCP y el juego usan el mismo.

- Se instala escribiendo un archivo temporal, sincronizándolo y renombrándolo: una instalación interrumpida deja la versión anterior. La siguiente instalación borra los temporales `.partial` abandonados hace más de una hora.
- Hay una versión por `id`; instalar otra la sustituye, aunque sea más antigua.
- Cada carga vuelve a validar el archivo. Uno dañado aparece en la lista con su error o se rechaza al cargarlo, y no se usa.
- Los `id` de los mapas incluidos están reservados.
- No hay desinstalación: se borra el archivo.

## Mapa incluido

`carsym-circuit` va dentro del binario y se construye a partir de `assets/maps/carsym-circuit/`. Es obra propia: un circuito cerrado de unos 630 m con una chicane, subida a 8 m y una intersección en T con un ramal sin salida. Desde su versión 1.1.0 tiene barreras a ambos lados de los tramos elevados (carreteras 4, 5 y 6, que incluyen sus curvas) y cinco obstáculos sobre aceras y aparcamiento, fuera de la trazada. Se distribuye con la licencia del proyecto (`MIT`).

## Crear un paquete

Un directorio con `manifest.json` (sin `bounds` ni `files`, que se calculan), `map.xodr` y `LICENSES`:

```sh
simctl map pack tests/fixtures/packages/hill hill.carsymmap
simctl map validate hill.carsymmap
simctl map install hill.carsymmap
```

## Mapas generados desde OpenStreetMap

`osm2xodr` (`docs/OSM_IMPORT.md`) produce un `.xodr` y un `.carsymmap` de `schema_version` 2 sin barreras ni obstáculos. Es una herramienta offline; el mapa que genera (Eixample) no va dentro del binario y tiene su propia licencia (ODbL, `assets/maps/eixample/ATTRIBUTION.md`).

## Mapas de CARLA

`carla2carsymmap` (`docs/CARLA_IMPORT.md`) empaqueta un `.xodr` de CARLA como `.carsymmap` de `schema_version` 2 (sin barreras ni obstáculos): minifica el XML, añade puntos de aparición y escribe el reconocimiento de CARLA en `LICENSES`. El mapa que genera (`town05`, 2,4 MB) no va dentro del binario y tiene su propia licencia y atribución (`assets/maps/town05/ATTRIBUTION.md`).
