# Avisos de terceros

Dependencias directas de ejecución del producto actual (`sim-core`, `sim-map`, `sim-physics`, `sim-assets`, `sim-api`, `simctl`, `sim-mcp-server` y `godot-bridge`). Versiones y licencias tomadas de `cargo metadata` sobre `Cargo.lock`.

| Crate | Versión | Licencia (SPDX) | Usado por | Repositorio |
|---|---|---|---|---|
| clap | 4.6.10 | MIT OR Apache-2.0 | simctl, sim-mcp-server | https://github.com/clap-rs/clap |
| godot (gdext) | 0.5.6 | MPL-2.0 | godot-bridge | https://github.com/godot-rust/gdext |
| rapier3d-f64 | 0.36.1 | Apache-2.0 | sim-physics | https://github.com/dimforge/rapier |
| rmcp | 3.12.1 | Apache-2.0 | sim-mcp-server | https://github.com/modelcontextprotocol/rust-sdk |
| roxmltree | 0.21.2 | MIT OR Apache-2.0 | sim-map | https://github.com/RazrFalcon/roxmltree |
| schemars | 1.2.3 | MIT | sim-api, sim-assets, sim-core, sim-map, sim-physics | https://github.com/GREsau/schemars |
| serde | 1.0.229 | MIT OR Apache-2.0 | sim-api, sim-assets, sim-core, sim-map, sim-physics | https://github.com/serde-rs/serde |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | sim-api, sim-assets, simctl, sim-mcp-server, godot-bridge | https://github.com/serde-rs/json |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | sim-assets | https://github.com/RustCrypto/hashes |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | sim-api, sim-assets, sim-core, sim-map, sim-physics | https://github.com/dtolnay/thiserror |
| tokio | 1.54.1 | MIT | sim-mcp-server | https://github.com/tokio-rs/tokio |
| tokio-util | 0.7.20 | MIT | sim-mcp-server | https://github.com/tokio-rs/tokio |

## Contenido

`carsym-circuit`, el mapa incluido (`assets/maps/carsym-circuit/`), es obra propia y no deriva de CARLA ni de terceros. El propietario aún no ha elegido licencia para el código ni el contenido propios.

## Interfaz gráfica

- `godot` (gdext) es MPL-2.0, copyleft a nivel de fichero. Se usa sin modificar desde crates.io. Al distribuir la biblioteca `godot-bridge` hay que incluir el texto de la MPL-2.0 e indicar dónde obtener el código fuente de esa versión; si se modifica algún fichero de gdext, esos ficheros deben publicarse bajo MPL-2.0.
- El juego se ejecuta sobre Godot Engine 4.7 (MIT, https://godotengine.org/license/). El repositorio no incluye el motor; una exportación sí lo incluirá y necesitará su aviso y los de sus componentes.

Este documento no incluye las dependencias transitivas ni los textos completos de las licencias. Antes de distribuir binarios hay que generar ambos a partir del árbol completo (`cargo metadata`), incluidos los avisos `NOTICE` que exija Apache-2.0.
