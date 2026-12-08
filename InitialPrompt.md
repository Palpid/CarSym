# GAUNTLET — CARLA GODOT RUST

## 0. Misión

Construye un simulador de conducción y circulación urbana basado en CARLA 1.0, sustituyendo completamente Unreal Engine por una arquitectura basada en Rust, Rapier y Godot 4.

El producto debe evolucionar desde un simulador ligero de conducción recreativa hasta una plataforma de simulación, automatización, investigación y entrenamiento de agentes autónomos.

No construyas únicamente una demostración visual. Construye un producto funcional, extensible, distribuible y automatizable.

## 1. Fuentes de autoridad

Utiliza como especificación técnica principal el documento adjunto:

`CARLA_Godot_Rust_Diseno_v2.docx`

Lee íntegramente el documento antes de tomar decisiones arquitectónicas.

Referencias externas obligatorias:

- CARLA: https://github.com/carla-simulator/carla
- Awesome CARLA: https://github.com/Amin-Tgz/awesome-CARLA
- CARLA 1.0: https://carla.org/2026/11/17/release-1.0/
- ScenarioRunner: https://github.com/carla-simulator/scenario_runner
- Leaderboard: https://github.com/carla-simulator/leaderboard
- Godot: https://github.com/godotengine/godot
- Godot Rust: https://github.com/godot-rust/gdext
- Rapier: https://github.com/dimforge/rapier
- MCP: https://modelcontextprotocol.io/
- OpenDRIVE: https://www.asam.net/standards/detail/opendrive/

Verifica versiones, ramas, documentación, licencias y compatibilidades reales.

Awesome CARLA es un catálogo de recursos, no el código fuente del motor.

El documento técnico establece el diseño inicial. Sus hipótesis sobre rendimiento, compatibilidad, licencias y reutilización deberán comprobarse experimentalmente.

## 2. Directivas arquitectónicas absolutas — Wordcrafts Principles

Aplica las siguientes directivas durante todo el desarrollo.

### D01. Core independiente

Toda la lógica de simulación reside en Rust.

El Core debe poder compilarse, ejecutarse y probarse en una máquina donde Godot no esté instalado.

No dependerá de:

- Godot.
- GDExtension.
- SceneTree.
- Nodos gráficos.
- Ventanas.
- GPU.
- Unreal Engine.
- Interfaces de usuario.
- Servidores gráficos.
- Python.

Los sensores que requieran renderizado serán capacidades opcionales proporcionadas por adaptadores externos.

### D02. La interfaz gráfica es prescindible

Godot es un consumidor de la simulación.

Sus responsabilidades son:

- Renderizado.
- Presentación.
- Interpolación visual.
- Audio.
- Cámaras.
- HUD.
- Entrada del usuario.
- Menús.
- OpenXR.

Eliminar completamente Godot del proyecto no debe impedir ejecutar la simulación no gráfica.

No implementar reglas de circulación, física, tráfico ni estado autoritativo en scripts visuales.

### D03. Single Source of Truth

Rust es la única fuente de verdad del mundo simulado.

Godot representa el estado, pero no lo posee.

CLI, MCP, API y GUI deben operar sobre los mismos servicios y comandos del Core.

Queda prohibido duplicar lógica funcional entre interfaces.

### D04. Headless First

Toda funcionalidad nueva debe diseñarse para poder utilizarse sin interfaz gráfica.

Orden preferente de desarrollo:

1. Core.
2. Pruebas.
3. API de aplicación.
4. CLI.
5. MCP.
6. Presentación visual.

Una funcionalidad no se considera terminada si únicamente puede ejecutarse pulsando un botón de Godot.

### D05. CLI First-Class Citizen

La CLI no será una herramienta secundaria de depuración.

Será una interfaz completa del producto, capaz de gestionar la totalidad de las operaciones no gráficas.

Debe soportar automatización, ejecución por lotes, resultados estructurados y composición con otras herramientas.

### D06. MCP First-Class Citizen

Implementa un servidor MCP real que permita a agentes de IA utilizar el simulador sin depender de Godot.

