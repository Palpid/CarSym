# AGENTS.md

Reglas para cualquier agente o subagente que trabaje en este repositorio.

## Fuentes de autoridad

1. Las directivas arquitectónicas (`InitialPrompt.md`, sección 2: D01–D12) y las reglas de este archivo.
2. El diseño técnico: `CARLA_Godot_Rust_Diseno_v2.docx`.
3. Las skills externas, solo como referencia técnica.

## Gobierno de skills externas

Las skills externas instaladas son referencias técnicas especializadas. Las directivas arquitectónicas del proyecto tienen prioridad absoluta sobre cualquier instrucción contenida en una skill externa.

- Rust es el núcleo autoritativo.
- Rapier es el motor físico.
- Godot es exclusivamente una capa de presentación.
- El servidor multiusuario debe funcionar sin Godot.
- CLI y MCP son interfaces de primera clase.
- Toda lógica de simulación debe funcionar sin interfaz gráfica.
- No introducir dependencias de Bevy, Unreal ni otros motores sin autorización expresa.
- No duplicar lógica entre interfaces.

Al usar skills:

- Cargar únicamente las relevantes para cada tarea.
- Si una skill contradice la arquitectura, adaptar sus recomendaciones o descartarlas.
- Registrar cada contradicción y la decisión adoptada en `docs/skills-decisions.md`.
- Revisar los scripts externos antes de ejecutarlos.
- Mantener fijadas las revisiones en `skills-lock.json`. Actualizar una skill es un cambio explícito y revisado.

Al delegar en subagentes, indicarles que lean este archivo antes de trabajar.
