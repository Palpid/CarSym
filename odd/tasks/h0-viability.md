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

- [x] H0-1 Workspace Cargo, `sim-core` (reloj fijo, IDs, semillas, comandos, snapshots) y cortafuegos de dependencias (G09). Delegada.
- [x] H0-2 Auditoría de CARLA 1.0: commit fijado, matriz REUSE/WRAP/PORT/…, licencias. Delegada.
- [x] H0-3 `sim-map`: importar un OpenDRIVE a un grafo de carriles, con fixtures. Delegada.
- [x] H0-4 `sim-physics`: prototipo de vehículo por raycast con Rapier, headless y repetible. Delegada.
- [x] H0-5 `sim-api` y CLI `simctl` mínima con salida JSON. Delegada.
- [x] H0-6 Servidor MCP mínimo por stdio sobre los mismos servicios (G05 parcial). Delegada.
- [x] H0-7 `godot-bridge` (GDExtension) y escena con el vehículo controlado desde Rust. Delegada.
- [ ] H0-8 Compilación ARM64 Android del puente; prueba en Quest (BLOCKED sin hardware).
- [x] H0-9 Exportar un recurso de CARLA autorizado (depende de H0-2).
- [x] H0-10 Critics independientes y pruebas G01, G02, G09.

## Criterios de aceptación

- El núcleo, la CLI y MCP compilan y se ejecutan sin Godot ni pantalla (G01, G02).
- CI local rechaza una dependencia prohibida introducida a propósito (G09).
- Un XODR se importa y sus carriles se comprueban contra valores conocidos.
- La misma semilla y los mismos comandos producen los mismos snapshots en esta plataforma.
- La matriz de reutilización cita rutas y licencias reales del commit fijado.

## Entrega

Estrategia: `ask-on-risk`. Se pospone la decisión de PRs encadenados hasta que exista un remoto.

## Evidencia

### H0-1 (b5f092a, f5d0d27)

- `bash ci/check.sh`: exit 0; 14 pruebas de `sim-core` y 6 del cortafuegos.
- G09: una dependencia `godot` temporal hizo fallar CI (exit 101); revertida, exit 0.
- RDD: riesgo alto, concedida y aprobada (`review-f679be7e364775f5`), sin hallazgos bloqueantes.
- Seguimiento no bloqueante: R3-001 y R3-002 (dos pruebas que no demuestran lo que dicen), R3-003, R3-004, R2-001, R2-002.
- Convenciones adoptadas: mundo diestro con Z arriba (OpenDRIVE), yaw antihorario desde +X, `steer` positivo = izquierda.
- Límite pendiente: la cola de entradas futuras no tiene tope (G11).
- Falta el Critic independiente que ejecute el artefacto (H0-10).

### H0-2

- CARLA tag `1.0` = `3ea166118d2c3c094b13b15c5b7a66a9a279998d` (verificado con `git ls-remote`). Informes: `docs/CARLA_REUSE_MATRIX.md`, `docs/CARLA_LICENSES.md`.
- Auditoría estática: no se compiló ni ejecutó CARLA. Arte sin permiso de redistribución verificado.
- H0-9 en riesgo: exportar `.uasset` requiere el editor de Unreal.

### H0-3 (430d486, db4d648)

- `bash ci/check.sh`: exit 0 (firewall 6, sim-core 17, sim-map 28). R3-001..004 y R2-001..002 corregidos.
- Sin probar con mapas reales o de CARLA. Solo carriles `driving`; `poly3`/`paramPoly3` se rechazan.
- Falta Critic independiente (H0-10) y entrada de roxmltree en los avisos de terceros.
- RDD: riesgo medio, revisión omitida por el propietario.

### H0-4 (d9776f4, 8450b9f, 3a8924e)

- `bash ci/check.sh`: exit 0 (74 pruebas). `rapier3d-f64` 0.36.1; `sim-core` sigue sin depender de Rapier.
- Rendimiento (Xeon E5-2680 v4, un hilo, máquina con carga, sin contactos): ~120 000 ticks/s con 1 vehículo, ~2 750 con 100.
- Gravedad aplicada como impulso por paso: la gravedad normal de Rapier sesgaba la suspensión. Cualquier cuerpo dinámico futuro necesitará la suya.
- Sin curva de par, marchas reales, diferencial, resistencias ni pendientes. Repetibilidad comprobada solo en esta máquina.
- Falta Critic independiente (H0-10) y entrada de Rapier en los avisos de terceros.
- RDD: riesgo medio, aprobada (`review-eca920c323058330`). Seguimiento: R3-001 (el límite de estabilidad ignora balanceo y cabeceo) y R3-002 (tracciones Front y All sin probar).

### H0-5 y H0-6 (8eb9ff1, 0102898, 2293b69, afcd6f7, c085a21)