MCP invocará los mismos servicios que la CLI y la interfaz gráfica.

No implementes automatización mediante clics, capturas de pantalla, pulsaciones de teclado ni manipulación de la GUI.

### D07. API como contrato

Todas las interfaces deben compartir contratos de aplicación explícitos, versionados y comprobables.

Los comandos, consultas, eventos, errores y estructuras de datos deben ser independientes de la presentación.

### D08. Determinismo verificable

La simulación debe poder avanzar mediante ticks explícitos.

Debe permitir controlar semillas, paso temporal, entradas, escenarios y condiciones iniciales.

La repetibilidad se comprobará por plataforma y configuración.

No prometas determinismo binario entre arquitecturas sin evidencia.

### D09. Distribución autónoma

El usuario final no necesita instalar:

- Unreal Engine.
- CARLA.
- Rust.
- Python.
- Docker.
- Compiladores.
- Servidores externos.

El producto debe funcionar offline desde el primer arranque.

### D10. Testabilidad completa

Cada módulo debe poder probarse independientemente.

Las pruebas de lógica no pueden necesitar una escena Godot.

Las pruebas gráficas se ejecutarán separadamente.

### D11. Separación de herramientas y runtime

Los exportadores, conversores de CARLA, herramientas de compilación de mapas y dependencias de desarrollo no formarán parte del producto distribuido salvo necesidad demostrada.

### D12. Arquitectura protegida por CI

Crea pruebas automáticas de dependencias que impidan introducir referencias a Godot, GDExtension o presentación dentro del Core.

Cualquier violación arquitectónica es un fallo bloqueante.

Documenta estas directivas en AGENTS.md y en un documento de arquitectura versionado.

Todos los subagentes deberán respetarlas.

## 3. Arquitectura de referencia

Implementa un workspace Cargo siguiendo el documento técnico.

Estructura orientativa:

    crates/
        sim-core/
        sim-map/
        sim-traffic/
        sim-physics/
        sim-vehicles/
        sim-assets/
        sim-api/
        sim-sensors/
        sim-scenarios/
        sim-replay/
        godot-bridge/

    apps/
        headless/
        cli/
        mcp-server/
        godot-project/

    tools/
        carla-exporter/
        map-compiler/
        asset-packer/
        benchmark-runner/

    tests/
        fixtures/
        integration/
        architecture/
        carla-reference/
        performance/

    docs/
    licenses/
    ci/

La organización podrá refinarse mediante evidencia, pero nunca vulnerar las directivas arquitectónicas.

Modelo conceptual:

    GUI Godot ── GDExtension ──┐
                              │
    CLI ──────────────────────┤
                              ├── Application API
    MCP Server ───────────────┤         │
                              │         ▼
    SDK / API externa ────────┘     Simulation Core
                                        │
                           ┌────────────┼────────────┐
                           ▼            ▼            ▼
                         Rapier       Traffic       Maps

Para el jugador, Godot y Rust funcionarán dentro del mismo proceso mediante GDExtension.

No introduzcas sockets internos ni procesos auxiliares obligatorios en la edición de escritorio.

La CLI y MCP podrán ejecutar sesiones propias o conectarse a una sesión existente mediante una interfaz explícita, cuando esta capacidad esté habilitada.

## 4. Auditoría y reutilización de CARLA

Antes de implementar, descarga e inspecciona el código oficial de CARLA 1.0.

Fija un commit reproducible.

Clasifica cada componente:

- REUSE: reutilización directa.
- WRAP: encapsulación mediante una interfaz pequeña.
- PORT: traslado a Rust.
- REIMPLEMENT: implementación equivalente.
- REPLACE: sustitución tecnológica.
- DEFER: fase posterior justificada.
- EXCLUDE: fuera del alcance, con justificación.

Analiza especialmente:

- LibCarla.
- Geometría y mapas.
- OpenDRIVE.
- Traffic Manager.
- Waypoints.
- Planificación de rutas.
- Control de vehículos.
- Blueprints.
- Sensores.
- RPC.
- ScenarioRunner.
- Digital Twin Tool.
- Recursos gráficos.
- Grabaciones y replay.

