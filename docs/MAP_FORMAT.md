# Formato de paquete de mapa (`schema_version` 1)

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
  "license": "LicenseRef-CarSym-Unreleased",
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

Un campo desconocido o repetido invalida el paquete. Los hashes detectan daños; **no hay firma**, así que no demuestran quién hizo el paquete.

## Validación

Se rechaza, antes de usar nada:

- entradas con ruta (`/`, `\`, `..`), ocultas, repetidas, ausentes o con otro nombre;
- enlaces simbólicos o duros, directorios, dispositivos y cabeceras extendidas;
- entradas con permiso de ejecución;
- cabeceras con suma de control errónea, archivos truncados o datos tras el final;
- un paquete de más de 8 MiB, un manifiesto de más de 64 KiB, un mapa de más de 4 MiB o un `LICENSES` de más de 256 KiB;
- hashes o tamaños que no coinciden;
- un mapa que el importador rechaza, o cuya calzada supera 500 000 triángulos.

## Instalación

Los mapas instalados se guardan en el directorio de datos del usuario, nunca junto al ejecutable:

| Sistema | Directorio |
|---|---|
| Linux | `$XDG_DATA_HOME/carsym/maps` o `~/.local/share/carsym/maps` |
| Windows | `%APPDATA%\carsym\maps` (sin probar) |
| macOS | `~/Library/Application Support/carsym/maps` (sin probar) |

La variable `CARSYM_DATA_DIR` (ruta absoluta) sustituye al directorio `carsym`. CLI, MCP y el juego usan el mismo.

- Se instala escribiendo un archivo temporal, sincronizándolo y renombrándolo: una instalación interrumpida deja la versión anterior.
- Hay una versión por `id`; instalar otra la sustituye, aunque sea más antigua.
- Cada carga vuelve a validar el archivo. Uno dañado aparece en la lista con su error y no se usa.
- Los `id` de los mapas incluidos están reservados.
- No hay desinstalación: se borra el archivo.

## Mapa incluido

`carsym-circuit` va dentro del binario y se construye a partir de `assets/maps/carsym-circuit/`. Es obra propia: un circuito cerrado de unos 630 m con una chicane, subida a 8 m y una intersección en T con un ramal sin salida. Aún no tiene licencia elegida (`LicenseRef-CarSym-Unreleased`).

## Crear un paquete

Un directorio con `manifest.json` (sin `bounds` ni `files`, que se calculan), `map.xodr` y `LICENSES`:

```sh
simctl map pack tests/fixtures/packages/hill hill.carsymmap
simctl map validate hill.carsymmap
simctl map install hill.carsymmap
```
