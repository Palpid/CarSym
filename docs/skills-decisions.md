# Registro de decisiones sobre skills externas

Reglas aplicables: `AGENTS.md`, sección "Gobierno de skills externas".

## Revisiones fijadas

`skills-lock.json` guarda el commit y el hash de cada skill.

| Origen | Skills | Commit |
|--------|--------|--------|
| `gamedev-skills/awesome-gamedev-agent-skills` | 80 | `38c4a0267b7fc7e454a53186992ba30d209f04ac` |
| `thedivergentai/Game-Dev-Agentic-Skills` | 184 | `db004d74c40686ca2f7a35fe067b119a9cda593e` |

## Estado de revisión

El contenido de las skills y sus scripts (`.py`, `.sh`, `.ps1`) todavía no se ha revisado. Ningún script de las skills se ha ejecutado. Cada script se revisa antes de su primer uso y se anota aquí.

## Decisiones

| Fecha | Skills | Contradicción | Decisión |
|-------|--------|---------------|----------|
| 2026-12-08 | `bevy-*` | Proponen Bevy como motor; no está autorizado. | No usar para introducir dependencias de Bevy. |
| 2026-12-08 | Unity, Unreal y otros motores | Motores fuera de la arquitectura. | No usar para introducir dependencias. |
| 2026-12-08 | Skills de lógica en Godot (física, estado, guardado, tráfico) | Riesgo de situar estado autoritativo en Godot (según sus descripciones). | Usar solo para presentación; la lógica va en Rust. |
| 2026-12-08 | `godot-export`, patrón 2 | Arranca un servidor dedicado dentro de Godot; el servidor debe funcionar sin Godot. | Descartado. |
| 2026-12-08 | `godot-export`, patrón 3 | Guarda estado de juego desde Godot; el estado autoritativo es de Rust. | No usado. |
| 2026-12-08 | `godot-gdscript-headless-testing` | Ninguna detectada. | Usada como referencia; no se ejecutaron sus scripts. |
| 2026-12-08 | Todas las instaladas | Decisión del propietario: se conservan y se cargan bajo demanda. | No podar. |