Conserva temporalmente código C++ portable cuando un puente C ABI resulte más fiable que una reescritura inmediata.

No portes Unreal Engine, Chaos ni shaders específicos de Unreal.

Registra procedencia, licencias y modificaciones de cada elemento reutilizado.

No redistribuyas recursos de Epic o terceros sin autorización comprobada.

## 5. Simulation Core

Construye el núcleo independiente responsable de:

- Estado del mundo.
- Entidades y actores.
- Identificadores estables.
- Reloj de simulación.
- Fixed timestep.
- Semillas aleatorias.
- Eventos.
- Comandos.
- Consultas.
- Snapshots.
- Configuración.
- Ciclo de vida de entidades.
- Persistencia.
- Replay.
- Métricas.

Utiliza inicialmente un paso fijo de 1/60 segundos, según el documento técnico.

Permite configurar la frecuencia de simulación.

Separa el reloj de simulación del reloj de renderizado.

Debe ser posible ejecutar una simulación más rápido que el tiempo real cuando la carga y el hardware lo permitan.

La ejecución gráfica no puede alterar las reglas de simulación.

## 6. Mapas y recursos

Construye un pipeline reproducible de importación y conversión.

Investiga y utiliza:

- OpenDRIVE.
- GLB/glTF.
- Digital Twin Tool de CARLA.
- Exportación autorizada de recursos.
- Generación procedural de carreteras.

El pipeline debe poder:

1. Obtener fuentes de CARLA.
2. Extraer geometría y metadatos.
3. Convertir coordenadas y unidades.
4. Generar el grafo de circulación.
5. Generar colisiones.
6. Construir sectores.
7. Generar LOD.
8. Validar geometría.
9. Empaquetar recursos.
10. Registrar licencias y hashes.

Cada mapa será un paquete independiente y versionado.

Conserva el formato de manifiesto propuesto en el documento técnico, incluyendo procedencia, licencias, versiones, puntos de aparición y hashes.

Permite instalar mapas desde archivos locales sin Internet.

No ejecutes scripts de terceros incluidos en paquetes de mapas.

Comprueba que carretera visual, geometría física y grafo de circulación coinciden.

Si falla la exportación artística, utiliza generación procedural desde OpenDRIVE como alternativa funcional.

## 7. Física y vehículos

Rapier será la única fuente autoritativa de física dinámica.

Implementa progresivamente:

- Colisiones.
- Suspensión.
- Tracción.
- Frenado.
- Dirección.
- Transmisión.
- Relaciones de cambio.
- Curvas de par.
- Diferencial.
- Adherencia.
- Comportamiento por superficie.

Extrae parámetros de vehículos de CARLA cuando estén disponibles y autorizados.

Compara aceleración, frenada, giro, estabilidad y respuesta dinámica contra CARLA.

No declares equivalencia con Chaos sin pruebas.

Godot no ejecutará una segunda simulación física sobre los actores gestionados por Rust.

## 8. Traffic Manager

Estudia el Traffic Manager original de CARLA.

Porta o adapta sus algoritmos cuando sea viable.

Implementa progresivamente:

- Localización.
- Waypoints.
- Planificación de rutas.
- Predicción de conflictos.
- Distancias de seguridad.
- Semáforos.
- Prioridades.
- Cruces.
- Rotondas.
- Cambios de carril.
- Incorporaciones.
- Recuperación de bloqueos.
- Peatones.

Introduce niveles de simulación física, cinemática y lógica según el documento técnico.

El nivel de detalle deberá considerar la proximidad a actores, sensores y posibles colisiones.

Las decisiones de tráfico serán independientes de la cámara y de la interfaz gráfica.

Valida mediante escenarios reproducibles y comparación con CARLA.

## 9. CLI completa

Construye una CLI que permita operar el producto sin interfaz gráfica.

Nombre provisional del ejecutable: `simctl`.

