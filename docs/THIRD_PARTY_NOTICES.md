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

## Pendiente de decisión del propietario

La licencia del código y del contenido propios. Hasta entonces el paquete declara `LicenseRef-CarSym-Unreleased` y que no se concede licencia para redistribuirlo, como ya hacía el mapa incluido.
