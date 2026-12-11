# Informe de cierre de H2: tráfico simulado del Eixample

Cierra el hito H2 (rama `feature/h2-traffic-eixample`, prototipo P2P en `feature/h2-p2p-prototype`). Plan y evidencia por tarea: `odd/tasks/h2-traffic-eixample.md` y `odd/tasks/h2-p2p-prototype.md`. Este informe no añade medidas: todas las cifras salen de `docs/TRAFFIC_MODEL.md`, `docs/TEST_REPORT.md`, `docs/OSM_IMPORT.md`, `docs/DATA_LICENSES.md`, `docs/P2P_PROTOTYPE.md` y de los ficheros de `odd/`.

**Resumen en una frase:** el núcleo Rust simula tráfico determinista con semáforos, demanda horaria, choques y escala medida, y Godot lo dibuja; y corre sobre una rejilla sintética y, desde H2-10, también sobre un extracto real de unas 4x4 manzanas del Eixample (OSM, ODbL); pero casi nada se ha visto en una GPU, y el propietario aún no ha visto el mapa real en Godot.

## 1. Qué entregó H2

| Tarea | Resultado | Commits / documento |
|---|---|---|
| H2-1 Licencias | OSM (ODbL), Open Data BCN (CC BY 4.0), OMC sin verificar | `d30e7b8`, `docs/DATA_LICENSES.md`; licencia del proyecto MIT `409870d` |
| H2-2 Modelo de tráfico | Agentes IDM por carril, prioridad en cruces, determinista; `enable_traffic`/`get_traffic` por API, CLI y MCP | `6341903`, `72da95f`, `12016f1` (reserva de cruces); `docs/TRAFFIC_MODEL.md` |
| H2-3 Semáforos | Planes de fases sintéticos; los coches respetan rojo y ámbar | `1add508`, `b7ff17e`; `docs/TRAFFIC_MODEL.md` |
| H2-4 Importador OSM | `apps/osm2xodr`, OSM a OpenDRIVE a `.carsymmap`; con extracto real desde H2-10 (`assets/maps/eixample/eixample.carsymmap`) | `6ab5825`, `0a9308d`, `bd2c716`; `docs/OSM_IMPORT.md` |
| H2-9 Colisiones | Cuerpos físicos solo cerca de vehículos gestionados; siniestros | `c0f357d`, `732b44c`, `8c6c479`, `7194b30`, `e42ef1d` |
| H2-5 Demanda horaria | Curva por hora del día, etiquetada como estimación | `b5d159c`, `e4fd5e6`, `f8f7311`, `232629c`, `4a678f4`, `fa20b83` |
| H2-6 Escala | Medidas hasta 3 200 coches, tope subido a 2 048 | `962f155`, `595cd27`, `e5f2fe6`, `36fc55e`, `43519b9` |
| H2-7 Godot | Dibuja tráfico y semáforos (solo presentación) | `ea35aba`, `7d2697d`, `4b0b7a0`; `docs/TRAFFIC_MODEL.md` (sección Godot) |
| H2-8 Informe | Este documento | |
| Prototipo P2P | `sim-net` (iroh) y `p2p-demo`, dos procesos en localhost | `5116c56`, `5471266`, `0899418`, `c296406`, `ab7bea2`; `docs/P2P_PROTOTYPE.md` |

El orden de ejecución fue H2-1, H2-2, H2-3, H2-4, H2-7, H2-9, H2-5, H2-6 (H2-9 se añadió después del plan inicial, `a03ffe2`).

Criterios de aceptación del plan: 200 coches a tiempo real, medido (H2-2: 138 205 ticks/s con 200 coches sin semáforos, ~2 300 veces el tiempo real; H2-3: 60 151 ticks/s con 200 coches y 8 cruces con semáforos). Misma semilla, mismo estado: cubierto por tests con `state_hash` en `sim-traffic` y `sim-api`. Parar en rojo y no atravesarse en cruces: test automático de 10 minutos y de ausencia de bloqueo en 30. Fuente y licencia de cada dato externo: `docs/DATA_LICENSES.md`.

