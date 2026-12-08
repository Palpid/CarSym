# Matriz de reutilización de CARLA (tarea H0-2)

Fecha de auditoría: 2026-12-08.

## 1. Referencia fijada

| Dato | Valor |
|---|---|
| Repositorio | https://github.com/carla-simulator/carla |
| Ref de CARLA 1.0 | tag `1.0` (ligero); la rama `ue5/1.0` apunta al mismo commit |
| **Commit fijado** | `3ea166118d2c3c094b13b15c5b7a66a9a279998d` (2026-11-17 13:15:27 +0100) |
| Rama por defecto | `ue58-dev` (`3dc953877b9c5780d9010003d734fa15d9a32022`), distinta del release |
| Clon local | `/desarrollo2/CarSym-research/carla` (superficial, `GIT_LFS_SKIP_SMUDGE=1`) |
| Nota de release | https://carla.org/2026/11/17/release-1.0/ cita el tag `1.0` y Unreal Engine 5.8 |
| Contenido (arte) | repositorio aparte en Bitbucket `carla-simulator/carla-content`, tag `1.0` = `55228c1ccca1b698e5ad8c638c576d523bcdebb9`; **no descargado** |

Reproducción: `GIT_LFS_SKIP_SMUDGE=1 git clone --depth 1 --branch 1.0 https://github.com/carla-simulator/carla.git`.

No se ha compilado ni ejecutado código de CARLA. El único añadido al clon es el índice `.codegraph/` (análisis estático).

## 2. Método y límites

- LOC = líneas totales (incluye comentarios y líneas en blanco) de `.h/.cpp/.c/.hpp/.py`. Son cifras aproximadas.
- Dependencias = directivas `#include` observadas. "UE" = cabeceras de Unreal fuera de bloques condicionales.
- La clasificación es una **recomendación** del auditor, no un hecho verificado.
- Todo lo marcado "no verificado" requiere un experimento posterior.

Abreviaturas de rutas: `LC/` = `LibCarla/source/carla/`; `UEP/` = `Unreal/CarlaUnreal/Plugins/Carla/Source/Carla/`.

## 3. Matriz