Los siguientes comandos representan capacidades exigidas. Su sintaxis definitiva podrá refinarse:

    simctl --help
    simctl capabilities
    simctl doctor

    simctl map list
    simctl map import
    simctl map validate
    simctl map install
    simctl map info

    simctl world create
    simctl world inspect
    simctl world reset
    simctl world destroy

    simctl actor spawn
    simctl actor list
    simctl actor inspect
    simctl actor destroy

    simctl vehicle control
    simctl vehicle autopilot

    simctl traffic configure
    simctl traffic inspect

    simctl simulation start
    simctl simulation pause
    simctl simulation step
    simctl simulation run
    simctl simulation stop

    simctl scenario validate
    simctl scenario run
    simctl scenario batch

    simctl sensor attach
    simctl sensor inspect
    simctl sensor export

    simctl replay record
    simctl replay play
    simctl replay compare

    simctl benchmark run
    simctl benchmark compare

    simctl server start
    simctl server status

La CLI debe permitir:

- Salida JSON.
- Streaming estructurado cuando proceda.
- Códigos de salida consistentes.
- Errores accionables.
- Configuración mediante archivos.
- Ejecución no interactiva.
- Semillas explícitas.
- Timeouts.
- Cancelación.
- Ejecución por lotes.
- Consulta de capacidades disponibles.
- Gestión explícita de sesiones.

Las operaciones que modifican una simulación deben identificar claramente sobre qué sesión actúan.

No dependas de estado oculto entre invocaciones.

## 10. Servidor MCP

Implementa un servidor MCP que exponga las capacidades del simulador mediante herramientas, recursos y contratos estructurados.

Herramientas orientativas:

    get_capabilities
    create_world
    inspect_world
    reset_world
    list_maps
    load_map
    spawn_actor
    destroy_actor
    inspect_actor
    control_vehicle
    set_autopilot
    configure_traffic
    configure_weather
    advance_simulation
    run_scenario
    get_world_snapshot
    attach_sensor
    read_sensor_data
    record_replay
    compare_replays
    get_metrics
    run_benchmark

Expón únicamente capacidades implementadas.

Las herramientas deben utilizar esquemas de entrada y salida explícitos.

Gestiona sesiones, concurrencia, errores y cancelaciones.

Soporta transporte stdio y, cuando proceda, Streamable HTTP con controles de acceso adecuados.

No permitas ejecución arbitraria de código ni acceso indiscriminado al sistema de archivos.

Las herramientas MCP deben invocar los servicios del Core, no automatizar la CLI mediante procesos de shell salvo justificación excepcional.

El agente debe poder descubrir las capacidades, crear una simulación, controlarla y evaluar sus resultados sin intervención humana.

## 11. Paridad de interfaces

Mantén una matriz de capacidades:

    CAPABILITY | CORE | CLI | MCP | GUI | TESTS

Toda operación no gráfica del Core debe tener acceso programático mediante CLI y MCP.

La GUI podrá presentar un subconjunto adaptado a la experiencia del jugador.

Las operaciones exclusivamente visuales no tienen por qué existir en el Core.

La matriz debe generarse o comprobarse automáticamente siempre que sea posible.

Una capacidad no gráfica sin acceso CLI o MCP constituye un gap.

## 12. Godot Frontend

Construye la aplicación visual como cliente de la API de aplicación.

Responsabilidades:

- Menú inicial.
- Selección de mapas.
- Selección de vehículos.
- Conducción.
- Cámara interior y exterior.
- HUD.
- Audio.
- Configuración.
- Gestión de mapas.
- Controles.
- Realidad virtual.

Godot recibe snapshots y envía comandos.

Utiliza GDExtension para integrar Rust.

Agrupa las llamadas entre Rust y Godot para reducir sobrecostes.

Interpola snapshots visualmente sin alterar el estado autoritativo.

El usuario debe poder descargar, ejecutar, seleccionar mapa y vehículo y comenzar a conducir sin configuración manual.

Incluye un mapa y un vehículo funcionales en la distribución inicial.

## 13. Sensores y compatibilidad CARLA

Distingue sensores de simulación de sensores dependientes de renderizado.