## 2. Qué es real, qué es estimado y qué es sintético

| Elemento | Estado | Detalle |
|---|---|---|
| Mapa | **Sintético** | Rejilla 4x4 propia (60 calles, 25 cruces, 17,3 km de carril), obra propia bajo MIT, no es OSM (`ci/make-synthetic-grid.sh`). Además, desde H2-10, un **mapa real** de unas 4x4 manzanas del Eixample (instantánea de OSM de Geofabrik del 2026-12-10, ODbL 1.0; 68 calles, 42 cruces, 12,8 km de carril, 265 kB; `assets/maps/eixample/`), con tráfico probado por `simctl` y por tests: a 100 y 200 coches, 3,0 a 4,6 m/s de media y paradas máximas de 44 a 90 s (`docs/OSM_IMPORT.md`). Solo el 6 % de los carriles forma un circuito cerrado: casi todo es tráfico de paso. No visto aún en Godot. |
| Semáforos | **Sintético** | Planes de fases fijos inventados. No existen ciclos reales abiertos de Barcelona (el inventario de Open Data BCN solo da posición y tipo). El mapa no lee `<signal>`/`<controller>`. |
| Demanda | **Estimación** | Una curva genérica inventada para el simulador (`profile_source: "estimate"`): valle de madrugada, puntas a las 8 h y 18 h. No está calibrada con la IMD ni con ningún dato. No hay aforos horarios abiertos. |
| Comportamiento del coche | **Modelo estándar** | IDM con parámetros estándar, sin cambios de carril ni origen-destino. |
| Física de choques | **Modelo propio** | Cajas de Rapier, umbral de 300 N·s, siniestro de 10 s; reglas elegidas, no calibradas con datos reales. |

Licencias de los datos (`docs/DATA_LICENSES.md`, análisis técnico, no asesoramiento legal):

- **OpenStreetMap: ODbL 1.0.** Atribución «© OpenStreetMap contributors»; un paquete de mapa derivado de OSM debe ofrecerse bajo ODbL y como artefacto separado. Hoy no hay datos de OSM en el repositorio.
- **Open Data BCN: CC BY 4.0** (los datasets citados). Atribución «Source of the data: Barcelona City Council». Ninguno se usa todavía.
- **OMC / IMD: licencia NO VERIFICADA.** No se usa ni se incluye ningún dato OMC.

## 3. Rendimiento

Todo en release, en la máquina de desarrollo (28 hilos lógicos, un hilo para la simulación, `rustc 1.99.1`). **Solo vale para esta máquina**: no se ha medido en otra. Cifras copiadas de `docs/TRAFFIC_MODEL.md`.

**H2-9, coste de la física (ocho rectas de 1 km, 3 000 pasos, mediana de cinco ejecuciones):**

| Tráfico | Gestionados | Ticks/s | Cuerpos a la vez (máx.) | Veces el tiempo real |
|---|---|---|---|---|
| 200 | 0 | 28 321 | 0 | ~470 |
| 200 | 1 | 11 441 | 10 | ~190 |
| 200 | 4 | 7 778 | 40 | ~130 |
| 256 | 4 | 6 340 | 43 | ~105 |

**H2-5, demanda:** sin cambio medible (200 coches: de ~137k a ~143k ticks/s, dentro del ruido).

**H2-6, escala** (por la interfaz JSON, un paso por petición, media / p99 por paso; semáforos activados; demanda en marcha):

| Mapa | Coches | Gestionados | Media / p99 (ms) | Cuerpos (máx.) |
|---|---|---|---|---|
| 4x4 | 200 | 4 | 0.163 / 0.249 | 29 |
| 4x4 | 800 | 4 | 0.538 / 0.708 | 64 |
| 4x4 | 1500 | 4 | 0.868 / 1.050 | 64 |
| 12x12 | 1600 | 4 | 1.081 / 1.505 | 32 |
| 12x12 | 3200 | 0 | 0.499 / 1.261 | 0 |
| 12x12 | 3200 | 4 | 2.019 / 3.226 | 50 |

