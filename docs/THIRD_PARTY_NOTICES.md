# Avisos de terceros

Dependencias directas de ejecución del producto actual (`sim-core`, `sim-map`, `sim-physics`, `sim-assets`, `sim-replay`, `sim-api`, `simctl`, `sim-mcp-server` y `godot-bridge`). Versiones y licencias tomadas de `cargo metadata` sobre `Cargo.lock`.

| Crate | Versión | Licencia (SPDX) | Usado por | Repositorio |
|---|---|---|---|---|
| clap | 4.6.10 | MIT OR Apache-2.0 | simctl, sim-mcp-server | https://github.com/clap-rs/clap |
| godot (gdext) | 0.5.6 | MPL-2.0 | godot-bridge | https://github.com/godot-rust/gdext |
| rapier3d-f64 | 0.36.1 | Apache-2.0 | sim-physics | https://github.com/dimforge/rapier |
| rmcp | 3.12.1 | Apache-2.0 | sim-mcp-server | https://github.com/modelcontextprotocol/rust-sdk |
| roxmltree | 0.21.2 | MIT OR Apache-2.0 | sim-map | https://github.com/RazrFalcon/roxmltree |
| schemars | 1.2.3 | MIT | sim-api, sim-assets, sim-core, sim-map, sim-physics, sim-replay | https://github.com/GREsau/schemars |
| serde | 1.0.229 | MIT OR Apache-2.0 | sim-api, sim-assets, sim-core, sim-map, sim-physics, sim-replay | https://github.com/serde-rs/serde |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | sim-api, sim-assets, sim-replay, simctl, sim-mcp-server, godot-bridge | https://github.com/serde-rs/json |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | sim-api, sim-assets, sim-replay | https://github.com/RustCrypto/hashes |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | sim-api, sim-assets, sim-core, sim-map, sim-physics, sim-replay | https://github.com/dtolnay/thiserror |
| tokio | 1.54.1 | MIT | sim-mcp-server | https://github.com/tokio-rs/tokio |
| tokio-util | 0.7.20 | MIT | sim-mcp-server | https://github.com/tokio-rs/tokio |

## Contenido

`carsym-circuit`, el mapa incluido (`assets/maps/carsym-circuit/`), es obra propia y no deriva de CARLA ni de terceros. El propietario aún no ha elegido licencia para el código ni el contenido propios.

## Datos de OpenStreetMap (mapa del Eixample)

