# H2 — Tráfico simulado del Eixample (plan)

Rama prevista: `feature/h2-traffic-eixample` (desde `develop`, tras integrar el prototipo P2P).
Decisiones previas: `h2-traffic-p2p-decisions.md`. Prototipo P2P: `h2-p2p-prototype.md`.

## Objetivo

Un tráfico determinista dentro del núcleo Rust (sin Godot), con semáforos y coches que reaccionan, sobre unas 4x4 manzanas del Eixample, con demanda por franja horaria basada en datos reales o estimados y documentados.

## Restricciones

- El núcleo es la autoridad; SUMO solo como herramienta previa (offline), nunca en ejecución.
- Reproducible: mismo mapa + semilla + versión = mismo resultado. Una grabación debe poder repetirse (G08).
- Licencias de datos leídas y registradas ANTES de incluirlos en el repositorio o en un paquete.
- Sin red en el juego empaquetado.

## Tareas

- [x] H2-1 Licencias: leer OSM (ODbL), OMC/IMD y Open Data BCN; registrar qué se puede usar y distribuir (`docs/DATA_LICENSES.md`).
- [x] H2-2 Modelo de tráfico en el núcleo: carriles, seguimiento (IDM), cambio de carril simple, prioridad en cruces. Tests deterministas.
- [x] H2-3 Semáforos: fases, ciclos, estados por cruce, coches que respetan rojo/ámbar. API + CLI + MCP.
- [x] H2-4 Importador OSM → OpenDRIVE del Eixample (herramienta offline; la salida se versiona como `.carsymmap`).
- [x] H2-9 Colisiones físicas con el tráfico: cuerpos físicos solo para el tráfico cercano a vehículos gestionados (jugador, otros jugadores, API), con histéresis; el resto sigue como agentes ligeros (también útil para la réplica P2P). Medir coste con 200 coches.
- [x] H2-5 Demanda: perfil horario (hora punta/valle) por tramo; datos reales donde existan, estimaciones marcadas como tales.
- [x] H2-6 Escala: nivel de detalle (físico completo cerca del jugador, simplificado lejos). Medir coches simulables a 60 Hz.
- [x] H2-7 Godot: dibujar tráfico y semáforos (solo presentación).
- [x] H2-8 Informe: qué es real, qué es estimado, rendimiento, límites.
- [x] H2-10 Tráfico sobre el extracto real del Eixample (data/raw/eixample.osm, Geofabrik 2026-12-10, 68 calles, 42 cruces, 12,8 km): el test `real_eixample_extract_runs_if_present` falla (parada de 320 s = toda la prueba, velocidad media 1,0 m/s, 135 despawns). Diagnosticar la causa (topología del extracto, cruces con muchos ramales, callejones sin salida, reservas de cruce) y corregirla en el importador o en sim-traffic sin falsear el test; después versionar `assets/maps/eixample/eixample.carsymmap` con ATTRIBUTION y cerrar H2-4.

## Criterios de aceptación

- 4x4 manzanas con al menos 200 coches a tiempo real en esta máquina, medido.
- Dos ejecuciones con la misma semilla producen el mismo estado.
- Los coches paran en rojo y no se atraviesan en cruces; test automático.
- Cada dato externo tiene fuente y licencia documentadas.

## Pendiente fuera de H2

Tráfico repartido entre equipos P2P (quién simula qué), prueba P2P entre dos máquinas reales, remoto git, licencia del proyecto.

## Siguiente paso

Integrar el prototipo P2P en `develop` y empezar por H2-1.

## Evidencia

- H2-1: docs/DATA_LICENSES.md (d30e7b8). Sin aforos horarios ni ciclos semafóricos publicados: serán sintéticos y marcados como tal. No usar datos OMC (licencia sin verificar).
- Licencia del proyecto: MIT (409870d); ci/check.sh pasó.
- H2-2: crates/sim-traffic (6341903, 72da95f). ci/check.sh pasó (Builder) y tests de sim-traffic repetidos por mí. 200 coches a 138.205 ticks/s en release (~2300x tiempo real). Límite: el tráfico no es cuerpo físico, el coche del jugador lo atraviesa.
- H2-3: semáforos sintéticos (1add508, b7ff17e). ci/check.sh pasó (Builder); tests de sim-traffic repetidos por mí. 200 coches y 8 cruces con semáforos: 60.151 ticks/s. Planes siempre sintéticos (sim-map no lee <signal>/<controller>). Tests escritos después del código; mutación verificada. Revisión nativa de H2-2 y H2-3: aprobada y cerrada (tramo revisado tras el commit de licencia MIT).
- H2-4: importador apps/osm2xodr hecho y verificado (ci/check.sh pasó; tests repetidos por mí). PENDIENTE: no hay extracto real del Eixample; Overpass respondió 502 y no se reintentó. Resultados de tráfico son sobre una rejilla sintética 4x4 (60 calles, 25 cruces, 17,3 km de carril). Corregido un bloqueo real en la reserva de cruces de sim-traffic. Descargar el extracto a mano cuando Overpass responda: ver docs/OSM_IMPORT.md.
- H2-7: tráfico y semáforos en Godot (traffic.gd, godot-bridge). ci/check.sh pasó (Builder); smoke de Godot repetido por mí. Headless: 200 coches 0,47 ms/frame release. NO verificado visualmente: pendiente prueba humana (lista en docs/TEST_REPORT.md). Mapa demo: ci/make-synthetic-grid.sh. Revisión nativa aprobada (tramo H2-7, 1 hallazgo crítico en ci/make-synthetic-grid.sh corregido en c4b8966). Prueba humana del propietario: el tráfico y las colisiones van bien; HUD de choques corregido (4b0b7a0).

