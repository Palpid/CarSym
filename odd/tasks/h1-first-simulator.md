# H1: primer simulador autónomo

Rama: `feature/h1-first-simulator` (desde `develop`). Fuente: `InitialPrompt.md` §6, §12, §16 y diseño §4, §6, §8.

## Objetivo

Descargar, ejecutar, elegir mapa y vehículo, y conducir sin conexión sobre una carretera generada desde OpenDRIVE, con el núcleo, la CLI y MCP operando sobre el mismo mapa.

## Reglas

Directivas D01–D12 y `AGENTS.md`. Test primero cuando exista un resultado comprobable. BLOCKED no es PASS. Cada área la verifica un Critic que no la construyó. No se distribuye contenido de CARLA sin procedencia verificada: el mapa incluido será propio.

## Tareas

- [x] H1-1 Backlog de H0: altura de spawn, límite de eventos del snapshot, spawn con ruedas dentro de obstáculos, cortafuegos por origen del paquete. Delegada.
- [x] H1-2 Superficie de carretera desde OpenDRIVE (con elevación) como geometría y colisión en Rust; el coche conduce sobre ella. `Town01.xodr` como prueba local, fuera del repo. Delegada.
- [x] H1-3 `sim-assets`: paquete de mapa versionado (manifiesto, hashes, puntos de aparición), validación e instalación local, vía CLI y MCP. Mapa pequeño propio. Delegada.
- [x] H1-4 Godot: menú de mapa y vehículo, render de la carretera desde la geometría del núcleo, cámaras exterior e interior, HUD. Delegada.
- [x] H1-5 Distribución offline Linux (plantillas de exportación de Godot). Windows queda pospuesto por decisión del propietario (2026-12-08).
- [ ] H1-6 Critics independientes y pruebas G01, G02, G03, G07 (Linux), G08.
- [x] H1-7 Grabación y repetición (G08) por API, CLI, MCP y Godot. Delegada.
- [x] H1-8 Barreras y obstáculos en el circuito; coste de validación y listado de paquetes; FIFO, mapa sin carreteras, ids reservados y `.partial` huérfanos. Delegada.

## Criterios de aceptación

- El coche recorre el mapa incluido sin atravesar ni abandonar la superficie por errores de geometría; carretera visual, física y grafo coinciden dentro de una tolerancia explícita.
- CLI y MCP cargan el mismo paquete y reproducen los mismos snapshots que Godot.
- La distribución Linux arranca en un entorno limpio sin Rust ni Godot instalados y sin red.

## Entrega

Estrategia `ask-on-risk`; sin remoto, no hay PRs.

## Pendiente

- Remoto git: pospuesto por el propietario (2026-12-08).
- Prueba en Quest (H0-8).
- "Servidor multiusuario": alcance por definir.
- Distribución Windows: pospuesta. Sin ella H1 no cumple su alcance completo (§16: Windows y Linux).

## Evidencia

### H1-1 y H1-2 (71c85d1 … 44ae2f4)

- `bash ci/check.sh`: exit 0, "PASSED: every check ran".
- Sondeo local con `Town01` (no incluido en el repo): 23.725 triángulos, 5-14 ms de generación, 124 rutas (24,4 km) sin fallos, error de altura máximo 0,008 m, lateral 0,69 m.
- Cambios de contrato: se elimina `unsupported_elevation` con `api_version` 1; el spawn por carril queda medio coche dentro de la entrada.
- RDD: riesgo medio, revisión omitida por el propietario.
- Gaps: sin peralte, bordillos, terreno ni marcas; fuera de la carretera hay un plano 0,1 m bajo el punto más bajo; pendientes solo probadas con fixtures; Godot aún no dibuja la superficie.

### H1-3 y H1-4 (6d7e8c8 … 65ed9c7)

- `bash ci/check.sh`: exit 0, "PASSED: every check ran" (incluye smoke de Godot y G01).
- RDD: riesgo alto; la revisión no pudo ejecutarse (`lens_context_budget_exceeded`). El propietario acepta el cambio sin revisión (2026-12-08). No hay aprobación de revisión.
- H1-6 debe atacar expresamente la validación de paquetes de mapa.
- Capturas revisadas: menú, vista exterior e interior. Gráficos esquemáticos: coche de cajas, sin marcas viales ni barreras.
- Pendiente: licencia propia del código y contenido sin elegir; mando físico, diálogo de archivo y conducción por una persona sin probar.

### H1-5 (d62ce47 … 039c630)

- `dist/carsym-0.1.0-linux-x86_64.tar.gz` (37 MB), glibc 2.35 o superior. `bash ci/dist-smoke.sh` repetido por el coordinador: "PASSED: clean environment (not a clean machine)".
- Pendiente: máquina limpia real (G07), grabación y repetición (G08, no existe todavía), licencia propia.
- RDD (4 revisores): aprobada y reconocida (review-c0009d38d38e4ff7). Sin bloqueos; para más adelante, 2 avisos (`ci/dist-smoke.sh:113`, `ci/dist-assets/smoke_dist.gd:17`) y 10 sugerencias.
- Prueba humana (2026-12-08): el propietario condujo con la versión de desarrollo: "Las cajas feas se sienten bien".

### H1-6, ronda 1

- PASS: paquetes maliciosos (sin escapes, sobrescrituras ni caídas), 343.464 muestras de superficie sin huecos, conducción con los tres vehículos, G01, G02 (limitado), G03 en 12 casos, contenido del tarball.
- FAIL: G08 no existe. BLOCKED: G07 en máquina limpia.
- Defectos: coste de validación y `list` (medio), sin barreras ni obstáculos (medio-bajo), FIFO, mapa sin carreteras válido, ids reservados, `.partial` (bajos).

### H1-7 y H1-8 (730e4e5 … c70a10f)

- `bash ci/check.sh` repetido por el coordinador: exit 0, "PASSED: every check ran". `dist/` regenerado y probado por el Builder.
- G08: grabación en Godot reproducida por API, CLI y MCP con hashes idénticos, y a la inversa (misma compilación y plataforma).
- Gaps: no se graban `.xodr` sueltos; máximo 36.000 ticks; dos compilaciones con la misma versión no se distinguen; sin prueba humana de barreras ni repetición.

### H1-6, ronda 2

- PASS: listado barato sin cargar contenido no validado, costes acotados, FIFO, mapas sin carreteras, ids reservados, limpieza de `.partial`, tarball reproducible, G08 en 60 conducciones aleatorias.
- FAIL: las barreras enganchan al coche al rozar con ángulo pequeño (alto); una grabación hostil supera el límite de 128 actores (medio); grabaciones sin puntos de control se aceptan (bajo).
- Decisión del propietario (2026-12-09): una sola ronda de arreglos, sin más Critics, y cerrar H1.

### H1-9 (dbb5539, 152dac1)

- Barreras sin enganches (contactos de unión ignorados), replays hostiles acotados, puntos de control obligatorios.
- `bash ci/check.sh` repetido por el coordinador: "PASSED: every check ran". Sin tercera ronda del Critic, por decisión del propietario.
- RDD: riesgo alto, revisión omitida por el propietario.
- H1 cerrado con huecos conocidos: Windows, máquina limpia real (G07), licencia propia, prueba humana de barreras y repetición.

## Siguiente paso

Prototipo P2P de dos equipos (ver `odd/tasks/h2-traffic-p2p-decisions.md`).
