# Avisos de terceros

Dependencias directas de ejecución del producto actual (`sim-core`, `sim-map`, `sim-physics`, `sim-api`, `simctl` y `sim-mcp-server`). Versiones y licencias tomadas de `cargo metadata` sobre `Cargo.lock`.

| Crate | Versión | Licencia (SPDX) | Usado por | Repositorio |
|---|---|---|---|---|
| clap | 4.6.10 | MIT OR Apache-2.0 | simctl, sim-mcp-server | https://github.com/clap-rs/clap |
| rapier3d-f64 | 0.36.1 | Apache-2.0 | sim-physics | https://github.com/dimforge/rapier |
| rmcp | 3.12.1 | Apache-2.0 | sim-mcp-server | https://github.com/modelcontextprotocol/rust-sdk |
| roxmltree | 0.21.2 | MIT OR Apache-2.0 | sim-map | https://github.com/RazrFalcon/roxmltree |
| schemars | 1.2.3 | MIT | sim-api, sim-core, sim-map, sim-physics | https://github.com/GREsau/schemars |
| serde | 1.0.229 | MIT OR Apache-2.0 | sim-api, sim-core, sim-map, sim-physics | https://github.com/serde-rs/serde |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | sim-api, simctl, sim-mcp-server | https://github.com/serde-rs/json |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | sim-api, sim-core, sim-map, sim-physics | https://github.com/dtolnay/thiserror |
| tokio | 1.54.1 | MIT | sim-mcp-server | https://github.com/tokio-rs/tokio |

Este documento no incluye las dependencias transitivas ni los textos completos de las licencias. Antes de distribuir binarios hay que generar ambos a partir del árbol completo (`cargo metadata`), incluidos los avisos `NOTICE` que exija Apache-2.0.
