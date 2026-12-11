# Modelo de tráfico (H2-2, semáforos H2-3)

Tráfico determinista y sin cabeza en el núcleo Rust: el crate `sim-traffic` mueve vehículos IA por los carriles de un mapa OpenDRIVE cargado por `sim-map`. No usa Godot ni red. Las operaciones `enable_traffic` y `get_traffic` de `sim-api` lo exponen igual por la CLI (`simctl session`) y por MCP.

## Qué es un vehículo de tráfico

Un agente cinemático sobre la línea central de un carril: conoce un carril y la distancia `u` recorrida desde su inicio, en el sentido de la marcha. **No** es un cuerpo de Rapier: no colisiona con el mundo físico, ni los vehículos del jugador chocan con él. Publica `pose` (`x`, `y`, `z`, `yaw`) en el mismo sistema que el resto del núcleo (metros, Z hacia arriba, yaw antihorario desde +X; `z` es la altura de la calzada), velocidad y aceleración, para que Godot los dibuje y otro código los use como obstáculos.

La línea central se muestrea cada 1 m con `LaneGraph::centerline` y se interpola linealmente (el rumbo, por el camino angular corto).

## Determinismo

- Un paso dura lo mismo que el del mundo (1/60 s por defecto; se acepta hasta 0,1 s).
- Toda la aleatoriedad sale de `sim_core::SimRng` (SplitMix64) sembrado con la semilla explícita. No hay reloj ni `HashMap`; los carriles y los vehículos se recorren siempre ordenados.
- Cada vehículo calcula su aceleración con el estado del inicio del paso, y solo después se integran todos: el resultado no depende del orden de actualización.
- `state_hash` es un FNV-1a de 64 bits del estado completo (no criptográfico). Mismo mapa, semilla, número de vehículos, pasos y actores externos dan el mismo hash, en la misma compilación y plataforma.

## Seguimiento: IDM

Intelligent Driver Model con parámetros por vehículo:

`a = a_max * (1 - (v / v0)^4 - (s* / s)^2)`, con `s* = s0 + max(0, v*T + v*Δv / (2*sqrt(a_max*b)))`.

| Parámetro | Significado | Rango al sortear |
|---|---|---|
| `desired_speed` (v0) | velocidad en vía libre | 9 a 14 m/s |
| `time_headway` (T) | tiempo de separación | 1,0 a 1,8 s |
| `min_gap` (s0) | hueco parado, de parachoques a parachoques | 1,5 a 2,5 m |
| `max_accel` (a_max) | aceleración máxima | 1,0 a 2,0 m/s² |
| `comfortable_decel` (b) | deceleración cómoda | 1,5 a 2,5 m/s² |
| `length`, `width` | cuerpo | 3,8 a 4,8 m, 1,8 m |

La deceleración se limita a 9 m/s². La integración es balística y una parada a mitad de paso no produce velocidad negativa. El líder es el vehículo de delante en su carril o, si no hay, el primero de los carriles siguientes de su ruta (hasta 120 m).

## Rutas

Cada vehículo conoce tres carriles por delante y los elige al entrar en el anterior: de los sucesores del carril, uno al azar (paseo aleatorio sembrado). Con `Traffic::spawn_at` se puede dar una lista de ids de carretera (`road_plan`); en cada bifurcación se toma el sucesor que lleva a la siguiente carretera de la lista (una conexión de cruce vale por la carretera a la que lleva) y, si no se puede seguir, se abandona la lista y se vuelve al azar. `enable_traffic` usa solo el paseo aleatorio.

**Final de carretera sin continuación:** el vehículo se retira (`despawned` cuenta cuántos) y se sustituye por otro, de parámetros nuevos, parado al principio de un carril aleatorio con sitio libre (35 m libres por detrás); como mucho 2 sustituciones por paso. El número de vehículos se mantiene. Se eligió retirar y no dar la vuelta porque un giro en U exigiría cambiar de carril. Las sustituciones aparecen de golpe: es visible, y es lo que H2-6 (nivel de detalle) debe resolver.