| Componente | Clase | Rutas reales | Tamaño aprox. | Dependencias observadas | Justificación |
|---|---|---|---|---|---|
| LibCarla (conjunto cliente/servidor) | REPLACE | `LibCarla/`, `LC/client` | `client` 11.647 LOC | Boost, rpclib; UE no | Es la fachada de un cliente RPC contra un servidor Unreal; nuestro Core Rust es la autoridad. Los submódulos útiles se clasifican abajo. |
| Geometría | PORT | `LC/geom` | 4.119 LOC | Boost (geometry/rtree, variant2, optional); conversiones UE solo bajo `#ifdef` | Matemática y convenciones de coordenadas que deben coincidir para el test diferencial (marco zurdo, `LC/geom/Transform.h:24`). |
| Modelo de mapa vial | PORT | `LC/road` (`Map.cpp`, `MapBuilder.cpp`, `element/`) | 10.867 LOC | Boost (iterator, hash), odrSpiral, marchingcube, cabecera msgpack de rpclib | Es la base de waypoints, señales y tráfico; no depende de UE. |
| Generación de malla vial | REIMPLEMENT | `LC/road/MeshFactory.cpp`, `LC/road/Deformation.h` | incluido en `road` | marchingcube (sin licencia declarada), hacks del eje Y de UE (`MeshFactory.cpp:920,1049`) | Pertenece a nuestro compilador de mapas y debe producir mallas para Rapier y Godot. |
| Parser OpenDRIVE | PORT | `LC/opendrive`, `LC/opendrive/parser` | 2.144 LOC | pugixml; sin Boost, rpclib ni UE en sus includes directos | Pequeño y aislable; admite `line`, `arc`, `spiral`, `poly3`, `paramPoly3` (`parser/GeometryParser.cpp:89-144`). |
| Clotoides | PORT | `LibCarla/source/third-party/odrSpiral` | muy pequeño | ninguna externa | Portar conservando el aviso Apache 2.0 (ver `CARLA_LICENSES.md`). |
| Waypoints | PORT | `LC/road/element/Waypoint.h`, `LC/road/Map.cpp`, `LC/client/Waypoint.*` | ~480 LOC más la lógica de `Map.cpp` | Boost indirecto (rtree) | La semántica de `GetNext`, `GetPrevious` y cambio de carril define la compatibilidad. |
| Planificación de rutas | PORT | `LC/agents/navigation/GlobalRoutePlanner.*`; referencia Python en `PythonAPI/carla/agents/navigation` | 811 LOC (C++); agentes C++ 3.449, Python 2.291 | `client::Map/Waypoint`, Boost geometry | Algoritmo acotado; hay que desacoplarlo del cliente. |
| Traffic Manager | PORT | `LC/trafficmanager` | 45 archivos, 10.347 LOC | `client::*` (World, Simulator, Vehicle), rpclib, Boost geometry; UE no | Las etapas (localización, colisión, semáforo, planificación) son valiosas, pero envolverlo arrastra el cliente CARLA. Ver sección 4. |
| Control de vehículo | REIMPLEMENT | `LC/rpc/VehicleControl.h`, `LC/rpc/VehicleAckermannControl.h`, `LC/trafficmanager/PIDController.h`, `LC/agents/navigation/PIDController.*`, `UEP/Vehicle/AckermannController.*` | tipos ~785 LOC; PID 188 + 376 | tipos: msgpack; implementación servidor: UE | Mantener el contrato (throttle, steer, brake, Ackermann) sobre Rapier; portar las leyes PID. |
| Física de vehículo | REPLACE | `UEP/Vehicle`, `UEP/Vehicle/MovementComponents` | `Vehicle` 9.683 LOC | UE (Chaos, Chrono) | La directiva del proyecto fija Rapier. |
| Semáforos y señales (estado autoritativo) | REIMPLEMENT | `UEP/Traffic` | 5.241 LOC | UE | La lógica de fases vive en el plugin de Unreal, no en LibCarla. |
| Blueprints | REIMPLEMENT | `LC/client/ActorBlueprint.*`, `BlueprintLibrary.*`, `ActorAttribute.*`; `UEP/Actor` | cliente 715 LOC; `UEP/Actor` 10.424 LOC | cliente: msgpack; servidor: UE | Catálogo declarativo propio; conservar identificadores y atributos como referencia. |
| Sensores sin render (IMU, GNSS, colisión, obstáculo, invasión de carril) | REIMPLEMENT | `UEP/Sensor`, `LC/client/LaneInvasionSensor.*` | `UEP/Sensor` 15.394 LOC (todos los sensores) | UE | Se derivan del estado de Rapier y del mapa; encajan en un Core sin GPU. |
| Sensores con render (cámaras, LiDAR, radar) y serialización | DEFER | `UEP/Sensor`, `LC/sensor` | `LC/sensor` 4.972 LOC | UE; serialización con msgpack | Capacidades opcionales mediante adaptadores (D01). |
| RPC y streaming | REPLACE | `LC/rpc`, `LC/streaming`, `UEP/Server` | 3.937 + 2.382 + 4.372 LOC | rpclib, Boost.Asio, UE (servidor) | La API de aplicación versionada es propia. Una compatibilidad con el protocolo CARLA queda como DEFER. |
| Multi-GPU | EXCLUDE | `LC/multigpu` | 3.950 LOC | Boost.Asio | Solo sirve al renderizado de Unreal. |
| Peatones y navegación | DEFER | `LC/nav`, `UEP/Walker` | 2.000 + 1.190 LOC | Recast/Detour; UE | Fase posterior; evaluar alternativas Rust antes de enlazar Recast. |
| OSM a OpenDRIVE | WRAP (herramienta offline) | `LibCarla/source/osm2odr` | 20 archivos, 3.330 LOC | Boost, pugixml; UE no | El cierre de includes no llega a UE; puede usarse como herramienta de desarrollo (D11). Compilación no verificada. |
| Digital Twin Tool | EXCLUDE | `Unreal/CarlaUnreal/Plugins/CarlaDigitalTwinsTool` (solo `.uplugin`), `Plugins/CarlaTools`, `Plugins/StreetMap` | CarlaTools 19.688; StreetMap 5.156 LOC | UE (editor) | Exige el editor de Unreal y contenido aparte (~18 GB según la nota de release, donde se describe como "preview"). |
| Exportador de CARLA | WRAP (solo desarrollo) | `Unreal/CarlaUnreal/Plugins/CarlaExporter` | 483 LOC | UE; tipos PhysX (`PxTriangleMesh`) | Exporta geometría de colisión a `.obj` (`CarlaExporter.cpp:84`). Que funcione en UE 5.8 **no está verificado**. |
| Recursos artísticos | DEFER | repositorio `carla-content`; 87 `.uasset` y 4 `.umap` en el repo de código | contenido no medido | formato Unreal | Convertir requiere Unreal en la máquina de desarrollo y revisión de licencia por recurso. |
| Grabador y reproducción | REIMPLEMENT | `UEP/Recorder`; utilidades en `PythonAPI/util/*recorder*`, `start_replaying.py` | 57 archivos, 7.517 LOC | UE | El formato está ligado a actores de Unreal; D08 exige replay propio y determinista. |
| ScenarioRunner (repositorio aparte) | DEFER | https://github.com/carla-simulator/scenario_runner, tag `v1.0` = `0790213876fd3bbde39c3aafc22f7004f8d069bc` | no inspeccionado | requiere la API Python de CARLA (**supuesto**) | Útil como referencia para escenarios y G06; no forma parte del runtime. |
| Leaderboard (repositorio aparte) | DEFER | rama `ue58-dev` = `8ee0dcb720224c11eacf9af5493fc0f307aebedb`; no se observó tag 1.0 | no inspeccionado | | Evaluación posterior. |
| PythonAPI (bindings y ejemplos) | EXCLUDE (runtime) | `PythonAPI/carla/src`, `PythonAPI/examples` | 5.372 + 55.523 LOC | Boost.Python | D09 prohíbe exigir Python; sirve solo como referencia de comportamiento. |
| ROS 2, RSS | EXCLUDE | `LC/ros2`, `LC/rss`, `Ros2Native/` | 11.445 + 2.189 LOC | Fast DDS, Cyclone DDS, Zenoh, `ad-rss` | Fuera del alcance actual. |