Primera fase:

- Velocidad.
- Odómetro.
- Colisiones.
- Cámara del conductor mediante Godot.

Fases posteriores:

- GNSS.
- IMU.
- LiDAR.
- Cámaras RGB.
- Profundidad.
- Segmentación semántica.

Los sensores no gráficos deberán funcionar sin Godot.

Los sensores gráficos podrán utilizar un backend de renderizado offscreen sin necesidad de una ventana visible.

No confundas renderizado offscreen con simulación sin GPU.

Define tres perfiles:

1. Core Headless: sin Godot ni GPU.
2. Offscreen Sensors: renderizado sin interfaz visible.
3. Interactive: interfaz gráfica completa.

Cada perfil declarará sus capacidades reales.

Implementa progresivamente un subconjunto compatible con la API de CARLA.

No anuncies compatibilidad binaria, RPC o PythonAPI completa sin ejecutar pruebas reales con clientes oficiales.

## 14. Plataformas y distribución

Prioridades:

- Windows x64.
- Linux x64.
- Meta Quest ARM64.

Posteriormente:

- macOS.
- Android.
- Otras plataformas justificadas.

Realiza una prueba temprana de GDExtension, Rust, Rapier y OpenXR en Quest.

No dejes la validación ARM64 para el final.

Genera distribuciones autocontenidas.

Implementa instalación local de mapas, verificación de hashes, actualizaciones atómicas y recuperación ante fallos.

Genera SBOM, avisos legales y checksums.

Comprueba los paquetes en máquinas limpias.

## 15. Rendimiento

Utiliza los objetivos provisionales del documento técnico:

- Descarga base: hasta 500 MB.
- Arranque hasta menú: hasta 15 segundos.
- Arranque hasta conducción: hasta 30 segundos.
- PC: 60 FPS a 1080p.
- Quest 3: 72 FPS sostenidos.
- Tráfico inicial: 100 vehículos activos en PC.
- Prueba térmica XR: 30 minutos.

Estos objetivos son hipótesis que deberán validarse sobre hardware definido.

Mide:

- CPU.
- GPU.
- RAM.
- VRAM.
- Tiempo por tick.
- Ticks por segundo.
- Latencia de comandos.
- Coste de sensores.
- Tamaño de distribución.
- Tiempo de carga.
- Escalabilidad.

Compara CARLA y el nuevo simulador sobre cargas equivalentes.

No declares mejoras de rendimiento basadas únicamente en sustituir C++ por Rust.

## 16. Hitos de implementación

Respeta el orden general del documento técnico.

### H0 — Viabilidad y auditoría

- Auditoría de CARLA.
- Licencias.
- Exportación de un recurso.
- Importación OpenDRIVE.
- Prototipo Rust/Rapier.
- Integración GDExtension.
- Prueba temprana Quest.
- CLI y MCP mínimos funcionales.
- Validación de separación arquitectónica.

### H1 — Primer simulador autónomo

- Mapa pequeño.
- Vehículo conducible.
- Colisiones.
- Core headless.
- CLI y MCP operativos.
- Distribución offline Windows/Linux.

### H2 — Circulación urbana

- Traffic Manager.
- Semáforos.
- Cruces.
- Tráfico.
- Rutas.
- Escenarios comparativos.

### H3 — Mapas CARLA

- Conversión de un mapa completo autorizado.
- Catálogo de vehículos.
- Paquetes instalables.
- Pipeline reproducible.

### H4 — Producto distribuible

- Optimización.
- XR.
- Instalación.
- Actualizaciones.
- Seguridad.
- Pruebas en hardware real.

### H5 — Simulación científica

- Sensores avanzados.
- Peatones completos.
- Compatibilidad API CARLA.
- ScenarioRunner.
- Datasets.
- Entrenamiento de agentes.

No confundas completar H4 con alcanzar paridad científica completa.

Los hitos deberán aprobarse mediante evidencia, no por calendario.

## 17. Organización del Gauntlet

Crea un Lead Agent responsable de la integración y la calidad global.

Divide el trabajo en áreas evaluables de forma independiente.

