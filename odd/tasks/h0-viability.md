# H0: viabilidad y auditoría

Rama: `feature/h0-viability` (desde `develop`). Fuente: `InitialPrompt.md` §16 y diseño §8.

## Objetivo

Demostrar con evidencia que la arquitectura es viable antes de construir producto (H1).

## Reglas

Directivas D01–D12 y `AGENTS.md`. Test primero cuando exista un resultado comprobable. Un PASS exige pruebas ejecutadas; BLOCKED no es PASS. Cada área la verifica un Critic que no la construyó.

## Entorno observado (2026-12-08)

- Rust 1.99.1, Godot 4.7.2, NDK 30.0.16248370, target `aarch64-linux-android` instalado. 28 hilos, 31 GiB.
- Sin dispositivo adb: las pruebas en Quest quedan BLOCKED.
- Sin plantillas de exportación de Godot.
- Sin remoto git.
- Versiones publicadas: rapier3d 0.36.1, godot (gdext) 0.5.6 (MPL-2.0), rmcp 3.12.1, clap 4.6.10, roxmltree 0.21.2.

## Tareas

Ruta: "delegada" = un subagente escritor o explorador.

- [ ] H0-1 Workspace Cargo, `sim-core` (reloj fijo, IDs, semillas, comandos, snapshots) y cortafuegos de dependencias (G09). Delegada.
- [ ] H0-2 Auditoría de CARLA 1.0: commit fijado, matriz REUSE/WRAP/PORT/…, licencias. Delegada.
- [ ] H0-3 `sim-map`: importar un OpenDRIVE a un grafo de carriles, con fixtures. Delegada.
- [ ] H0-4 `sim-physics`: prototipo de vehículo por raycast con Rapier, headless y repetible. Delegada.
- [ ] H0-5 `sim-api` y CLI `simctl` mínima con salida JSON. Delegada.
- [ ] H0-6 Servidor MCP mínimo por stdio sobre los mismos servicios (G05 parcial). Delegada.
- [ ] H0-7 `godot-bridge` (GDExtension) y escena con el vehículo controlado desde Rust. Delegada.
- [ ] H0-8 Compilación ARM64 Android del puente; prueba en Quest (BLOCKED sin hardware).
- [ ] H0-9 Exportar un recurso de CARLA autorizado (depende de H0-2).
- [ ] H0-10 Critics independientes y pruebas G01, G02, G09.

## Criterios de aceptación

- El núcleo, la CLI y MCP compilan y se ejecutan sin Godot ni pantalla (G01, G02).
- CI local rechaza una dependencia prohibida introducida a propósito (G09).
- Un XODR se importa y sus carriles se comprueban contra valores conocidos.
- La misma semilla y los mismos comandos producen los mismos snapshots en esta plataforma.
- La matriz de reutilización cita rutas y licencias reales del commit fijado.

## Entrega

Estrategia: `ask-on-risk`. Se pospone la decisión de PRs encadenados hasta que exista un remoto.

## Evidencia

(Se completa por tarea: comandos, resultados, commit y evaluación RDD.)

## Pendiente

- Espejo en Engram (`odd/h0-viability/tasks`): pendiente; el hook `engram hook claude-pre-tool-use` impide guardar en auto mode.
- "Servidor multiusuario" (`AGENTS.md`): no figura en el diseño ni en el prompt; alcance por definir antes de H1.

## Siguiente paso

H0-1 y H0-2 en paralelo.