## Prioridad en cruces

La zona de conflicto es el cruce entero (`<junction>`). Regla, por reserva *primero en llegar, primero en pasar*:

1. Solo el **primer vehículo de cada carril** puede reservar (uno que espera detrás de otro con destino distinto retendría el cruce frente a quien tiene delante, y este no lo conseguiría nunca; se encontró con el mapa del Eixample, H2-4). Necesita reservar el cruce antes de pasar la línea de parada (el final de su carril) y lo pide cuando su parachoques está a menos de `v²/(2b) + 2*s0 + 3 m` de la línea, de modo que aún puede parar con deceleración cómoda.
2. Los que piden en el mismo paso se atienden por **antigüedad de la petición** (quien lleva más pasos pidiendo va primero) y, a igualdad, por distancia a la línea y por id. Ordenar solo por distancia dejaba sin turno a quien se paraba un poco más lejos de la línea (minutos de espera en el Eixample sintético).
3. Se concede si el cruce está libre o si ya lo usan vehículos de **la misma conexión** (un pelotón: no cruzan trayectorias), y si el carril de salida tiene sitio para su cuerpo (no se entra en un cruce que no se puede dejar). **Nadie se une a un pelotón mientras haya otro vehículo esperando a otra conexión del mismo cruce**: el pelotón actual se vacía y entonces le toca al que espera; así un flujo continuo no bloquea indefinidamente a los demás. Si no se concede, trata la línea de parada como un líder parado.
4. La reserva se libera cuando el vehículo ha salido del cruce con su parte trasera.
5. Como red de seguridad, un vehículo sin reserva nunca pasa a una conexión: se queda en la línea con velocidad 0.

Consecuencia comprobada por test: nunca hay dos vehículos en carriles distintos del mismo cruce, y en un mismo carril el hueco nunca es negativo. Es conservadora: dos movimientos que no se cruzan (por ejemplo, los dos sentidos de una recta) también se turnan. Por eso la capacidad de un cruce sin semáforo es baja: en el Eixample sintético de `docs/OSM_IMPORT.md` (25 cruces, 60 coches) la mayor parada seguida de un vehículo fue de unos 40 s sin semáforos y de unos 110 s con ellos (20 000 pasos).

## Semáforos (H2-3)

Opcionales: se activan con `enable_signals` (después de `enable_traffic`) y funcionan dentro de `sim-traffic`, sin Godot ni reloj.

**Los planes son sintéticos.** No existen ciclos reales abiertos de Barcelona (`docs/DATA_LICENSES.md`) y `sim-map` no lee `<signal>`, `<signalReference>` ni `<controller>` de OpenDRIVE; por eso todo plan se genera aquí y se etiqueta `plan_source: "synthetic"` en cada salida. El valor `"map"` está reservado en el contrato pero nada lo produce. Son supuestos, no datos.

**Plan.** Por cruce, dos fases de tiempo fijo. Los carriles de entrada (los que terminan en una conexión del cruce) se dividen por el rumbo con que llegan: el primero, por orden de id, y los paralelos o opuestos a él forman el grupo 0; los perpendiculares, el grupo 1. Cada fase dura `verde + ámbar + todo-rojo` (por defecto 20 + 3 + 2 s; rangos 5 a 120, 1 a 10 y 0 a 10 s) y el grupo 1 va media vuelta por detrás, de modo que verde y ámbar de un grupo nunca coinciden con verde o ámbar del otro. El ciclo es `2 × (verde + ámbar + todo-rojo)` (50 s). El desfase de cada cruce sale de `SimRng(seed)`. Por defecto se señalizan los cruces con al menos dos carriles de entrada; `junctions` permite elegirlos.

