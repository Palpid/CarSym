# CarSym

Simulador de conducción con núcleo en Rust (autoritativo), Rapier como motor físico y Godot solo como capa de presentación. El servidor y las interfaces CLI y MCP funcionan sin Godot. Reglas del proyecto: `AGENTS.md`. Licencia: `LICENSE` (MIT).

## Probar la demo en Godot

```sh
ci/build-godot-bridge.sh debug linux      # compila la extensión
godot --path apps/godot-project           # Godot 4.7
```

| Control | Efecto |
|---|---|
| W/S/A/D o flechas, E, C | conducir, marcha atrás, cámara |
| R / Esc | reiniciar / menú |
| G | guardar la grabación (el menú reproduce las guardadas) |
| T | tráfico y semáforos sintéticos (reinicia el recorrido, sin grabación) |
| `[` `]` | 10 coches menos o más (1 a 256) |

El HUD al conducir es una línea (velocidad, marcha, choques) y, con tráfico, otra con los coches y el aviso de que los planes de semáforos son inventados; F1 muestra la ayuda y el detalle (modo de semáforos `synthetic`, hora y demanda). El reconocimiento a CARLA y CVC/UAB, a los colaboradores de OpenStreetMap y los demás avisos están en la pantalla «Créditos» del menú y en `docs/THIRD_PARTY_NOTICES.md`. Para ver tráfico en un mapa grande, genere la rejilla sintética 4x4 (obra propia, MIT, no es OSM) con `ci/make-synthetic-grid.sh` e instálela desde el menú: `docs/OSM_IMPORT.md`. También hay un mapa real de unas 4x4 manzanas del Eixample derivado de OpenStreetMap (ODbL 1.0, artefacto aparte del código MIT): `assets/maps/eixample/eixample.carsymmap`, con `simctl map install`; el tráfico corre sobre él en `simctl` y en los tests, pero el propietario lo ha probado en Godot: el tráfico fluye y la tasa de fotogramas es buena. También hay una conversión del mapa `Town05` de CARLA (CVC/UAB, con autorización escrita; 323 carreteras y 21 cruces): `assets/maps/town05/town05.carsymmap`, con `ci/make-town05.sh` y `simctl map install`; el tráfico corre sobre él en `simctl` y en los tests, pero el propietario lo ha probado en Godot (`docs/CARLA_IMPORT.md`). El menú ofrece, además de los tres vehículos básicos, los 32 vehículos de cuatro ruedas del catálogo (`docs/VEHICLE_CATALOGUE.md`), agrupados por clase y con nombres genéricos. Reglas, controles y límites del tráfico: `docs/TRAFFIC_MODEL.md`. Un extractor de arte fuera de línea (`apps/carla-art`, H3-9 etapas 1 y 2) saca del contenido de CARLA las texturas, los parámetros de material y las 1 640 mallas estáticas de `Town05` a un paquete `.carsymart` opcional que no se versiona ni se distribuye (`docs/ART_PACKAGE.md`); si ese paquete está en la máquina, el menú de Godot ofrece dibujarlo sobre `Town05` («Arte de Town05 (experimental)», sin colisión, solo presentación, con pantalla de carga que no deja ver el mundo a medio construir; `docs/ART_PACKAGE.md`, «Godot loader»). Para uso personal local, `carla-art extract-vehicles --i-accept-local-only` extrae los 39 vehículos del catálogo completos (con sus emblemas; no cubiertos por el permiso de CARLA) a un `vehicles*.carsymart` bajo `data/raw/` que nunca se versiona ni se distribuye y que la barrera de `ci/check-assets-manifest.py` vigila (`docs/ART_PACKAGE.md`, «Vehicle package»); todavía no se dibuja en Godot (H3-13). Procedencia y licencia de cada activo, con una barrera que falla si un activo distribuido no está liberado: `docs/ASSETS_MANIFEST.md`. Pruebas: `bash ci/check.sh` (informe en `docs/TEST_REPORT.md`). Informe de cierre de H2 (qué es real, estimado o sintético, rendimiento, límites): `docs/H2_REPORT.md`.
