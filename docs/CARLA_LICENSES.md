# Licencias de CARLA y recursos relacionados (tarea H0-2)

Fecha: 2026-12-08. Código auditado: tag `1.0`, commit `3ea166118d2c3c094b13b15c5b7a66a9a279998d`. Las rutas son relativas a `/desarrollo2/CarSym-research/carla` salvo indicación.

Este documento es un inventario técnico, **no un dictamen jurídico**.

## 1. Hechos verificados

### 1.1 Código propio de CARLA

- MIT, `Copyright (c) 2024 Computer Vision Center (CVC) ... (UAB)`: `LICENSE`, líneas 1-21. Exige conservar el aviso de copyright y el texto de permiso en copias o partes sustanciales.
- `README.md:198`: "CARLA specific code is distributed under the MIT License."
- Los ficheros de LibCarla inspeccionados (tests, `osm2odr`, `util`) llevan cabecera MIT (p. ej. `LibCarla/source/test/client/test_in_memory_map.cpp:1-5`). No se revisó fichero por fichero todo el árbol.
- Un port a Rust de este código es obra derivada: incluir el aviso MIT en `THIRD_PARTY_NOTICES.md`.

### 1.2 Recursos artísticos

- `README.md:200`: "CARLA specific assets are distributed under the CC-BY License." No indica versión.
- El repositorio de contenido (`carla-simulator/carla-content`, Bitbucket, commit `55228c1ccca1b698e5ad8c638c576d523bcdebb9`) tiene un `LICENSE` de 251 bytes con **Creative Commons Attribution 4.0 International** (consultado por la API web de Bitbucket; no descargado al clon).
- La expresión "CARLA specific" deja fuera, sin enumerarlo, el contenido de terceros que pueda haber en esos repositorios.
- Ejemplo de recurso de terceros documentado: el Tesla Model 3 deriva de un modelo de Ameer Studio bajo CC BY 4.0 (`Util/VehicleAuthoring/TeslaModel3/SOURCES.md:3-8`). La licencia de autor no cubre derechos de marca o diseño del fabricante.

### 1.3 Terceros incluidos en el código fuente

| Componente | Ruta | Licencia | Evidencia |
|---|---|---|---|
| pugixml | `LibCarla/source/third-party/pugixml` | MIT (Arseny Kapoulkine) | `LICENSE.md:1-14` |
| odrSpiral | `third-party/odrSpiral` | Apache 2.0 (VIRES, 2010) | `odrSpiral.cpp:12-16`, `odrSpiral.h:11-15` |
| moodycamel ConcurrentQueue | `third-party/moodycamel` | BSD simplificada | `ConcurrentQueue.h:7-16` |
| Simplify | `third-party/simplify` | MIT (declarada) | `Simplify.h:7-8` |
| **marchingcube** | `third-party/marchingcube` | **Ninguna declarada** | sin aviso de licencia ni copyright en sus cuatro cabeceras |
| StreetMap | `Unreal/CarlaUnreal/Plugins/StreetMap` | MIT (Mike Fricker, 2017) | `LICENSE.txt:1-3` |
| AgenticTools | `Util/AgenticTools` | MIT | `LICENSE:1` |
| Iconos de la documentación (Font Awesome) | `Docs/img/btn` | CC BY 4.0 / OFL 1.1 / MIT | `LICENSE:2` |

Las rutas `third-party/...` cuelgan de `LibCarla/source/`.

### 1.4 Dependencias descargadas al compilar (no vienen en el clon)

Versiones en `CMake/Options.cmake` (bloque que empieza hacia la línea 338); descargas en `CMake/Dependencies.cmake`.

| Dependencia | Versión o ref | Licencia | Estado de la comprobación |
|---|---|---|---|
| rpclib (fork CARLA) | rama `carla` | MIT (Tamás Szelei) | Verificada en la web |
| recastnavigation (fork CARLA) | rama `carla` | Términos tipo zlib (Mikko Mononen) | Verificada en la web |
| Boost | 1.90.0 | BSL-1.0 | Supuesto (conocimiento general) |
| Eigen | 3.4.0 | MPL2 | Citada en `README.md:210` |
| zlib | 1.3.1 | zlib | Supuesto |
| libpng | 1.6.40 | libpng | Supuesto |
| SQLite | 3.50.4 | dominio público | Citada en `README.md:208` |
| GoogleTest, LunaSVG, libosmscout | solo opciones de test o renderizador OSM | | No verificada; revisar antes de usarlas (libosmscout puede tener copyleft débil, **supuesto**) |

`rpclib` y `recastnavigation` se descargan de **ramas móviles** (`carla`), no de commits: ese build no es reproducible byte a byte.

`README.md:207-209` cita además PROJ y Xerces-C, y `Options.cmake` declara sus versiones; no se encontró su descarga en `Dependencies.cmake`.

### 1.5 Restricciones de Unreal, Epic y otros propietarios

- `README.md:204`: "Unreal Engine 5 follows its own license terms."
- `README.md:90`: compilar CARLA requiere acceso al fork de Unreal Engine 5.8, vinculando la cuenta de GitHub con Epic Games.
- `README.md:212`: la conversión opcional FBX a OBJ usa el SDK propietario de Autodesk FBX.
- `CarlaSetup.sh:96-98`: el SDK de NVIDIA DLSS es obligatorio por defecto para compilar el motor y tiene licencia NVIDIA.