**Evaluación.** Las duraciones se redondean a pasos; el estado es función pura de `tick`, plan y desfase (aritmética entera), así que es reproducible y se puede evaluar en cualquier paso. El tiempo hasta el próximo cambio se calcula del mismo modo. El estado y los planes entran en `state_hash`.

**Comportamiento de los vehículos.** Un vehículo cuyo siguiente carril es un cruce señalizado:

- **Rojo:** trata la línea de parada (final del carril) como un líder parado (IDM con líder virtual quieto, hasta 120 m) y se detiene antes de ella.
- **Ámbar:** para si puede frenar con su deceleración cómoda (`v²/2b` cabe antes de la línea); si no puede, pasa solo si llega a la línea antes de que acabe el ámbar; si ni puede parar cómodamente ni llegar, frena lo que pueda (máximo 9 m/s²).
- **Verde:** sigue la regla de cruce de siempre.
- **Dentro del cruce:** nadie lo frena; lo despeja.
- **Red de seguridad:** al terminar el paso, ningún vehículo pasa a un carril de cruce si su señal está en rojo; si no pudo frenar a tiempo, se queda en la línea con velocidad 0 (una parada brusca que el modelo normal evita).
- Los semáforos **no sustituyen** la reserva *primero en llegar*: con verde sigue haciendo falta la reserva (no hay dos carriles distintos del cruce ocupados a la vez). Una reserva hecha antes de que la señal se ponga en contra se devuelve al soltar el vehículo, para que quien espera en rojo no bloquee el cruce a los que tienen verde. Los que esperan en rojo no piden reserva.

Comprobado por test: ningún vehículo cruza una línea en rojo en 10 minutos (circuito, con su cruce en T, y un cruce sintético de cuatro ramales), colas que arrancan en verde, ámbar, exclusión del cruce con verde y ausencia de bloqueo en 30 minutos. Ver `docs/TEST_REPORT.md` (incluye qué mutaciones muerden y que los tests no se escribieron en rojo).

Límites: sin flechas de giro (todos los movimientos de un grupo comparten fase), sin detección de vehículos ni coordinación entre cruces (ola verde), sin fase peatonal, sin ciclos reales. Conectar dos cruces señalizados seguidos no se ha probado. Un vehículo que llega con el ámbar ya en curso y a velocidad alta puede frenar por encima de la deceleración cómoda.

## Otros actores como líderes

`advance_simulation` pasa al tráfico la pose y velocidad de los vehículos del mundo físico (por ejemplo, el del jugador). Un actor cuenta como líder de un vehículo de tráfico si está delante (dentro de 120 m), a menos de 1,8 m de su eje, y va en el mismo sentido (coseno del ángulo entre rumbos mayor que 0,5). Es una comprobación geométrica en línea recta, no sigue el carril: en una curva cerrada puede no verlo hasta tenerlo recto delante, y un actor que cruza en perpendicular no se tiene en cuenta.

## API

- `enable_traffic { session_id, seed, vehicles }`: de 1 a `max_traffic_vehicles` (256). El mundo necesita mapa y no puede estar grabado. Se rechaza con `invalid_argument` si el mapa no tiene sitio para tantos vehículos. Repetirlo sustituye el tráfico.
- `get_traffic { session_id }`: vehículos por id, `signals` (vacío si no hay), `despawned`, `tick` y `state_hash`.
- `enable_signals { session_id, mode, seed?, green_seconds?, amber_seconds?, all_red_seconds?, junctions? }`: `mode` es `synthetic` u `off`; requiere tráfico y mundo sin `record`; entradas acotadas (ver `docs/CLI_REFERENCE.md`). `get_signals { session_id }`: por cada línea de parada, `junction`, `lane`, `phase`, `state`, `seconds_to_change` y `plan_source`, más los tiempos en vigor (`timings`).
- El tráfico se mueve dentro de `advance_simulation`, un paso por paso del mundo.

