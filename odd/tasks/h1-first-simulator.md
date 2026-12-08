# H1: primer simulador autónomo

Rama: `feature/h1-first-simulator` (desde `develop`). Fuente: `InitialPrompt.md` §6, §12, §16 y diseño §4, §6, §8.

## Objetivo

Descargar, ejecutar, elegir mapa y vehículo, y conducir sin conexión sobre una carretera generada desde OpenDRIVE, con el núcleo, la CLI y MCP operando sobre el mismo mapa.

## Reglas

Directivas D01–D12 y `AGENTS.md`. Test primero cuando exista un resultado comprobable. BLOCKED no es PASS. Cada área la verifica un Critic que no la construyó. No se distribuye contenido de CARLA sin procedencia verificada: el mapa incluido será propio.

## Tareas

- [ ] H1-1 Backlog de H0: altura de spawn, límite de eventos del snapshot, spawn con ruedas dentro de obstáculos, cortafuegos por origen del paquete. Delegada.
- [ ] H1-2 Superficie de carretera desde OpenDRIVE (con elevación) como geometría y colisión en Rust; el coche conduce sobre ella. `Town01.xodr` como prueba local, fuera del repo. Delegada.
- [ ] H1-3 `sim-assets`: paquete de mapa versionado (manifiesto, hashes, puntos de aparición), validación e instalación local, vía CLI y MCP. Mapa pequeño propio. Delegada.
- [ ] H1-4 Godot: menú de mapa y vehículo, render de la carretera desde la geometría del núcleo, cámaras exterior e interior, HUD. Delegada.
- [ ] H1-5 Distribución offline Linux y Windows. Requiere plantillas de exportación de Godot. La prueba en Windows real puede quedar BLOCKED.
- [ ] H1-6 Critics independientes y pruebas G01, G02, G03, G07 (Linux), G08.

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
- Descarga de plantillas de exportación de Godot (necesaria en H1-5).

## Evidencia

(Por tarea.)

## Siguiente paso

H1-1 y H1-2.