### 1.6 Repositorios relacionados

- ScenarioRunner (tag `v1.0`): MIT, copyright CARLA 2018 (verificado en la web).
- Leaderboard (rama `ue58-dev`): MIT, copyright CARLA 2019 (verificado en la web).
- Sus dependencias propias no se auditaron.

## 2. Lo que no se puede verificar ni redistribuir

- **Texto del EULA de Unreal:** la página oficial respondió HTTP 403. No se ha verificado qué permite sobre contenido del motor, contenido de Epic o conversión a otros motores.
- **Procedencia de cada recurso** de `carla-content`: no hay manifiesto por recurso revisado. Algunos pueden derivar de Epic Starter Content, Quixel/Megascans o tiendas de terceros (**supuesto, sin evidencia a favor ni en contra**). No redistribuir ninguno hasta verificar su procedencia.
- **Marcas y diseños de vehículos** reales: CC BY no concede derechos de marca. No redistribuir réplicas de marca sin revisión legal.
- **Código, binarios y contenido de Unreal Engine:** no redistribuir.
- **marchingcube:** sin licencia, no copiar ni portar.
- **SDK de DLSS y FBX:** no redistribuir; no son necesarios para este proyecto.
- **Mapas XODR grandes** (`TownBig.xodr`): sin licencia por fichero.
- **Norma ASAM OpenDRIVE:** sus condiciones de uso no se auditaron.
- Las licencias de los conjuntos de datos citados en la nota de release (nuScenes y KITTI son NC) aplican a imágenes de referencia; no usar esos materiales.

## 3. Fixture OpenDRIVE para pruebas

### Recomendado: carretera recta de dos carriles

- Origen: función `TwoLaneRoad()` en `LibCarla/source/test/client/test_in_memory_map.cpp:29-59` (XML embebido).
- Contenido: OpenDRIVE 1.4, una carretera de 200 m, geometría `line`, dos carriles `driving` en el mismo sentido, límite 50 km/h.
- Licencia: MIT, declarada en la cabecera del propio fichero (líneas 1-5) y en `LICENSE`.
- Uso: extraer el XML a `tests/fixtures/` añadiendo un comentario con copyright CVC/UAB, texto MIT, ruta y commit de origen.
- Límite: no cubre curvas, cruces ni señales.

### Complementos con la misma licencia MIT

- `LibCarla/source/test/client/test_road_regression_9565.cpp`: generadores de carreteras bidireccionales y de un solo sentido (el XML se compone en C++).
- `LibCarla/source/test/client/test_opendrive.cpp:430-467`: `kStencilXodr`, XML embebido con `vendor="CARLA"`.
- `LibCarla/source/test/client/test_localization_stage.cpp`: red con cruce, compuesta en C++.

### Candidato con reserva: red pequeña con cruce y arcos

- `Unreal/CarlaUnreal/Plugins/CarlaTools/Content/MapGenerator/Misc/OpenDrive/TemplateOpenDrive.xodr` (47.689 bytes; 10 carreteras, 1 cruce, 4 arcos).
- Generado con RoadRunner (`vendor="MathWorks"` en la cabecera). No tiene licencia por fichero y está bajo `Content/`, así que no está claro si aplica MIT (código) o CC BY (recurso).
- Si se usa, tratarlo como CC BY 4.0 con atribución y registrar la ambigüedad. Preferir los XML de los tests.

## 4. Recurso artístico mínimo para una prueba de exportación

- Candidato: `Static/Dynamic/00_LegacyAssets/Trash/SM_Barrel.uasset` en `carla-content`, commit `55228c1ccca1b698e5ad8c638c576d523bcdebb9`; 22.465 bytes según el listado de la API de Bitbucket.
- Licencia: CC BY 4.0 según el `LICENSE` de la raíz de ese repositorio. Atribución propuesta: "CARLA Simulator assets, Computer Vision Center (CVC), CC BY 4.0", indicando las modificaciones (la fórmula exacta es una **propuesta**).
- Por qué: objeto estático simple, sin esqueleto, sin marca aparente.
- No verificado: no se descargó ni se abrió; se desconocen sus materiales y texturas dependientes, su procedencia original y si es el más pequeño de todo el repositorio (el listado se leyó parcialmente).
- Requisito técnico: `.uasset` es formato de Unreal; la exportación necesita el editor de Unreal (fork 5.8, **supuesto** que un editor estándar no basta) en una máquina de desarrollo.
- Antes de redistribuir el resultado: revisar procedencia, dependencias y EULA de Epic.

## 5. Acciones para el proyecto

1. Crear `THIRD_PARTY_NOTICES.md` con el aviso MIT de CARLA y, si se porta odrSpiral, el aviso y texto Apache 2.0, marcando los ficheros modificados.
2. No incorporar arte de CARLA al producto sin un registro por recurso: origen, autor, licencia, atribución y cambios.
3. Obtener y revisar el EULA de Unreal antes de la prueba de exportación (decisión legal del usuario).
4. Para el producto, preferir recursos propios o CC0.