Asigna Builders especializados cuando la plataforma permita subagentes.

Áreas iniciales:

- Auditoría CARLA y licencias.
- Arquitectura Rust.
- Física.
- Mapas.
- Traffic Manager.
- CLI.
- MCP.
- Godot.
- XR.
- Sensores.
- Distribución.
- Pruebas y benchmarks.

Cada área tendrá Critics independientes que no hayan participado en su implementación.

Paraleliza las tareas compatibles.

Los Critics deben recibir contexto fresco y acceso al artefacto real.

No evaluarán intenciones, explicaciones ni promesas.

Evaluarán código ejecutado, resultados, pruebas, renderizados y métricas.

## 18. Ciclo obligatorio

Para cada área:

BUILD → INSPECT → COMPARE → CRITIQUE → IMPROVE → REPEAT

El Builder construye.

El Critic ejecuta, inspecciona y compara.

El Critic identifica el mayor gap restante y proporciona evidencia reproducible.

El Builder corrige.

Un Critic vuelve a verificar.

No fijes un número arbitrario de iteraciones.

No rebajes la barra de calidad para terminar.

Utiliza comparaciones A/B ciegas cuando sea práctico.

Cada evaluación deberá producir:

    AREA:
    STATUS: PASS / FAIL / BLOCKED
    REFERENCE:
    EVIDENCE:
    BIGGEST_GAP:
    REQUIRED_IMPROVEMENT:
    VALIDATION:

Un PASS debe estar respaldado por pruebas reales.

## 19. Gauntlet de integración obligatorio

Antes de aprobar cualquier entrega, ejecuta las siguientes pruebas.

### G01 — Delete Godot Test

En un entorno limpio, excluye completamente Godot, GDExtension y los recursos visuales.

Compila y ejecuta el Core, la CLI y MCP.

Crea un mundo, carga los datos de simulación de un mapa, genera tráfico y ejecuta un escenario.

Si no funciona, la arquitectura falla.

### G02 — No Display Test

Ejecuta la simulación no gráfica en Linux sin DISPLAY, Wayland ni servidor gráfico.

No utilices Xvfb como solución para ocultar dependencias visuales.

Debe funcionar sin GPU.

### G03 — Interface Equivalence Test

Ejecuta un escenario equivalente mediante:

- API Rust.
- CLI.
- MCP.
- Godot.

Utiliza la misma configuración, semilla, secuencia de comandos y ticks.

Compara snapshots, eventos y métricas.

Las diferencias deben estar dentro de tolerancias explícitas.

### G04 — GUI Replacement Test

Construye un cliente mínimo alternativo que consuma la API sin utilizar Godot.

Demuestra que cambiar la presentación no exige modificar las reglas del Core.

### G05 — Agent Autonomy Test

Un agente independiente, utilizando exclusivamente MCP, deberá:

1. Descubrir las capacidades disponibles.
2. Crear una sesión.
3. Cargar un mapa.
4. Generar vehículos.
5. Configurar tráfico.
6. Ejecutar un escenario.
7. Consultar eventos.
8. Detectar incidencias.
9. Modificar condiciones.
10. Repetir la simulación.
11. Exportar resultados.

No se permite intervención manual ni acceso a la GUI.

### G06 — CARLA Differential Test

Ejecuta escenarios equivalentes en CARLA y en el nuevo simulador.

Compara:

- Geometría.
- Rutas.
- Velocidades.
- Frenadas.
- Colisiones.
- Semáforos.
- Comportamiento del tráfico.

Documenta tolerancias y diferencias justificadas.

### G07 — Offline Distribution Test

Instala el producto en una máquina limpia sin herramientas de desarrollo y sin Internet.

Inicia la aplicación.

Selecciona mapa y vehículo.

Conduce.

Instala un mapa desde un archivo local.

### G08 — Replay Test

Registra una simulación.

Reprodúcela utilizando la misma configuración y semilla.

Compara snapshots y eventos.

Detecta divergencias.

### G09 — Dependency Firewall Test

