# Manifiesto de activos

`assets/assets-manifest.json` es el registro, activo por activo, de **de dónde sale** cada fichero que se distribuye o se versiona como activo y **qué sabemos** de su licencia. `ci/check-assets-manifest.sh` lo contrasta con el árbol y **falla el build** si un activo que se distribuye no está liberado.

> Es un registro de lo que sabemos, **no asesoramiento legal**. Lo que no se ha podido comprobar queda como `pending_verification` o `open`, nunca como `cleared`. El manifiesto **no guarda** el texto de ninguna autorización: las autorizaciones escritas (por ejemplo la del equipo de CARLA) se conservan fuera del repositorio y aquí solo se nombran.

## Esquema (`schema_version` 1)

Raíz: `schema_version`, `assets` (ordenado por `asset_id`) y `excluded` (ordenado por `path`). Cualquier clave desconocida, ausente o repetida falla. El fichero debe estar en forma canónica (claves en el orden de la tabla, dos espacios, salto final); `--update-hashes` la escribe.

| Campo | Contenido |
|---|---|
| `asset_id` | Identificador único, `[a-z0-9][a-z0-9._-]*` |
| `kind` | `road_network`, `map_package`, `map_metadata`, `licence_text`, `vehicle_data`, `content_inventory` (resumen de un archivo de origen que no está en el repositorio), `art_extract` (especificación de un paquete de arte extraído de un archivo de origen; ni el paquete ni sus texturas están en el repositorio) |
| `source` | Quién y dónde, con commit o versión fijados |
| `source_sha256` | SHA-256 de la entrada original, o `null` si no se conoce (nunca inventado) |
| `derived_file` | Ruta del fichero en el repositorio |
| `derived_sha256` | SHA-256 de ese fichero; el comprobador lo recalcula |
| `licence` | Expresión estilo SPDX (`MIT AND CC-BY-4.0`, `ODbL-1.0`) |
| `attribution` | Texto de reconocimiento exigido |
| `third_party_content` | `none_in_package`, `identifiers_only` (solo identificadores de terceros, p. ej. ids de blueprint, sin mallas ni texturas), `present_licensed`, `unknown`, `yes_trademarks` (marcas de terceros presentes; exige `restricted` y no distribuido) |
| `redistribution` | `cleared`, `attribution_required`, `restricted`, `pending_verification` |
| `evidence` | **Nombre** corto de la prueba (por ejemplo "written authorization from the CARLA team, two replies; kept outside the repository"). Nunca una cita ni un fragmento de carta |
| `status` | `documented` (respaldado por la documentación del repositorio) u `open` (queda un punto sin resolver) |
| `ships_in_distribution` | `true` si el activo va en el paquete o en un binario |

`excluded` lista ficheros de `assets/` que no son activos (por ejemplo los `ATTRIBUTION.md`), con su razón.

## Estados

- `cleared`: obra propia o con licencia que permite redistribuir sin condiciones más allá de la licencia; exige `status: documented`.
- `attribution_required`: se puede redistribuir cumpliendo la atribución o condiciones de la licencia (CC-BY, ODbL con share-alike, etc.).
- `restricted`: no se puede redistribuir. Sirve para versionar algo sin publicarlo.
- `pending_verification`: no se ha podido comprobar; exige `status: open`.

## Cómo se añade un activo

1. Añadir el fichero y, si procede, su `ATTRIBUTION.md`.
2. Añadir un registro a `assets` (en orden de `asset_id`) con `derived_sha256` a ceros y todos los campos. Si algo no se sabe: `source_sha256: null`, `third_party_content: unknown`, `redistribution: pending_verification`, `status: open`.
3. `ci/check-assets-manifest.sh --update-hashes` escribe los hashes y la forma canónica; revisar el diff.
4. `ci/check-assets-manifest.sh` debe pasar. Un fichero que no es un activo va en `excluded` con razón.

## Cómo funciona la barrera

`ci/check-assets-manifest.sh` (Python 3, solo lee ficheros) falla si:

1. el JSON no cumple el esquema;
2. el SHA-256 de un `derived_file` no coincide con el fichero;
3. un fichero de `assets/` no tiene registro ni exclusión;
4. lo que se distribuye no coincide con los registros. El inventario sale de dos sitios: los directorios que `ci/package-linux.sh` empaqueta con `map pack` (hoy `assets/maps/carsym-circuit` y `tests/fixtures/packages/hill`) y los ficheros de `assets/` incrustados con `include_str!`/`include_bytes!` en `crates/*/src` o `apps/*/src` (el catálogo de vehículos). Cada uno necesita registro con `ships_in_distribution: true`, y todo registro que dice distribuirse debe estar en ese inventario;
5. un registro con `ships_in_distribution: true` es `restricted` o `pending_verification`, o tiene `third_party_content: unknown`;
6. algún texto del manifiesto parece citar una carta (saludos, despedidas, "wrote:" y los nombres de la propia correspondencia de CARLA);
7. un campo legible (`asset_id`, `kind`, `licence`, `attribution`, `third_party_content`, `evidence`, razones de exclusión) nombra una marca o modelo de vehículo. La lista es la `BRANDS` de `crates/sim-assets/tests/catalogue.rs`, leída de ahí para no duplicarla (`source` puede nombrar ids de blueprint de CARLA).
8. un registro con `third_party_content: yes_trademarks` no es `restricted` o `ships_in_distribution` no es `false`;
9. existe un fichero `vehicles*.carsymart` fuera de `data/raw/` (cualquier carpeta de exportación, `apps/godot-project`, `dist/`), un preset de exportación lo incluye o `ci/package-linux.sh` lo nombra (arte de vehículos completo, solo uso local: `docs/ART_PACKAGE.md`).

Se ejecuta en `ci/check.sh` (con `--self-test`, que corre los tests negativos de `tests/assets-manifest/`) y al principio de `ci/package-linux.sh`, así que un paquete público no se construye con un activo sin liberar. `ci/dist-smoke.sh` comprueba el paquete ya construido y no se ha tocado.

## Límites

- Es un registro de lo que sabemos; no certifica nada y no es asesoramiento legal.
- El manifiesto no guarda los textos de las autorizaciones: `evidence` solo las nombra, y no se puede comprobar desde el repositorio que existan.
- Procedencia desconocida se queda pendiente. `source_sha256` es `null` en `eixample-package` (el extracto de OSM no se versiona) y en las obras propias (no hay entrada).
- `carla-vehicles` lleva `status: open` y `third_party_content: identifiers_only`: los nombres de marca no se redistribuyen, pero `provenance` conserva ids de blueprint de CARLA que contienen nombres de fabricante, y no se ha verificado cómo afecta eso a marcas registradas. Los números de medidas, masa y distancia entre ejes tampoco se han contrastado con la versión 0.9.15.
- `town05-package` (1.1.0) lleva `map.objects.json` dentro del `.carsymmap`: el manifiesto lo cubre con el hash del paquete entero, no lo registra aparte; solo contiene datos neutros (`docs/MAP_FORMAT.md`).
- `town05-package` parte de una copia de `Town05` de ScenarioRunner no verificada idéntica a la de CARLA 0.9.15.
- El comprobador compara ficheros, no el contenido del paquete ya construido: un `.carsymmap` empaquetado se vigila por sus ficheros de origen. Un activo distribuido por un mecanismo que el comprobador no ve (otro script, otra macro) no se detecta.
- `synthetic-grid.carsymmap` (raíz, sin versionar, obra propia generada por `ci/make-synthetic-grid.sh`) no está en `assets/` ni se distribuye: el comprobador no lo mira.