Presupuesto de referencia: 8,33 ms por paso (2x tiempo real). Ninguna combinación lo supera: el peor p99 fue 3,2 ms (3 200 coches, demanda en marcha, 4 gestionados). El coste crece linealmente con los coches y con los cuerpos. La rejilla 4x4 solo admite 1 552 coches con la semilla 1, por eso 1 600 y 3 200 se miden en una 12x12 sintética (no es una red real).

**Topes:** `max_traffic_vehicles` de 256 a 2 048 (núcleo 4 096); `max_traffic_bodies` se queda en 64.

**Godot sin ventana y sin GPU** (`drive()` por fotograma, 4x4 con 110 semáforos): 200 coches 0,60 ms en release y 1,66 ms en depuración; 1 500 coches 2,78 ms en release y 9,7 ms en depuración. 2 048 coches (≈ 3,8 ms en release) es una **extrapolación lineal**, no una medida.

## 4. Colisiones y nivel de detalle

**Nivel de detalle.** Todo el mapa son agentes cinemáticos ligeros sobre carriles. Solo el tráfico a 40 m o menos (`near_radius`) de un vehículo gestionado (jugador, otro jugador o API) recibe un cuerpo de Rapier, y lo pierde pasados 60 m (`far_radius`); entre ambos radios conserva lo que tenía (histéresis). El tope es `max_traffic_bodies` (64): si hay más candidatos, ganan los que ya tienen cuerpo y luego los más cercanos. Sin gestionados no hay física de tráfico. El coste es O(vehículos × gestionados) por paso.

**Choques.** El cuerpo de un coche que circula es una caja cinemática que sigue al agente. Si un gestionado lo toca con un impulso de al menos 300 N·s, el coche pasa a siniestro: deja de ser agente de carril en ese mismo paso, libera su reserva de cruce y su cuerpo pasa a dinámico y conserva la velocidad. Durante `wreck_seconds` (10 por defecto) es un obstáculo que los coches de carril ven como líder parado, y después otro coche lo sustituye. Cada golpe se anota en `collisions` de `get_traffic`. El tráfico no entra en grabaciones ni reproducciones.

## 5. Resumen de verificación

**Comprobaciones que se ejecutaron.** `bash ci/check.sh` pasó en cada tarea de código (H2-2, H2-3, H2-4, H2-5, H2-6, H2-7, H2-9), y el padre repitió tests concretos de cada una (sim-traffic, demanda, equivalencia, tope, humo de Godot, sim-physics, sim-api). La matriz de capacidades (`docs/CAPABILITY_MATRIX.md`) se genera de los binarios reales y enumera los tests de cada operación. Para el prototipo P2P, `bash ci/check.sh` pasó entero (fmt, clippy, tests, aislamiento de red, G01).

**Revisiones nativas.** H2-2/H2-3, H2-4, H2-7 y H2-9 fueron aprobadas por la revisión nativa. H2-5 y H2-6 **no** se revisaron de forma nativa: las cubre su `ci/check.sh` completo. El prototipo P2P tampoco pasó revisión nativa.

**Orden de los tests, sin ocultarlo.** Los tests de H2-2/H2-3, H2-5 y H2-9 se escribieron después del código; **no se observó RED previo**. En H2-3 se compensó con dos mutaciones comprobadas y revertidas. En otras tareas el rojo fue solo de compilación (API nueva) o los tests se escribieron junto al código (ver `docs/TEST_REPORT.md`). H2-6 fijó el estado antes de cambiar el código (`equivalence`, 3 000 pasos, cuatro semillas, tres escenarios) y el valor no varió.

**Lo que NO se ha verificado:**