Primero los vehículos se reparten por los carriles que no son de cruce, en reposo y con huecos de al menos `min_gap`.

## Godot (H2-7)

Godot solo dibuja. El proyecto (`apps/godot-project`) no contiene lógica de tráfico, tiempos de semáforo ni reglas de cruce: todo sale de las operaciones `enable_traffic`, `enable_signals` y `get_traffic` (que incluye las señales; `get_signals` no hace falta en el juego) a través de `godot-bridge`.

**Controles** (se suman a los de siempre: WASD, E, C, R, G, Esc, mando):

| Tecla | Efecto |
|---|---|
| `T` | activa o desactiva tráfico y semáforos sintéticos en el mapa cargado (semilla fija 1, 40 coches al activar) |
| `]` (también `+`, `=`) / `[` (también `-`) | 10 coches más o menos; se acota entre 1 y el máximo del núcleo (256) |

El HUD muestra el número de coches y el máximo, el número de semáforos, el modo (`synthetic`), cuántos están en verde, ámbar y rojo, y la leyenda fija **"PLANES DE SEMÁFOROS SINTÉTICOS: inventados, no son los reales de Barcelona"**.

**Qué hace `T` de verdad.** El núcleo rechaza el tráfico en mundos con `record`, y el juego graba toda conducción para poder guardarla con `G`. Por eso `T` **reinicia el recorrido** (el coche vuelve a la salida) con un mundo nuevo sin grabación y con tráfico; otro `T` vuelve a un mundo con grabación y sin tráfico. Con tráfico activo `G` responde con el error del núcleo (`the world is not recorded`). `R` reinicia conservando el tráfico; Esc, un mapa nuevo o una reproducción lo borran. En una reproducción, `T` pregunta igualmente al núcleo y se muestra su negativa en el HUD. Si se pide más de lo que cabe (el circuito admite 168 con la semilla 1), el núcleo responde, por ejemplo, `the map has room for 168 of the 256 vehicles`, el HUD lo muestra y se conserva el tráfico anterior.

**Qué se dibuja.** Un solo `MultiMeshInstance3D` para todos los coches (caja con cabina y ruedas, geometría propia; color por id entre 8 pinturas con un ligero cambio de brillo; orientación por el rumbo del núcleo; largo y ancho del vehículo). Cada semáforo es un poste con caja de lámparas a la derecha del carril, justo pasada la línea de parada, con tres lámparas que miran al tráfico que llega, y una barra blanca en la línea de parada; la lámpara encendida es la del estado que da el núcleo. La posición y el rumbo de la línea de parada (`stop_line`: fin de la línea central del carril y rumbo del tráfico) son un campo nuevo, aditivo, de `get_signals` y de `signals` en `get_traffic`.

**Puente.** `SimBridge.enable_traffic(seed, vehicles, signals)` devuelve el máximo, `plan_source` y los semáforos (posición, rumbo, cruce) una sola vez; `SimBridge.traffic()` devuelve por cada tick, en arrays tipados y con el mapeo `[x, y, z] -> [x, z, -y]` de siempre, `ids`, `positions`, `yaws`, `speeds`, `lengths`, `widths` y `signal_states` (0 verde, 1 ámbar, 2 rojo, en el orden de los semáforos). La lectura se pide una vez por tick del mundo (se guarda en caché), no una vez por cada llamada.

**Límites.** El tráfico se dibuja en el último tick, sin interpolar entre los 60 Hz del núcleo. Los coches de tráfico no son cuerpos físicos: el coche del jugador los atraviesa (y a los semáforos) y no hay audio ni luces de frenado. El número de coches visible puede quedar unos pocos por debajo del pedido durante un instante, porque un coche que llega a un fondo de saco se sustituye al paso siguiente. No hay nivel de detalle: con 200 coches todos se dibujan con el mismo modelo.

## Rendimiento