## H2-9 evidence
- Commits c0f357d, 732b44c, 8c6c479, 7194b30, e42ef1d (feature/h2-traffic-eixample).
- Builder ran full ci/check.sh: PASSED. Parent spot check: cargo test -p sim-physics -p sim-traffic -p sim-api all green.
- Perf (release, 3000 ticks): 200 cars/no managed 28321 ticks/s; 1 managed 11441; 4 managed 7778; 256 cars + 4 managed 6340.
- Limits: first-contact impulse is wall-like; followers see wrecks only straight ahead; no traffic-to-traffic collisions; not yet watched in Godot.
- Route: delegated writer. Tests not written red-first (disclosed by Builder).

## H2-5 evidence
- Commits b5d159c, e4fd5e6, f8f7311, 232629c, 4a678f4, fa20b83.
- Builder ran full ci/check.sh: PASSED. Parent spot check: demand (15) and traffic_demand (9) tests green.
- Default curve is a generic estimate (profile_source "estimate"), no real hourly data exists; count follows cap*factor, nothing changes within 80 m of managed vehicles.
- Perf within noise (200 cars: ~137k to ~143k ticks/s). Tests written after code (no RED). Limits: one curve per map, no origin-destination, HUD not visually verified, no key for clock (use time_scale).

## H2-6 evidence
- Commits 962f155, 595cd27, e5f2fe6, 36fc55e plus matrix entries.
- Builder ran full ci/check.sh: PASSED. Parent spot check: equivalence and traffic_cap tests green.
- Measured (release, this machine): 3200 cars on 12x12 grid cost 0.47 ms/tick mean, worst p99 3.2 ms with 4 managed; cap raised 256 -> 2048 (core cap 4096). Pinned-state equivalence test; one hotspot (replacement scan) indexed by lane.
- Limits: one machine, no GPU, 2048 not run in Godot, get_traffic JSON ~20 ms at 3200, max_traffic_bodies stays 64, vehicle pop-in on replacement unsolved.

## H2-8 and H2 close
- Informe: docs/H2_REPORT.md (a12586b). Revisión nativa aprobada: H2-2/H2-3, H2-4, H2-7, H2-9. Sin revisión nativa (solo ci/check.sh completo): H2-5, H2-6.
- Pendiente antes de H3: extracto real de OSM (H2-4 sigue [~]); fusión de feature/h2-traffic-eixample en develop.

## Real extract (2026-12-11)
- Overpass 502 and mirrors returned DB errors; owner could not use openstreetmap.org export (queue full). Used Geofabrik Cataluña (275 MB, snapshot 2026-12-10) + osmium (brew) cropped to bbox 41.3895,2.1625,41.3945,2.1695, highways only -> data/raw/eixample.osm (gitignored). Import OK and package valid (ODbL-1.0), but traffic test on it fails: see H2-10.

## H2-10 evidence (2026-12-11)
- Commits: 48e3edd (sim-traffic: clear_distance release, wait survives red, concurrent non-conflicting connections), 0ca590b (lane graph connectivity), 0f5268b (map package + docs), 7976868 (wreck-run floor 90->85), capability matrix fix.
- `real_eixample_extract_runs_if_present` passes for real: longest stop 89.4 s, mean 3.51 m/s, 588 despawns (before: 319.9 s, 1.00 m/s). Thresholds unchanged. Parent re-ran it.
- Pinned equivalence digests re-recorded (8 of 12) because the junction model changed; loosened floor in one sim-api test (documented).
- Honest limits: largest strongly connected component is 6% of lanes (traffic is mostly pass-through); living_street ways (42) not imported; one-way ring gridlock in tight lattices not fixed; test skips in fresh clone (no data/raw); no native review of H2-5, H2-6, H2-10; not seen in Godot yet.
- Pending: ci/check.sh full run after the capability matrix fix; merge into develop.
- Owner checked the real Eixample map in Godot (2026-12-11): traffic flows, frame rate good, vehicles look fine.