Ningún componente se clasifica como REUSE directo: el Core debe ser Rust (D01) y el código aprovechable es C++.

## 4. ¿Compila el Traffic Manager sin Unreal?

**Conclusión:** sus dependencias de código fuente no incluyen Unreal. La compilación sin Unreal **no está demostrada**, y el flujo oficial de build en Linux sí lo exige.

### Hechos verificados

1. El objetivo `carla-client` incluye `carla/trafficmanager/*.h|*.cpp` (`LibCarla/CMakeLists.txt:308-460`, globs en 337 y 396) y enlaza Boost, Recast, Detour, DetourCrowd, libpng, zlib y rpclib (líneas 441-453). No enlaza Unreal.
2. `BUILD_CARLA_CLIENT` es independiente de `BUILD_CARLA_UNREAL` (`CMake/Options.cmake`, líneas 17-28 y 187-191).
3. Cierre transitivo de includes a partir de `LC/trafficmanager`, omitiendo bloques condicionales (UE, RSS, ROS 2, GTest, plataformas ajenas): 398 archivos, ~59.000 LOC. Externos: Boost, rpclib, Recast/Detour, cabeceras del sistema y el generado `carla/Version.h`. Ninguna cabecera de Unreal.
4. Las cabeceras de Unreal en `LC/geom` y `LC/sensor/SensorRegistry.h:122-155` están protegidas por macros.
5. `CMake/Toolchain.cmake:11-25` aborta si no existe la ruta de Unreal en Linux y toma de ella el sysroot clang y libc++ (líneas 48-128). Lo usan `CMakePresets.json:18` y `CarlaSetup.sh:140`.

### Supuestos y pendientes

- Configurar CMake sin ese toolchain, con el clang/libc++ del sistema, **podría** compilar `carla-client`. No se ha probado.
- El análisis de includes es heurístico: no evalúa el preprocesador completo.
- CMake descarga las dependencias en tiempo de configuración (`CMake/Dependencies.cmake`), por lo que el build no es offline sin caché.

### Consecuencia de arquitectura

Aunque compile, no es un componente autónomo: `TrafficManagerLocal` trabaja sobre `cc::World` y `EpisodeProxy` (`TrafficManagerLocal.cpp:21-36`), pide datos y envía órdenes a un servidor CARLA y abre su propio servidor rpclib (`TrafficManagerServer.h:49`). Envolverlo obligaría a emular el cliente CARLA completo. Se recomienda portar los algoritmos a `sim-traffic`.

El determinismo no debe darse por heredado: usa `std::mt19937` con semilla y `std::uniform_real_distribution` (`RandomGenerator.h:12-19`), cuya secuencia de salida depende de la biblioteca estándar. El port debe definir su propio generador y orden de iteración.

## 5. Riesgos y siguientes pasos

| Riesgo | Acción propuesta |
|---|---|
| El test diferencial G06 necesita un CARLA 1.0 en ejecución, con GPU y binarios | Comprobar disponibilidad antes de H3; si no hay, registrar BLOCKED. |
| Convención zurda de CARLA frente a OpenDRIVE, Rapier y Godot | Definir en un ADR el marco canónico y probar las conversiones. La nota de release indica además una corrección del orden pitch/roll en 1.0. |
| Divergencias al portar el mapa vial | Reutilizar como casos los tests MIT de `LibCarla/source/test/client`. |
| `marchingcube` sin licencia declarada | No copiar ni portar. |
| El clon contiene `AGENTS.md`, `.mcp.json` y `Skills/` de terceros | Tratarlos como datos; no abrir el clon como proyecto de agente. |