Medido con `cargo run --release -p sim-traffic --example throughput` (mediana de cinco ejecuciones de 6 000 pasos, ticks por segundo; el tiempo real son 60):

| Mapa | Vehículos | Ticks/s |
|---|---|---|
| carsym-circuit | 1 | 4 451 392 |
| carsym-circuit | 50 | 375 888 |
| carsym-circuit | 100 | 162 605 |
| 8 carreteras rectas de 1 km | 100 | 274 634 |
| 8 carreteras rectas de 1 km | **200** | **138 205** |
| 8 carreteras rectas de 1 km | 400 | 73 519 |

El circuito admite como mucho 168 vehículos con semilla 1 (la colocación inicial deja `min_gap` entre ellos y no usa los carriles de cruce), así que los 200 se miden en un mapa sintético de ocho rectas sin cruces y el circuito se mide con 100. Equivale a unas 2 300 veces el tiempo real. No se ha optimizado: la sustitución de vehículos y la búsqueda de huecos recorren todos los vehículos. El test `throughput` comprueba en depuración, de forma holgada, que 200 vehículos van al menos al doble del tiempo real.

## Qué no se modela

- Cambios de carril y adelantamientos.
- Señales de stop o ceda y prioridad por la derecha: la regla del cruce no distingue vías principal y secundaria. Los semáforos (H2-3) se describen arriba, con sus límites.
- Peatones y ciclistas.
- Colisiones entre el tráfico y el mundo físico: el jugador puede atravesar un coche IA, y el tráfico solo frena ante otros actores según el apartado anterior.
- Carriles `bidirectional`: se ignoran.
- Dos conexiones consecutivas de cruce sin carretera entre ellas: la reserva es de un solo salto.
- Grabación y reproducción: el tráfico no entra en las grabaciones, y `enable_traffic` se rechaza en mundos con `record`.
- Perfiles horarios de demanda (H2-5) y nivel de detalle (H2-6).

### Con semáforos

Misma máquina y método (`cargo run --release -p sim-traffic --example throughput`, release, mediana de cinco ejecuciones de 6 000 pasos):

| Mapa | Vehículos | Semáforos | Ticks/s |
|---|---|---|---|
| carsym-circuit | 100 | no | 188 722 |
| carsym-circuit | 100 | sí | 158 654 |
| carsym-circuit | 160 | sí | 93 772 |
| 8 cruces sintéticos de 4 ramales | **200** | no | 88 415 |
| 8 cruces sintéticos de 4 ramales | **200** | **sí** | **60 151** |
| 8 cruces sintéticos de 4 ramales | 400 | sí | 25 883 |

200 coches con semáforos van a unas 1 000 veces el tiempo real. Las cifras varían entre ejecuciones (las de arriba de H2-2 se midieron en otra sesión). El test `two_hundred_vehicles_with_signals_run_far_faster_than_real_time` comprueba en depuración, de forma holgada, el doble del tiempo real.

### En Godot (H2-7)

Medido con `apps/godot-project/tests/smoke.gd` en Godot sin ventana (`--headless`, renderizador vacío) sobre la rejilla sintética 4x4 (110 semáforos), tiempo medio de `drive()` por fotograma a 60 Hz durante 600 fotogramas: incluye avanzar el núcleo, pedir `get_traffic`, convertir a arrays y rellenar el `MultiMesh`, pero **no el coste de dibujar en una GPU**, que no se ha medido.

| Puente | Sin tráfico | 100 coches | 200 coches |
|---|---|---|---|
| depuración (el de `ci/godot-smoke.sh`) | 0,317 ms | 0,967 ms | 1,354 ms |
| release | 0,048 ms | 0,301 ms | 0,466 ms |

Un fotograma a 60 Hz dura 16,7 ms: la parte de simulación y de transferencia a Godot de 200 coches ocupa del orden del 3 % en release. Eso **no es** una medida de fluidez visual: nadie ha visto el resultado en una pantalla.