- Nadie lo ha visto con GPU más allá de la prueba manual rápida del propietario (tráfico y choques). No hay verificación visual sistemática; la lista de comprobación está en `docs/TEST_REPORT.md`.
- Los 1 000 coches o más nunca se han dibujado; el coste de pintar tantas instancias de `MultiMesh` no está medido, y 2 048 no se ha corrido en Godot.
- La línea de demanda del HUD (hora, factor, fuente del perfil) no se ha verificado visualmente.
- P2P: nunca se probó con dos máquinas reales, NAT, routers ni relés. Todo se midió en `127.0.0.1` con retardo, pérdida y jitter simulados dentro del proceso.
- Las medidas son de una sola máquina, y las de P2P son de una sola pasada por orden, sin intervalos de confianza.

## 6. Límites conocidos y asuntos abiertos

- **Extracto real del Eixample: hecho en H2-10, con límites.** La zona es pequeña (unas 4x4 manzanas), se dejaron fuera las `living_street` (42 vías, p. ej. Consell de Cent), el mayor componente conexo del grafo de carriles es el 6 %, el interbloqueo físico de tramas de calles de un sentido con manzanas muy cortas sigue sin resolver, el test sobre el extracto no corre en `ci/check.sh` (sin `data/raw/`) y el propietario aún no lo ha visto en Godot. Las medidas de H2-6 (escala) no se repitieron sobre este mapa; las de tráfico real están en `docs/OSM_IMPORT.md`.
- **Aparición brusca (pop-in) en la sustitución:** un coche retirado se repone de golpe al principio de un carril libre; sin resolver.
- **Una sola curva de demanda** por mapa, sin origen-destino ni cambios de carril, y sin tecla de reloj en Godot (se usa `time_scale`).
- **Detección de siniestros solo en línea recta:** los coches de carril ven un siniestro únicamente si está delante, a menos de 120 m y solapa lateralmente; en una curva cerrada o dentro de un cruce puede verse tarde o no verse.
- **El tráfico no choca con el tráfico** ni con cajas fijas, y un siniestro puede salir de la calzada hacia el suelo plano.
- **Primer contacto:** el coche aún es una pared cinemática en ese paso; el impulso notificado es el de una pared.
- **`max_traffic_bodies` = 64:** con 4 gestionados se alcanza el tope; no se ha probado un valor mayor.
- **Coste de `get_traffic` en JSON:** unos 19 a 20 ms con 3 200 coches y 7 ms con 1 500; una respuesta de 2 048 coches pesa más de un megabyte. Un cliente que lo pida a 60 Hz no cabe; Godot no lo hace.
- **Semáforos:** sin flechas de giro, sin detección de vehículos, sin ola verde, sin fase peatonal.
- **Reproducibilidad entre máquinas:** el determinismo de Rapier vale en la misma compilación y plataforma.
- **P2P:** solo dos nodos, sin reconexión tras un relevo, sin NAT ni relés, sin prevención de trampas, 181 crates de terceros y 24 MB de binario. La regla de choques por réplica reproduce la latencia como discrepancia física (unos 0,5 m por cada 100 ms a 15 m/s). El tráfico no se reparte entre equipos: eso está fuera de H2.

## Siguientes pasos recomendados

1. Ver el mapa real en Godot (`simctl map install assets/maps/eixample/eixample.carsymmap`), valorar si se incluyen las `living_street`, y repetir las medidas de H2-6 sobre él. La atribución ODbL ya está registrada (`assets/maps/eixample/ATTRIBUTION.md`).
2. Una pasada visual con GPU: 200, 1 000 y 1 500 coches, la línea de demanda del HUD y la lista de `docs/TEST_REPORT.md`.
3. Empezar H3, y decidir antes con el propietario: quién simula qué en P2P (`docs/P2P_PROTOTYPE.md`, recomendaciones 2 a 5), la prueba con dos máquinas reales y si se usan datos de Open Data BCN para calibrar la demanda (licencia CC BY 4.0 ya leída).
