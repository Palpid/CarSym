# Formato de paquete de mapa (`schema_version` 1 y 2)

Un mapa es **un solo archivo** `*.carsymmap`. Lo valida e instala `crates/sim-assets`, sin conexión y sin ejecutar nada de su contenido.

## Contenedor

Un archivo tar `ustar` POSIX **sin compresión** con tres entradas obligatorias en la raíz y una opcional:

| Entrada | Contenido |
|---|---|
| `manifest.json` | Identidad, procedencia, límites, puntos de aparición y hashes |
| `map.xodr` | Mapa OpenDRIVE (ver las reglas de importación en `docs/CLI_REFERENCE.md`) |
| `LICENSES` | Textos de licencia y atribución |
| `map.objects.json` | Opcional, siempre la última: señales y objetos de calzada como datos neutros (ver más abajo) |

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
| `files` | Tamaño y SHA-256 en minúsculas de `map.xodr` y `LICENSES`, y de `map.objects.json` si el paquete lo lleva (la entrada y su declaración van juntas o no van) |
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

## Señales y objetos (`map.objects.json`, H3-8)

Entrada **opcional** de un paquete `schema_version` 2 (también se lee en uno de 1). Lleva las señales (`<signal>`), referencias a señales (`<signalReference>`), controladores (`<controller>`) y objetos de calzada (`<object>`) del OpenDRIVE como datos neutros. Un paquete sin ella es byte a byte el de antes (`eixample`, `carsym-circuit`); un conjunto vacío no añade la entrada. Se declara en `files` como cualquier otro fichero, así que el hash la cubre.

```json
{ "format": 1,
  "signals": [{ "id": "sg0", "source_id": 2415, "road": "45", "s": 69.4, "t": 9.3, "z_offset": -0.5, "heading": 3.14,
                "facing": "forward", "dynamic": true, "kind": "traffic_light", "type": "1000001", "subtype": "-1",
                "country": "OpenDRIVE", "value": -1.0 }],
  "signal_references": [{ "signal": "sg0", "road": "95", "s": 3.8, "t": 0.0, "facing": "forward", "turn": "left" }],
  "controllers": [{ "id": "ct0", "sequence": 2, "signals": ["sg0"] }],
  "objects": [{ "id": "ob0", "road": "5", "s": 7.8, "t": -3.5, "z_offset": 0.0, "heading": -1.56, "facing": "backward",
                "kind": "stop_line", "length": 6.9, "width": 0.0 }] }
```

- **Qué se conserva:** posición en coordenadas de carretera (`s`, `t`, altura, rumbo), a qué lado mira (`facing`: `forward` es `+`, `backward` es `-`, `both` es `none`), si cambia de estado (`dynamic`), un tipo enumerado (`kind`: `traffic_light`, `stop`, `yield`, `other` en señales; `crosswalk`, `stop_line`, `road_marking`, `sign_post`, `other` en objetos), los códigos `type`, `subtype` y `country` (hasta 16 bytes de letras, cifras y `.-_`), `value`, tamaños (`length`, `width`, `height`, `radius`), la agrupación en controladores y, de todo el `userData`, una sola clave en una lista blanca: `turnRelation` (`left`, `right`, `straight`) de una referencia.
- **Qué no se conserva, a propósito:** nombres (`name`), textos (`text`), GUID, `gateId` y cualquier otro `userData`. Pueden nombrar activos de Unreal o productos de terceros (`docs/DATA_LICENSES.md`, sección 6). Los ids son **generados** (`sg0`.., `ct0`.., `ob0`..) en orden de carretera, `s`, `t`; el número del origen se guarda como `source_id` solo si es un entero corto. El conversor además quita del `map.xodr` del paquete los `userData` y los `name` y `text` de señales, objetos y controladores.
- **Qué significa un controlador:** `sequence` ordena las fases de un cruce. Un controlador gobierna la carretera donde están sus señales y toda carretera que tenga una referencia a ellas (`docs/TRAFFIC_MODEL.md`, `docs/CARLA_IMPORT.md`).
- **Límites (se rechazan con error tipado, sin pánico):** 4 096 señales, 16 384 referencias, 4 096 controladores (256 señales cada uno), 16 384 objetos, 4 MiB de entrada (`max_objects_bytes`); cada elemento debe estar sobre una carretera existente, con `s` dentro de ella, números finitos y de magnitud acotada, ids únicos y generados, referencias y controles que apunten a una señal existente, y `format` 1. Un campo desconocido invalida el fichero.
- **Orden y reproducibilidad:** el orden es estable y el JSON se escribe igual siempre: dos construcciones dan el mismo paquete.
- **Compatibilidad, con una salvedad que hay que decir:** `schema_version` **no sube**. Los lectores nuevos aceptan paquetes con y sin la entrada. Un lector **anterior** a este cambio **rechaza** un paquete que la lleve (`package entry `map.objects.json` is not part of a map package`, el mismo error claro que da cualquier entrada desconocida), porque su contenedor exige exactamente tres entradas y su manifiesto exactamente dos `files`; no puede ignorarla sin cambiar esos lectores, que ya están publicados. Por eso solo el `town05` regenerado la lleva, y `eixample` y `carsym-circuit` no cambian.
- **Sin efecto si no se pide:** `LaneGraph::from_xodr` sigue sin mirar señales ni objetos; los lee `sim_map::read_objects` (solo el conversor) y los acopla `LaneGraph::with_objects` al cargar el paquete. Un `.xodr` suelto, en línea o por ruta, se comporta como antes.
- **Quién los usa:** el tráfico (semáforos con carriles y fases del mapa, etiquetados `plan_source: "map"`, el resto `synthetic`) y el resumen del mapa (`summary.objects`: recuentos). Ni el juego ni MCP exponen aún los objetos uno a uno.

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
- un `map.objects.json` sin declarar en `files` (o declarado y ausente), con otro hash, que no sea JSON del formato, con campos desconocidos, sobre carreteras que no existen o por encima de sus límites;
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

`carla2carsymmap` (`docs/CARLA_IMPORT.md`) empaqueta un `.xodr` de CARLA como `.carsymmap` de `schema_version` 2 (sin barreras ni obstáculos): minifica el XML y quita sus datos de autoría, añade puntos de aparición, guarda las señales y objetos como `map.objects.json` y escribe el reconocimiento de CARLA en `LICENSES`. El mapa que genera (`town05` 1.1.0, 2,0 MB, con `map.objects.json`) no va dentro del binario y tiene su propia licencia y atribución (`assets/maps/town05/ATTRIBUTION.md`).