- `bash ci/check.sh`: exit 0, 120 pruebas, con `CARGO_TARGET_DIR` en tmpfs y sin info de depuración. En `target/` sobre `/desarrollo2` (disco USB) el enlazado no terminaba en 17 minutos.
- G02 con `env -i`: `simctl` y el servidor MCP funcionan sin pantalla. G03 parcial: API, CLI y MCP dan resultados idénticos (falta Godot).
- 14 capacidades. R3-001 y R3-002 de H0-4 corregidos; además se rechazan geometrías que oscilan en guiñada por un límite de Rapier.
- RDD: riesgo medio, revisión omitida por el propietario. Lo cubrirá el Critic de H0-10.
- Gaps: física solo en plano; MCP procesa en serie sin límite de peticiones en vuelo; CLI sin timeout ni cancelación; carrera comprobar/abrir en la raíz de ficheros; G05 y G11 parciales.

### H0-7 y H0-8 (00d8a1e, 130c619, d7aed23, 4c2d21e)

- `bash ci/check.sh`: exit 0, 135 pruebas más la prueba de humo de Godot. G01 (`ci/g01-delete-godot.sh`) pasa. G03 incluye Godot con snapshots idénticos.
- Captura revisada: coche, obstáculo, líneas y HUD se renderizan en Linux. Nadie ha conducido a mano; el mando solo se probó con eventos sintéticos.
- H0-8: compilación ARM64 (`.so`, 9,7 MB) correcta. APK y Quest BLOCKED: la librería nunca se cargó en un dispositivo. H0-8 queda sin marcar.
- `godot --headless --import` aborta en un clon limpio; `ci/build-godot-bridge.sh` lo evita. Ejecutarlo antes de abrir el proyecto.
- El toolchain fijado no incluye el target Android; se compiló con `stable`.
- RDD: riesgo alto, revisión omitida por el propietario. Lo cubrirán los Critics de H0-10.

### H0-9: bloqueo inicial (resuelto, ver `docs/ASSET_EXPORT_SPIKE.md`)

- Exportar un `.uasset` de CARLA requiere el editor de Unreal; no se encontró `UnrealEditor` en la máquina y la procedencia del arte sigue sin verificar. Desbloqueo: instalar UE 5.8 y confirmar licencia, o sustituir el criterio por una exportación desde la herramienta Digital Twin.

### H0-10, ronda 1 de Critics (2026-12-08): FAIL

- Críticos: el parser se cuelga con muchos atributos (3,1 MB, >90 s de CPU); dos coches de frente a alta velocidad se atraviesan.
- Altos: una petición puede bloquear el servidor MCP ~70 min (extrapolado); eventos sin límite en `sim-core`; spawns inválidos aceptados.
- Medios: eventos perdidos a partir de 1000; cortafuegos por lista negra (deja pasar `sdl3`, `gtk4`, …); campos desconocidos aceptados; peticiones MCP reordenadas; carriles de rampa ausentes; validación de mapa que no muestrea todo el carril; especificaciones que vuelcan el coche.
- Pasan: G01, G02, G03, determinismo en la misma máquina, geometría OpenDRIVE, Godot sin autoridad.

### H0-10, correcciones de la ronda 1 (1254c37 … cf309ab)

- `bash ci/check.sh`: exit 0, "PASSED: every check ran" (incluye Godot y G01). Detalle en `docs/TEST_REPORT.md`.
- Abierto: colisiones probadas hasta 300 m/s de aproximación; un paso de simulación no se puede interrumpir; las líneas MCP ilegibles no reciben respuesta; `paramPoly3` sin soporte; peor tick sin medir.
- Pendiente: reverificación por un Critic.

### H0-10, ronda 2: sin defectos críticos ni altos

- Cumplidos: G01, G02, G03, G09, importación XODR contra valores conocidos y repetibilidad en esta plataforma. La matriz de CARLA la comprobó por muestreo el primer Critic.
- Backlog para H1: altura de spawn sin límite real (medio); `get_world_snapshot` devuelve hasta 4096 eventos; el cortafuegos identifica paquetes solo por nombre; spawn con ruedas dentro de una caja baja; solape de hasta 0,72 m a 138 m/s; posible falso rechazo por límite de namespaces; claves JSON duplicadas en MCP.
- `/tmp` se llena con varias compilaciones a la vez.
- RDD de las correcciones: riesgo alto, revisión omitida por el propietario.

## Decisiones del propietario
- 2026-12-08: el propietario autoriza la prueba de extracción de una malla del paquete oficial de CARLA 1.0, fuera del repositorio.

- 2026-12-08: primero Godot de escritorio; las pruebas en Quest se hacen después. La compilación ARM64 (H0-8) se mantiene en H0. La prueba en dispositivo sigue BLOCKED y no cuenta como PASS.

## Pendiente

- Espejo en Engram (`odd/h0-viability/tasks`): pendiente; el hook `engram hook claude-pre-tool-use` impide guardar en auto mode.
- "Servidor multiusuario" (`AGENTS.md`): no figura en el diseño ni en el prompt; alcance por definir antes de H1.

## Siguiente paso

H0 cerrado salvo la prueba en Quest (H0-8). Decidir integración en `develop` y planificar H1.