El importador `osm2xodr` (`apps/osm2xodr`, herramienta offline, no incluida en el juego) convierte extractos de OpenStreetMap. Un mapa generado con él es una base de datos derivada bajo **ODbL 1.0** ("© OpenStreetMap contributors", <https://opendatacommons.org/licenses/odbl/1-0/>); el share-alike afecta solo a ese mapa, no al código. Vive aparte en `assets/maps/eixample/` con su `ATTRIBUTION.md` y **no se incluye en el binario ni en el paquete de distribución**. Desde H2-10 el repositorio contiene un mapa derivado: `assets/maps/eixample/eixample.carsymmap` (ODbL 1.0, "© OpenStreetMap contributors", instantánea de Cataluña de Geofabrik del 2026-12-10 recortada a unas 4x4 manzanas del Eixample, solo carreteras; cambios y fuente en su `ATTRIBUTION.md`). El share-alike afecta a ese fichero y a las bases de datos derivadas de él, no al código MIT; si la distribución lo incluyera en el futuro, debe llevar el texto de la ODbL y esta atribución. El importador no añade dependencias nuevas (`roxmltree`, `serde_json`, `sim-assets`, `sim-map`, `thiserror`) y no entra en el inventario de distribución. Los fixtures de prueba son obra propia (MIT). Ver `docs/OSM_IMPORT.md` y `docs/DATA_LICENSES.md`.

## Ciudad 3D (H3-14, H3-15; solo local, no se distribuye)

OSM2World (MIT, <https://github.com/tordanik/OSM2World>, © 2010-2026 OSM2World contributors) genera mallas desde OpenStreetMap (ODbL 1.0, © OpenStreetMap contributors); es una herramienta offline que no se redistribuye. Las texturas del estilo `cc0` son de ambientCG (CC0 1.0, <https://ambientcg.com>). El estilo `local-carla` usa texturas de CARLA Simulator, CVC/UAB (<https://carla.org>), solo uso personal local: no se distribuyen. El nodo de Godot (`city_visuals.gd`, "Edificios de OSM (experimental)") carga el glb solo si existe en la máquina; el crédito va en la pantalla de créditos y en el log, nunca en el HUD. Ver `docs/CITY_VISUALS.md`.

## Mapas de CARLA (H3)

Los mapas derivados de CARLA (<https://carla.org>, versión 0.9.15, contenido `20231108_c5101a5`) se convierten con autorización escrita del equipo del proyecto CARLA (CVC/UAB), que cubre convertir, portar y redistribuir sus mapas y activos con reconocimiento de CARLA; el material de terceros sigue bajo su propia licencia. Licencias publicadas por CARLA: código MIT, activos específicos CC-BY. Marcas de vehículos y contenido de Unreal Engine son de terceros y no se redistribuyen. Los mapas viven aparte, con su `ATTRIBUTION.md`, y no entran en el binario ni en el paquete de distribución. Ver `docs/DATA_LICENSES.md` (sección 6) y `docs/CARLA_IMPORT.md`.

## Catálogo de vehículos de CARLA (H3-5)

`assets/vehicles/carla-vehicles.json` es un catálogo solo de datos (medidas, masa, clase y el id del blueprint de CARLA como procedencia) con nombres genéricos, hecho con medidas del repositorio de CARLA (<https://carla.org>, código MIT, activos propios CC-BY) y con la autorización escrita del equipo del proyecto CARLA (CVC/UAB) para sus activos. No lleva mallas, texturas ni logotipos, y los nombres de marca y modelo, de terceros, no se redistribuyen. Reconocimiento: "CARLA Simulator, CVC/UAB, <https://carla.org>". A diferencia de los mapas, este archivo va dentro del binario. Ver `docs/VEHICLE_CATALOGUE.md`.

## Interfaz gráfica

- `godot` (gdext) es MPL-2.0, copyleft a nivel de fichero. Se usa sin modificar desde crates.io. La distribución incluye el texto de la MPL-2.0 e indica dónde obtener el código fuente de las versiones usadas; si se modifica algún fichero de gdext, esos ficheros deben publicarse bajo MPL-2.0.
- El juego se ejecuta sobre Godot Engine 4.7 (MIT, https://godotengine.org/license/). El repositorio no incluye el motor; la distribución sí, como plantilla de exportación oficial 4.7.2, con su aviso y los de sus componentes.

## Distribución Linux

La tabla de arriba solo recoge las dependencias directas. El árbol completo y los textos se generan en cada empaquetado (`ci/package-linux.sh`, con `cargo tree` sobre los tres binarios) y van dentro del paquete:

| Fichero | Contenido |
|---|---|
| `licenses/AVISOS.md` | Todas las crates, versión, licencia y en qué binario se enlazan |
| `licenses/crates/` | Ficheros de licencia y `NOTICE` publicados por cada crate |
| `licenses/common/` | Textos de Apache-2.0 y MPL-2.0 para las crates que no publican fichero |
| `licenses/godot/COPYRIGHT.txt` | Godot y sus componentes de terceros |
| `licenses/rust-std/` | Biblioteca estándar de Rust, enlazada estáticamente |
| `sbom.cdx.json` | Inventario CycloneDX 1.5 con hashes de las crates y de la plantilla |

Estado el 2026-12-08 (versión 0.1.0): 125 crates de terceros, 8 de ellas bajo MPL-2.0 (todas de godot-rust) y el resto permisivas (Apache-2.0, MIT, Zlib, Unlicense, Unicode-3.0). El empaquetado falla ante una crate sin licencia, con una licencia fuera de esa lista, o enlazada y sin texto que incluir.

- Ninguna crate tiene licencia ausente o incompatible.
- Sin fichero de licencia publicado, cubiertas con los textos comunes: `godot`, `godot-cell`, `godot-core`, `godot-ffi`, `godot-macros`, `parry3d-f64`, `rapier3d-f64`, `profiling`, `profiling-procmacros`, `rstar` y otras que solo se usan al compilar.
- `nanoserde-derive` 0.2.1 (MIT) no publica el texto; solo se ejecuta al compilar y no se distribuye.
- La lista de componentes de Godot se obtiene del editor de la misma versión (4.7.2, compilación de Arch Linux), porque la plantilla oficial no ejecuta scripts externos.
- Esta es una comprobación automática de identificadores SPDX, no una revisión legal.

## Prototipo P2P (fuera del paquete)

`sim-net` y `p2p-demo` no forman parte de ningún binario empaquetado (ver `docs/P2P_PROTOTYPE.md`) y sus dependencias no entran en el inventario de arriba. Si algún día entraran, el empaquetado fallaría hasta que se amplíe a propósito la política de licencias, como se explica abajo. Versiones de `Cargo.lock` del 2026-12-10:

| Crate | Versión | Licencia (SPDX) | Usado por | Repositorio |
|---|---|---|---|---|
| iroh | 1.6.0 | MIT OR Apache-2.0 | sim-net | https://github.com/n0-computer/iroh |
| iroh-tickets | 1.0.0 | MIT OR Apache-2.0 | sim-net | https://github.com/n0-computer/iroh-tickets |
| bytes | 1 | MIT | sim-net | https://github.com/tokio-rs/bytes |

Árbol completo: 181 crates de terceros que solo enlaza el prototipo (los demás son los del producto). Resumen por licencia de esas 181:

| Licencia (SPDX) | Crates | Ejemplos |
|---|---|---|
| MIT OR Apache-2.0 (y las variantes `Apache-2.0 OR MIT` y `MIT/Apache-2.0`) | 99 | aead, aes, base64, rustls-pki-types |
| MIT | 40 | data-encoding, cordyceps, convert_case |
| Unicode-3.0 | 18 | icu_* |
| Apache-2.0 | 2 | backon, sync_wrapper |
| **BSD-3-Clause** | 4 | curve25519-dalek, ed25519-dalek, sha1_smol, subtle |
| **ISC** | 2 | rustls-webpki, untrusted |
| **Apache-2.0 AND ISC** | 1 | ring 0.17.14 |
| **BSD-2-Clause** | 1 | spez |
| **CDLA-Permissive-2.0** | 1 | webpki-roots (datos de las CA de Mozilla) |
| Opciones que incluyen una permisiva (`Apache-2.0 OR ISC OR MIT`, `BSD-3-Clause OR MIT OR Apache-2.0`, `CC0-1.0 OR Apache-2.0`, `Apache-2.0 OR BSL-1.0`, …) y `Zlib` | 13 | rustls, num_enum, blake3, ryu, zerocopy, slotmap |

- **Ninguna crate tiene licencia ausente ni copyleft** (no hay GPL, LGPL ni MPL en el árbol de red). Todo es permisivo.
- **Fuera de la política actual de `ci/dist-inventory.py`** (`Apache-2.0`, `MIT`, `Zlib`, `Unlicense`, `Unicode-3.0`): `BSD-3-Clause`, `BSD-2-Clause`, `ISC`, `Apache-2.0 AND ISC` (ring) y `CDLA-Permissive-2.0`. Son permisivas pero exigen conservar el aviso; antes de llevar la red al paquete hay que aceptarlas por escrito, ampliar la política y comprobar que cada crate publica su texto (no se ha hecho: las licencias se leyeron de `cargo metadata`, no se revisaron los ficheros).
- `ring` combina `Apache-2.0 AND ISC` y su fichero de licencia cita además código derivado de BoringSSL/OpenSSL; no se ha revisado a fondo.
- Es una comprobación automática de identificadores SPDX, no una revisión legal.

## Licencia del proyecto

El código y el contenido propios se publican bajo la licencia MIT (`MIT`, véase `LICENSE`), como ya declaraba el mapa incluido.
