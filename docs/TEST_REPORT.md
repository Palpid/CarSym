# Informe de pruebas: primera ronda del Gauntlet Critic (H0)

Rama `feature/h0-viability`. Entorno: Linux, Godot 4.7.2.

```sh
export CARGO_TARGET_DIR=<directorio en un disco rápido> CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
bash ci/check.sh            # formato, clippy, tests, humo de Godot y G01
bash ci/g01-delete-godot.sh
```

Resultado: `ci/check.sh` termina con `PASSED: every check ran`, incluido `G01 PASS`. Con `CI=1 GODOT=/nonexistent/godot` termina con código 1 y lista la comprobación omitida.

## Hallazgos

| # | Hallazgo | Corrección | Evidencia (`cargo test -p ...`) | Estado | Commit |
|---|---|---|---|---|---|
| 1 | El analizador se colgaba con muchos atributos | Preanálisis lineal que limita atributos y espacios de nombres | `sim-map --test hostile` (antes: más de 60 s) | Corregido | 11e2aa9 |
| 2 | Vehículos que se atravesaban | Subpasos de Rapier según la velocidad de aproximación; el CCD de Rapier no barre un cuerpo CCD contra otro | `sim-physics --test tunnelling` (antes: 0,80 m de penetración a 75 m/s) | Corregido hasta 300 m/s de aproximación | 1254c37 |
| 3 | Una petición bloqueaba el servidor unos 70 min | Plazo de 60 s por petición, cancelación, cola de 32 | `sim-api --test budget`, `integration-tests --test mcp` | Corregido, con reservas | db54de5 |
| 4 | Eventos pendientes sin límite | Máximo 4 096 | `sim-core --test world` | Corregido | 659186c |
| 5 | Apariciones no válidas aceptadas | Validación en núcleo y física, `invalid_spawn` | `sim-physics --test spawn`, `sim-api --test session` | Corregido | 659186c |
| 6 | Se perdían los eventos a partir de 1 000 | `get_events`, `events_from`, historial de 20 000 | `sim-api --test events` | Corregido | c92db42 |
| 7 | El cortafuegos de dependencias era una lista negra | Lista blanca de dependencias directas y transitivas | `architecture-tests` (antes: `sdl3` pasaba) | Corregido | aa95290 |
| 8 | Campos desconocidos aceptados | `deny_unknown_fields` en todas las entradas | `sim-api --test strictness` | Corregido | ebaf0a3 |
| 9 | Peticiones MCP en cadena reordenadas | Un único trabajador y orden fijado en el transporte | `integration-tests --test mcp pipelined` (antes: `stale_input`) | Corregido | db54de5 |
| 10 | Carriles de rampa desaparecían | Se incluyen con su tipo; `paramPoly3` documentado como no soportado | `sim-map --test hostile` | Corregido | 11e2aa9 |
| 11 | La validación solo miraba la entrada de cada carril | Comprobación exacta de todo el carril, con coste acotado | `sim-map --test hostile` | Corregido | 11e2aa9 |
| 12 | Especificaciones aceptadas que volcaban | Límites de vuelco lateral y de cabeceo | `sim-physics --test stability` (antes: 12 de 36 volcaban) | Corregido para terreno llano | c50d210 |
| 13a | Paso de tiempo sin mínimo | Mínimo 0,0001 s | `sim-core --test world` | Corregido | 659186c |
| 13b | `ci/check.sh` no ejecutaba G01 ni resumía omisiones | Ejecuta G01, imprime `SKIPPED` y falla con `CI=1` | comandos de arriba; `ci/check.sh` dos veces seguidas | Corregido; la reutilización del directorio de G01 requirió `tar --touch` | 89a8a75 y el commit de este informe |
| 13c | Tras un fallo la tecla de reinicio no funcionaba | El fallo detiene la conducción, no la lectura de entrada | `ci/godot-smoke.sh` | Corregido | 89a8a75 |
| 13d | Segundo bloque `<right>` ignorado y `planView` discontinuo aceptado | Se rechazan | `sim-map --test hostile` | Corregido | 11e2aa9 |
| 13e | Claves JSON repetidas en `simctl session` | Se rechazan | `sim-api --test strictness` | Corregido | ebaf0a3 |
| 13f | `arguments` de texto devolvía "método no encontrado" | `-32602` | `integration-tests --test mcp not_an_object` | Corregido | db54de5 |
| 13g | Errores de sintaxis MCP sin respuesta | Documentado: decisión del SDK `rmcp` | `docs/MCP_REFERENCE.md` | No corregido | |

## Calidad de la evidencia

- Los puntos 4, 5 y 13a tienen tests escritos antes del código, pero usan símbolos nuevos y no se ejecutaron en rojo por separado.
- En el punto 10, y en `validate()` y el límite total de atributos, el rojo fue solo de compilación (API nueva).
- Los puntos 10 y 11 se prueban en `sim-map`; no hay un test específico a través de `sim-api`.

## Rendimiento

`cargo run --release -p sim-physics --example throughput`, medianas en ticks por segundo. La máquina tiene bastante ruido.

| Momento | 1 vehículo | 100 vehículos |
|---|---|---|
| Antes de la ronda | 142 310 | 2 749 |
| Comparación seguida, antes de los subpasos | 123 650 | 2 447 |
| Comparación seguida, con subpasos | 111 150 y 128 704 | 2 254 y 2 312 |
| Final de la ronda | 123 019 y 129 147 | 2 528 y 2 045 |

El banco de pruebas no incluye pares que se aproximan a gran velocidad: esos ticks pueden ejecutar hasta 128 pasos de Rapier.

## Pendiente

- Un paso no se puede interrumpir y no se ha medido el peor caso (128 vehículos rápidos, 1 024 obstáculos, 128 subpasos).
- El plazo cubre la simulación; la importación de mapas y los diagnósticos solo están acotados por tamaño.
- Una cola MCP llena puede acumular más de 30 minutos de trabajo; no hay límite para respuestas sin leer.
- Colisiones por encima de 300 m/s de aproximación o con pasos mayores de 1/30 s: sin probar.
- Las claves repetidas se rechazan en `simctl session`, no en mensajes MCP.
- `paramPoly3` sigue sin soporte.