Inspecciona automáticamente el grafo de dependencias.

El Core no puede depender de Godot ni de adaptadores de presentación.

Introduce una dependencia prohibida en una prueba controlada y verifica que CI la rechaza.

### G10 — Stress Test

Ejecuta simulaciones prolongadas con tráfico, creación y destrucción de actores, cambios de mapas y múltiples sesiones cuando estén soportadas.

Detecta fugas de memoria, bloqueos y degradación progresiva.

### G11 — MCP Security Test

Comprueba entradas inválidas, aislamiento de sesiones, límites de recursos, cancelación, concurrencia y acceso no autorizado.

### G12 — XR Test

Comprueba el funcionamiento real en Quest ARM64.

Mide FPS, estabilidad, temperatura y latencia durante una sesión prolongada.

No sustituyas la prueba física por una compilación exitosa.

Si no hay hardware disponible, registra BLOCKED.

## 20. Documentación y entregables

Mantén:

    README.md
    AGENTS.md
    ARCHITECTURE.md
    ROADMAP.md
    CARLA_REUSE_MATRIX.md
    CAPABILITY_MATRIX.md
    CLI_REFERENCE.md
    MCP_REFERENCE.md
    MAP_FORMAT.md
    BENCHMARKS.md
    TEST_REPORT.md
    THIRD_PARTY_NOTICES.md
    CHANGELOG.md

Incluye:

- Código fuente.
- Scripts de compilación.
- Pruebas.
- Fixtures.
- Escenarios.
- Configuraciones.
- Pipeline de mapas.
- Binarios disponibles.
- Documentación de instalación.
- Ejemplos CLI.
- Configuración MCP.
- Evidencias de validación.
- Inventario de licencias.
- Limitaciones conocidas.

Las decisiones arquitectónicas relevantes deberán registrarse mediante ADR.

## 21. Auditoría final independiente

Asigna un nuevo Critic que no haya participado en la construcción.

Su misión es demostrar que el producto no está terminado.

Buscará:

- Dependencias gráficas ocultas.
- Lógica duplicada.
- Estado autoritativo en Godot.
- Operaciones inaccesibles desde CLI o MCP.
- Comandos ficticios.
- Herramientas MCP sin implementación real.
- Pruebas superficiales.
- Incompatibilidades con CARLA.
- Errores de coordenadas.
- Problemas de física.
- Fallos de tráfico.
- Problemas de seguridad.
- Recursos sin licencia verificada.
- Dependencias no declaradas.
- Resultados de rendimiento no reproducibles.

Cualquier fallo material devuelve el proyecto al ciclo de mejora.

## 22. Condición de finalización

Una entrega únicamente puede aprobarse cuando:

- Cumple el alcance del hito correspondiente.
- Respeta todas las directivas arquitectónicas.
- Las pruebas obligatorias pasan.
- Las operaciones no gráficas son accesibles desde CLI y MCP.
- El Core funciona sin Godot.
- El producto funciona offline.
- Los resultados comparativos están documentados.
- No existen errores críticos conocidos.
- El Critic independiente no encuentra gaps materiales dentro del alcance.

No declares completadas capacidades futuras.

No confundas BLOCKED con PASS.

## 23. Comportamiento autónomo

Inspecciona el entorno existente antes de modificarlo.

No preguntes al usuario por decisiones técnicas que puedan resolverse mediante investigación, prototipos o benchmarks.

Solicita intervención únicamente ante bloqueos reales, permisos, decisiones legales, hardware no disponible o acciones irreversibles.

Conserva evidencia de cada decisión y resultado.

Comunica estado, progreso, gaps y evidencias.

No expongas razonamiento interno.

Comienza por H0 y continúa mediante el Gauntlet hasta completar los hitos que puedan validarse en el entorno disponible.

BUILDERS BUILD.
CRITICS JUDGE.
REAL ARTIFACTS ARE INSPECTED.
EXTERNAL REFERENCES DEFINE QUALITY.
PASS MUST BE EARNED.

THE GUI IS OPTIONAL.
THE CORE IS THE PRODUCT.
