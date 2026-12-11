# Modelo de tráfico (H2-2, semáforos H2-3, choques H2-9, demanda horaria H2-5, escala H2-6)

Tráfico determinista y sin cabeza en el núcleo Rust: el crate `sim-traffic` mueve vehículos IA por los carriles de un mapa OpenDRIVE cargado por `sim-map`. No usa Godot ni red. Las operaciones `enable_traffic` y `get_traffic` de `sim-api` lo exponen igual por la CLI (`simctl session`) y por MCP.

## Qué es un vehículo de tráfico

Un agente cinemático sobre la línea central de un carril: conoce un carril y la distancia `u` recorrida desde su inicio, en el sentido de la marcha. **Por defecto no es un cuerpo de Rapier**: solo lo es mientras está cerca de un vehículo gestionado (sección «Choques con vehículos gestionados»); lejos de ellos no cuesta nada de física. Publica `pose` (`x`, `y`, `z`, `yaw`) en el mismo sistema que el resto del núcleo (metros, Z hacia arriba, yaw antihorario desde +X; `z` es la altura de la calzada), velocidad y aceleración, para que Godot los dibuje y otro código los use como obstáculos.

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

**Final de carretera sin continuación:** el vehículo se retira (`despawned` cuenta cuántos) y se sustituye por otro, de parámetros nuevos, parado al principio de un carril aleatorio con sitio libre (35 m libres por detrás); como mucho 2 sustituciones por paso. El número de vehículos se mantiene. Se eligió retirar y no dar la vuelta porque un giro en U exigiría cambiar de carril. Las sustituciones aparecen de golpe: es visible y H2-6 **no** lo ha resuelto (solo midió y subió el tope; la demanda, H2-5, evita que ocurra a menos de 80 m de un gestionado).

## Prioridad en cruces

La zona de conflicto es el cruce entero (`<junction>`). Regla, por reserva *primero en llegar, primero en pasar*:

1. Solo el **primer vehículo de cada carril** puede reservar (uno que espera detrás de otro con destino distinto retendría el cruce frente a quien tiene delante, y este no lo conseguiría nunca; se encontró con el mapa del Eixample, H2-4). Necesita reservar el cruce antes de pasar la línea de parada (el final de su carril) y lo pide cuando su parachoques está a menos de `v²/(2b) + 2*s0 + 3 m` de la línea, de modo que aún puede parar con deceleración cómoda.
2. Los que piden se atienden por **antigüedad de la petición** (quien lleva más pasos esperando va primero) y, a igualdad, por distancia a la línea y por id. La espera **cuenta a través del rojo** de un semáforo: si se reiniciara con cada verde, los que esperan en la línea en ese instante se ordenarían solo por lo cerca que pararon, y un cruce que sirve pocos coches por verde dejaría siempre sin turno al mismo (más de 300 s en el Eixample real, H2-10; antes, también en el sintético).
3. Se concede si la conexión que pide **no choca con ninguna en uso** del mismo cruce y el carril de salida tiene sitio para su cuerpo (no se entra en un cruce que no se puede dejar). Dos conexiones *chocan* si llegan al mismo carril o si sus líneas centrales pasan a menos de 2,4 m una de otra, salvo que salgan del mismo carril (divergen; solo sale uno cada vez). Se calcula una vez al construir la red (`Network::conflicts`). Así, los dos sentidos de una recta, o carriles paralelos de una calle ancha, usan el cruce a la vez, y las trayectorias que se cruzan se turnan. Los vehículos de **la misma conexión** forman un pelotón. **Nadie pasa por delante de otro que espera por un choque**: si el que espera lo hace por una conexión que choca con la suya (o es la misma), tampoco pasa; así un flujo continuo no bloquea indefinidamente a los demás. Quien no tiene sitio a la salida no cuenta para esto (esperar por un carril de salida lleno no debe bloquear a otros, o la cola se cierra sobre sí misma). Si no se concede, trata la línea de parada como un líder parado.
4. La reserva se libera cuando el vehículo ha salido del cruce con su parte trasera. En un carril de salida **más corto que el vehículo** (en el Eixample real hay calles de 3 a 9 m entre cruces a menos de 20 m), un vehículo parado en su línea no puede sacar la parte trasera: se libera en cuanto está lo más adentro que puede estar (`clear_distance`); sin esto, esos vehículos retienen el cruce de atrás y los cruces en anillo se bloquean para siempre (H2-10).
5. Como red de seguridad, un vehículo sin reserva nunca pasa a una conexión: se queda en la línea con velocidad 0.

Consecuencia comprobada por test: dos vehículos dentro del mismo cruce nunca están a menos de 2 m (circuito), nunca están dentro a la vez conexiones que se cruzan (cruce de cuatro ramales, con y sin semáforos), las que no se cruzan sí van juntas, y en un mismo carril el hueco nunca es negativo. **Cambio de H2-10:** hasta entonces un cruce servía una sola conexión cada vez, también dos que no se cruzan; con el Eixample real eso hacía cuellos de botella en las arterias de seis carriles y los resúmenes digeridos de `crates/sim-traffic/tests/equivalence.rs` (circuito y cruces) se volvieron a registrar (el de rectas, sin cruces, no cambia). Sigue siendo una aproximación: el choque se mide por trayectorias, no por el cuerpo del vehículo a lo largo del tiempo, y los vehículos de conexiones que no chocan pueden quedar a 2,4 m de centro a centro. La capacidad de un cruce sin semáforo sigue siendo baja: en el Eixample sintético de `docs/OSM_IMPORT.md` (25 cruces, 60 coches) la mayor parada seguida de un vehículo fue de unos 29 s sin semáforos y de unos 33 s con ellos (20 000 pasos). **Límite conocido:** una trama de calles de un sentido con manzanas más cortas que dos coches y densidad alta puede llegar a un interbloqueo físico (anillo de carriles cortos llenos), que sin cambio de carril no se deshace; no aparece en el Eixample real a 100 a 200 coches.

### Tráfico sobre el Eixample real (H2-10)

Medido sobre `assets/maps/eixample/eixample.carsymmap` (68 calles, 42 cruces, 12,8 km de carril; instantánea de OSM de 2026-12-10) con `simctl`, semilla 7, 20 000 pasos, semáforos sintéticos con y sin ellos: 100 coches, 4,6 m/s de media y 67 s de mayor parada sin semáforos (3,9 m/s y 80 s con ellos); 200 coches, 3,2 m/s y 44 s sin semáforos (3,0 m/s y 90 s con ellos); entre 48 000 y 80 000 pasos por segundo (el tiempo real son 60). Los coches no circulan sin fin: el mayor componente fuertemente conexo del grafo de carriles es el 6 % y casi todo es tráfico de paso de un borde del recorte a otro (`docs/OSM_IMPORT.md`, «Eixample real»). Los semáforos siguen siendo sintéticos y el propietario aún no ha visto este mapa en Godot.

### Tráfico sobre Town05 de CARLA (H3-4)

Medido sobre `assets/maps/town05/town05.carsymmap` (323 carreteras, 21 cruces, 486 carriles, 23,9 km de carril, 2,4 MB; conversión del `Town05` oficial de CARLA, `docs/CARLA_IMPORT.md`) con `simctl session`, semilla 7, 20 000 pasos (19 980 en la sesión, muestreados cada segundo simulado), semáforos sintéticos y 0 salidas en todos los casos:

| Coches | Velocidad media | Mayor parada seguida | Pasos por segundo (`advance_simulation`) |
|---|---|---|---|
| 100 | 5,37 m/s | 36 s (muestreo a 1 Hz) | unos 36 700 |
| 200 | 4,30 m/s | 82 s (muestreo a 1 Hz) | unos 19 700 |

El test `real_town05_runs_with_traffic_and_signals_if_present` (`apps/carla2carsymmap/tests/traffic.rs`, mismo `run` y mismos umbrales que el Eixample: parada menor de 150 s y media mayor de 2 m/s) mide cada paso: 100 coches, 5,34 m/s y 41,9 s; 200 coches, 4,48 m/s y 81,0 s. No hay interbloqueo. El mayor componente fuertemente conexo del grafo de carriles es el 93,4 % (454 de 486 carriles; sin carriles sin salida), así que los coches circulan sin fin. Es un mapa de ciudad con mucha más calle de la que usan 200 coches; los semáforos siguen siendo sintéticos y el propietario aún no ha visto este mapa en Godot.

El mapa admite más de lo que cabía antes en un paquete: el tope de `map.xodr` pasó a 16 MiB y el del paquete a 32 MiB (`docs/MAP_FORMAT.md`); el resto de topes de este documento no cambia.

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

## Choques con vehículos gestionados (H2-9)

**Vehículo gestionado** es todo actor del mundo físico (`spawn_actor`): lo conduce un jugador, otro jugador o la API. Es lo único que tiene cuerpo Rapier de serie; el tráfico no lo tiene. Decisión del propietario: física solo para el tráfico cercano a un gestionado; el resto sigue siendo agente de carril. La lógica vive en el núcleo (`sim-traffic::LodConfig`/`body_targets`/`apply_bodies`, orquestada por `sim-api`), no en Godot, y funciona igual por la CLI y por MCP.

**Cuerpos por proximidad.** Un coche de tráfico recibe un cuerpo cuando está a `near_radius` o menos de algún gestionado (distancia en el suelo entre centros; 40 m por defecto, 5 a 200) y lo pierde cuando está a más de `far_radius` de todos (60 m por defecto, `near_radius` + 1 a 400). Entre los dos radios conserva lo que tenía (histéresis): no parpadea en el borde. Sin gestionados no hay cuerpos de coches que circulan (los siniestros que ya existan siguen su curso). El tope es `max_traffic_bodies` (64, siniestros incluidos; como mucho 256, el límite de `sim-physics`): si hay más candidatos, los que ya tienen cuerpo conservan el suyo y entre los nuevos entran primero los más cercanos (a igualdad, el de menor id). Cuesta O(vehículos × gestionados) por paso.

**Cuerpo de un coche que circula.** Una caja de Rapier (largo y ancho del coche, 1,4 m de alto, 1 200 kg) cinemática por velocidad (`sim-physics::Prop`, modo `Kinematic`), puesta sobre la calzada. Mientras no lo golpean, **el agente de carril manda**: cada paso se mueve el cuerpo a la pose que el agente tendrá al final del paso (con su velocidad actual), así que el tráfico normal no cambia y el cuerpo tiene la velocidad del coche cuando choca. Las ruedas de los vehículos no ruedan sobre estos cuerpos.

**Regla de un golpe** (la elegida y por qué):

1. Si un gestionado toca un cuerpo con un impulso de contacto de al menos **300 N·s** (aprox. 0,25 m/s de velocidad relativa de un coche de 1 200 kg contra uno inmóvil; por debajo es un roce y no pasa nada), el coche **pasa a siniestro** (`wrecked`) en ese mismo paso.
2. Deja de ser agente de carril **de inmediato**: sale de las listas de los carriles y, si tenía reserva de un cruce, **se libera en ese instante** (sale del cruce aunque su cuerpo siga dentro). No hay dos controladores (agente y física) que se disputen el coche, y un coche fuera de su carril no puede retener un cruce.
3. Su cuerpo pasa a **dinámico** (rotación solo en el eje vertical, gravedad, amortiguamiento lineal 1,5 s⁻¹ y angular 3 s⁻¹ más la fricción del suelo) y conserva la velocidad que traía: el gestionado lo empuja y él se frena solo hasta pararse (en las pruebas de la API, un coche que circulaba a 9 a 14 m/s lleva menos de 6 m/s medio segundo después del golpe, y uno liberado se para por sí solo en menos de 30 s).
4. Durante **`wreck_seconds`** (10 por defecto, 1 a 120) es un obstáculo. Los coches de carril lo tratan como **líder parado** con el mismo IDM: lo ven si está delante, a menos de 120 m y su caja (con el giro que haya tomado) solapa lateralmente el ancho del coche; frenan detrás y el hueco no llega a cero en las pruebas. Es una comprobación en línea recta, como la de los actores externos: en una curva cerrada puede verlo tarde.
5. Pasado el tiempo se retira (cuerpo y datos) y **otro coche lo sustituye** al principio de un carril libre, como un coche que sale del mapa. El número de coches (agentes más siniestros) se mantiene. Así un siniestro nunca bloquea un cruce para siempre: la reserva ya se soltó en (2) y el obstáculo desaparece en (5).
6. Cada golpe a un coche que circula se anota en `collisions` (`tick` del tráfico, `traffic_id`, `actor_id`, `impulse`). Un siniestro vuelve a anotarse si un gestionado lo golpea de nuevo, pero un contacto largo cuenta una sola vez. El historial es acotado (`max_traffic_collisions`, 256) y `collisions_total` cuenta también lo descartado.

Por qué no se deja el coche en su carril como pared cinemática: un cuerpo cinemático es inmóvil para el solver, así que el jugador chocaría contra una pared que sigue su camino, y el agente seguiría conduciendo un coche al que acaban de golpear. Por qué no empujar el agente por la respuesta del contacto: el agente solo conoce una distancia sobre una línea; un coche desplazado de lado o girado no tiene sitio en ese modelo. Un siniestro es lo más simple que es cierto: lo que queda es un cuerpo físico, no un agente.

**Determinismo.** Mismas semilla, mapa y entradas del jugador dan el mismo estado: el orden de creación de los cuerpos es el de id, los empates se rompen por id, Rapier es determinista en la misma compilación y plataforma, y los cuerpos, siniestros e historial entran en `state_hash`. Hay test (con choques) en `sim-api` y en `sim-traffic`.

**Grabaciones y reproducciones.** Sin cambios: el tráfico se rechaza en mundos con `record` y en reproducciones, así que ningún choque con tráfico puede entrar en una grabación ni divergir en una reproducción. Los cuerpos del tráfico no son actores: no aparecen en `get_world_snapshot`, en `list_actors` ni en los eventos del mundo (`Event::Collision`); los choques con tráfico se leen solo en `get_traffic`.

**Límites de esta primera versión:**

- En el paso del primer contacto el coche aún es una pared cinemática: el gestionado frena en seco contra algo inmóvil y solo desde el paso siguiente el coche golpeado cede. El impulso notificado es el de ese paso (el de una pared), no el de un choque entre dos masas.
- El tráfico no choca con el tráfico (ni un siniestro con los coches que frenan detrás, salvo que un coche de carril con cuerpo lo empuje al ser cinemático) ni con cajas fijas, y un siniestro puede salir de la calzada hacia el suelo plano.
- Un siniestro dentro de un cruce no hace frenar a los coches de otras conexiones del cruce que no lo ven en línea recta; dura como mucho `wreck_seconds`. Un coche que ya tenía la reserva y espera detrás de un siniestro en su carril la conserva hasta que este desaparece (como mucho `wreck_seconds`).
- `spawn_actor` no comprueba solapamiento con cuerpos de tráfico: un jugador puesto encima de un coche con cuerpo es separado por el solver.
- La sustitución aparece de golpe, como las demás (sin resolver en H2-6, que solo midió la escala).
- `Prop` también servirá para la réplica P2P (cuerpo cinemático colocable); `sim-net` no se ha tocado (ver `docs/P2P_PROTOTYPE.md`).

## Demanda por hora del día (H2-5)

El número de coches activos sigue una curva de demanda a lo largo del día simulado. Vive en `sim-traffic` (`DemandProfile`, `DemandConfig`, `Traffic::with_demand`), sin reloj de pared ni `HashMap`, y la aleatoriedad sale de `SimRng`.

**Los datos reales no existen en abierto para el Eixample** (`docs/DATA_LICENSES.md`: sin aforos horarios), así que **la curva por defecto es una estimación genérica que se inventó para este simulador, no una medida**. Se etiqueta `profile_source: "estimate"` en `enable_traffic`, en `get_traffic` y en el HUD de Godot. No cita ninguna fuente porque no la tiene: valle de madrugada, punta de la mañana a las 8 h, meseta de mediodía, punta de la tarde a las 18 h y bajada por la noche.

| Hora | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Factor | 0,20 | 0,14 | 0,10 | 0,09 | 0,12 | 0,25 | 0,50 | 0,85 | 1,00 | 0,82 | 0,72 | 0,70 |

| Hora | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Factor | 0,72 | 0,74 | 0,72 | 0,74 | 0,86 | 0,97 | 1,00 | 0,90 | 0,70 | 0,52 | 0,38 | 0,27 |

**Curva.** 24 factores en `[0, 1]` (fracción de la punta) en el inicio de cada hora; entre horas, interpolación lineal, y de las 23 h a las 0 h por la medianoche (la curva se cierra: `factor(h + 24) = factor(h)`).

**Reloj.** `hora = (start_hour + tick × dt × time_scale / 3600) mod 24`: función pura del número de pasos, sin reloj de pared. `start_hour` (0 a menos de 24, por defecto 8) es la hora al paso 0; `time_scale` (0 a 3 600, por defecto 1) son segundos de día por segundo simulado: 1 es tiempo real, 60 hace pasar una hora por minuto simulado, 0 detiene el reloj. El reloj avanza con `advance_simulation`, un paso por paso del mundo.

**Objetivo y control.** `vehicles` de `enable_traffic` es el tope (el número a factor 1). El objetivo es `round(vehicles × factor(hora))`, siniestros incluidos. Al activar el tráfico se colocan solo los del objetivo de la hora de inicio (pero el mapa tiene que tener sitio para los `vehicles`, como antes). Después, **cada 0,25 s simulados el número de coches permitido se acerca en uno al objetivo**:

- **Más coches**: se reponen como siempre, al principio de un carril libre elegido con pesos (ver abajo), con los mismos huecos de siempre, y **solo si ningún vehículo gestionado está a menos de `MANAGED_CLEAR` = 80 m**.
- **Menos coches**: se sortea (con `SimRng`) uno entre los coches que **no** están en un cruce ni tienen reserva de uno, **no** tienen cuerpo físico (no están cerca de un gestionado) y están a 80 m o más de todo vehículo gestionado, y se retira. Un siniestro nunca se retira por demanda: sigue su tiempo (`wreck_seconds`) y cuenta para el objetivo. Si no hay candidato, no se retira nada ese paso.
- Los coches que llegan a un final de carretera se reponen **enseguida**, como en el tráfico sin demanda (hasta 2 por paso), pero con la misma condición de distancia a los vehículos gestionados.

Por tanto nada aparece ni desaparece a la vista de un jugador por culpa de la curva, y el número de coches sigue al objetivo con retraso: como mucho 4 coches por segundo simulado (con un día acelerado, `time_scale` alto, el retraso se nota; medido en las pruebas).

**Pesos por carretera (opcionales, también estimación).** Sin datos, los coches nuevos se reparten por carril (proporcional al número de carriles de cada carretera; no hay clase de vía en `sim-map`) y se informa `segment_weights_source: "estimate"`. Un perfil puede traer `segment_weights` (identificador de carretera OpenDRIVE → multiplicador de 0 a 100, 1 si falta): se aplica a los carriles de esa carretera y `segment_weights_source` pasa a ser el `source` del perfil. Solo afecta a dónde se **añaden** coches; la colocación inicial y la ruta de cada coche siguen siendo las de siempre.

**Perfil propio (datos reales más adelante).** `enable_traffic` acepta `profile` (JSON en línea) o `profile_path` (fichero con el mismo JSON, a través del acceso a ficheros del servidor; no ambos):

```json
{"source": "aforo-municipal", "attribution": "Conjunto, editor y licencia",
 "hourly": [0.1, ... 24 valores entre 0 y 1 ...],
 "segment_weights": {"12": 2.0}}
```

`source` es obligatorio y se repite en cada salida. Todo `source` distinto de `estimate` **exige `attribution`**: no se puede hacer pasar un número por dato sin un nombre detrás. Se rechazan (`invalid_argument`) longitudes distintas de 24, valores fuera de `[0, 1]` o no finitos, pesos negativos o por encima de 100, un `start_hour` fuera de `[0, 24)` y un `time_scale` fuera de `[0, 3600]`; con error se conserva el tráfico anterior. El fichero de ejemplo de las pruebas (`tests/fixtures/demand_profile.json`) tiene números inventados y lo dice en su `attribution`.

**Determinismo.** Mismo mapa, semilla, perfil, reloj y entradas dan el mismo estado: el perfil, el reloj y el número de retiradas entran en `state_hash`. Sin perfil (`Traffic::new`) nada cambia: el tráfico sin demanda es idéntico bit a bit al de antes.

**Grabaciones y reproducciones.** Sin cambios: el tráfico, con su reloj, se rechaza en mundos con `record` y en reproducciones.

**Límites:**

- Una sola curva para todo el mapa: no hay curvas horarias por tramo, solo un multiplicador por carretera de dónde aparecen coches nuevos. No hay día de la semana, festivos ni estaciones.
- La curva por defecto es una suposición genérica, no calibrada con ningún dato de Barcelona.
- La demanda solo cambia cuántos coches hay, no adónde van ni cuánto tardan (no hay origen-destino): los coches siguen paseando al azar.
- Con `time_scale` alto el número de coches va por detrás de la curva (4 coches por segundo simulado como mucho; la reposición en un final de carretera no cuenta).
- Los coches desaparecen y aparecen de golpe, fuera de la vista de los vehículos gestionados pero no de una cámara libre.
- Un siniestro puede dejar el número de coches de carril por debajo del objetivo hasta que expira.

## Otros actores como líderes

`advance_simulation` pasa al tráfico la pose y velocidad de los vehículos del mundo físico (por ejemplo, el del jugador). Un actor cuenta como líder de un vehículo de tráfico si está delante (dentro de 120 m), a menos de 1,8 m de su eje, y va en el mismo sentido (coseno del ángulo entre rumbos mayor que 0,5). Es una comprobación geométrica en línea recta, no sigue el carril: en una curva cerrada puede no verlo hasta tenerlo recto delante, y un actor que cruza en perpendicular no se tiene en cuenta.

## API

- `enable_traffic { session_id, seed, vehicles, near_radius?, far_radius?, wreck_seconds?, start_hour?, time_scale?, profile?, profile_path? }`: de 1 a `max_traffic_vehicles` (2 048; era 256 antes de H2-6), que es el tope de la demanda; radios y tiempo de siniestro acotados como arriba y la demanda como en su sección (`invalid_argument` si no). El mundo necesita mapa y no puede estar grabado. Se rechaza con `invalid_argument` si el mapa no tiene sitio para tantos vehículos. Repetirlo sustituye el tráfico.
- `get_traffic { session_id }`: vehículos por id (con `status` y `physical`), `signals` (vacío si no hay), `physics`, `bodies`, `wrecks`, `collisions`, `collisions_total`, `despawned`, `tick` y `state_hash`, más la demanda: `hour`, `demand_factor`, `target_vehicles`, `profile_source`, `profile_attribution` (solo si el perfil la trae), `segment_weights_source`, `time_scale` y `removed_by_demand`. `enable_traffic` devuelve los mismos campos de demanda.
- `enable_signals { session_id, mode, seed?, green_seconds?, amber_seconds?, all_red_seconds?, junctions? }`: `mode` es `synthetic` u `off`; requiere tráfico y mundo sin `record`; entradas acotadas (ver `docs/CLI_REFERENCE.md`). `get_signals { session_id }`: por cada línea de parada, `junction`, `lane`, `phase`, `state`, `seconds_to_change` y `plan_source`, más los tiempos en vigor (`timings`).
- El tráfico se mueve dentro de `advance_simulation`, un paso por paso del mundo.

Primero los vehículos se reparten por los carriles que no son de cruce, en reposo y con huecos de al menos `min_gap`.

## Godot (H2-7)

Godot solo dibuja. El proyecto (`apps/godot-project`) no contiene lógica de tráfico, tiempos de semáforo ni reglas de cruce: todo sale de las operaciones `enable_traffic`, `enable_signals` y `get_traffic` (que incluye las señales; `get_signals` no hace falta en el juego) a través de `godot-bridge`.

**Controles** (se suman a los de siempre: WASD, E, C, R, G, Esc, mando):

| Tecla | Efecto |
|---|---|
| `T` | activa o desactiva tráfico y semáforos sintéticos en el mapa cargado (semilla fija 1, 40 coches al activar) |
| `]` (también `+`, `=`) / `[` (también `-`) | 10 coches más o menos (100 con Mayús); se acota entre 1 y el máximo del núcleo (2 048) |

El HUD muestra el número de coches y el máximo, el número de semáforos, el modo (`synthetic`), cuántos están en verde, ámbar y rojo, y la leyenda fija **"PLANES DE SEMÁFOROS SINTÉTICOS: inventados, no son los reales de Barcelona"**. Desde H2-5 añade una línea con la hora del día simulada, el factor de demanda, el objetivo de coches y el perfil: `Hora 08:00 · demanda 100 % (objetivo 40 coches) · perfil: estimate (estimación genérica, no son datos medidos)`. El reloj corre en tiempo real (`time_scale` 1, desde las 8:00); Godot no tiene tecla para acelerarlo (se puede con `time_scale` por la CLI o MCP).

**Qué hace `T` de verdad.** El núcleo rechaza el tráfico en mundos con `record`, y el juego graba toda conducción para poder guardarla con `G`. Por eso `T` **reinicia el recorrido** (el coche vuelve a la salida) con un mundo nuevo sin grabación y con tráfico; otro `T` vuelve a un mundo con grabación y sin tráfico. Con tráfico activo `G` responde con el error del núcleo (`the world is not recorded`). `R` reinicia conservando el tráfico; Esc, un mapa nuevo o una reproducción lo borran. En una reproducción, `T` pregunta igualmente al núcleo y se muestra su negativa en el HUD. Si se pide más de lo que cabe (el circuito admite 168 con la semilla 1), el núcleo responde, por ejemplo, `the map has room for 168 of the 2048 vehicles`, el HUD lo muestra y se conserva el tráfico anterior.

**Qué se dibuja.** Un solo `MultiMeshInstance3D` para todos los coches (caja con cabina y ruedas, geometría propia; color por id entre 8 pinturas con un ligero cambio de brillo; orientación por el rumbo del núcleo; largo y ancho del vehículo). Cada semáforo es un poste con caja de lámparas a la derecha del carril, justo pasada la línea de parada, con tres lámparas que miran al tráfico que llega, y una barra blanca en la línea de parada; la lámpara encendida es la del estado que da el núcleo. La posición y el rumbo de la línea de parada (`stop_line`: fin de la línea central del carril y rumbo del tráfico) son un campo nuevo, aditivo, de `get_signals` y de `signals` en `get_traffic`.

**Puente.** `SimBridge.enable_traffic(seed, vehicles, signals)` devuelve el máximo, `plan_source` y los semáforos (posición, rumbo, cruce) una sola vez; `SimBridge.traffic()` devuelve por cada tick, en arrays tipados y con el mapeo `[x, y, z] -> [x, z, -y]` de siempre, `ids`, `positions`, `yaws`, `speeds`, `lengths`, `widths` y `signal_states` (0 verde, 1 ámbar, 2 rojo, en el orden de los semáforos). La lectura se pide una vez por tick del mundo (se guarda en caché), no una vez por cada llamada.

**Límites.** El tráfico se dibuja en el último tick, sin interpolar entre los 60 Hz del núcleo. Desde H2-9 el coche del jugador choca con los coches de tráfico cercanos (el núcleo les da cuerpo; Godot no cambió: los siniestros llegan en los mismos arrays de `traffic()`, con la pose que deja la física y sin marca visual), pero atraviesa los semáforos, y no hay audio ni luces de frenado. El número de coches visible puede quedar unos pocos por debajo del pedido durante un instante, porque un coche que llega a un fondo de saco se sustituye al paso siguiente. No hay nivel de detalle visual: todos los coches se dibujan con el mismo modelo, sea cual sea su distancia (el nivel de detalle de H2-9 y H2-6 es de simulación, no de dibujo).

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

El circuito admite como mucho 168 vehículos con semilla 1 (la colocación inicial deja `min_gap` entre ellos y no usa los carriles de cruce), así que los 200 se miden en un mapa sintético de ocho rectas sin cruces y el circuito se mide con 100. Equivale a unas 2 300 veces el tiempo real. Desde H2-6 la búsqueda de hueco para un sustituto usa un índice por carril (ver «Escala»). El test `throughput` comprueba en depuración, de forma holgada, que 200 vehículos van al menos al doble del tiempo real.

### Con cuerpos físicos (H2-9)

`cargo run --release -p sim-api --example traffic_physics`: mediana de cinco ejecuciones de 3 000 pasos (50 s) por la interfaz JSON, ocho rectas de 1 km (sin cruces ni semáforos) con los vehículos gestionados circulando a 10 m/s por la zona. Incluye el coste de las peticiones (una `advance_simulation` y un `get_traffic` por segundo simulado, más un `inspect_actor` y un `control_vehicle` por gestionado). Misma máquina y compilación `release`:

| Tráfico | Gestionados | Ticks/s | Cuerpos a la vez (máx.) | Veces el tiempo real |
|---|---|---|---|---|
| 200 | 0 | 28 321 | 0 | ~470 |
| 200 | 1 | 11 441 | 10 | ~190 |
| 200 | 4 | 7 778 | 40 | ~130 |
| 256 | 4 | 6 340 | 43 | ~105 |

El coste crece con los cuerpos (cada uno es un cuerpo de Rapier con su colisionador) y la ejecución no choca (0 golpes). Sigue muy por encima del tiempo real. El resto de las medidas de este documento no cambian: sin vehículos gestionados la física del tráfico no existe.

## Escala (H2-6)

El esquema de nivel de detalle ya estaba (H2-9): agentes cinemáticos ligeros en todo el mapa y cuerpos de Rapier solo para el tráfico a `near_radius` de un vehículo gestionado, con tope `max_traffic_bodies` (64). H2-6 no cambió ese esquema: **midió** cuántos coches caben a 60 Hz, hizo explícito el tope y quitó el único punto que crecía peor que linealmente.

**Qué se midió y cómo.** `cargo run --release -p sim-api --example traffic_physics -- scale` (el mismo ejemplo de H2-9; `-- scale --quick` es una pasada corta; `-- breakdown` da el reparto por fases dentro de `sim-traffic`). Por la interfaz JSON como cualquier cliente: un `advance_simulation` de **un** paso por petición, cronometrado cada uno (media, p99 y máximo sobre 1 800 pasos tras 120 de calentamiento; mediana de tres ejecuciones por la media). Semáforos sintéticos activados en todas las filas. «Gestionados» son vehículos de la API a 8 m/s por la rejilla, que dan cuerpos de Rapier al tráfico cercano. «Demanda off» es el reloj parado a las 8:00 (factor 1, siempre el tope); «on» es un día a 600x desde las 8:00, así que el número de coches baja y se retiran y reponen vehículos durante la medida (la columna de coches vivos del ejemplo lo muestra). Aparte, cada segundo simulado el cliente hace un `get_traffic` (columna `get_traffic`, coste de una petición con todos los vehículos serializados en JSON; no entra en el coste por paso) y un `inspect_actor` y un `control_vehicle` por gestionado.

Mapas: la rejilla sintética 4x4 de `ci/make-synthetic-grid.sh` (25 cruces, 17,3 km de carril) y una de 12x12 manzanas del mismo tipo (calles de doble sentido, 169 cruces; generador propio dentro del ejemplo, no son datos de OpenStreetMap). **La 4x4 solo admite 1 552 coches con la semilla 1** (`the map has room for 1552 of the 1600 vehicles`: no cabe nada más en reposo con los huecos mínimos), así que 1 600 y 3 200 solo se miden en la 12x12; en la 4x4 se añadió 1 500, casi lo máximo que admite. Presupuesto de referencia: 2x el tiempo real = 8,33 ms por paso.

**grid 4x4**

| Vehículos | Gestionados | Demanda off: media / p99 (ms) | Demanda on: media / p99 (ms) | Cuerpos (máx.) | `get_traffic` (ms) |
|---|---|---|---|---|---|
| 100 | 0 | 0.014 / 0.033 | 0.011 / 0.026 | 0 | 0.7 |
| 100 | 1 | 0.062 / 0.112 | 0.055 / 0.112 | 4 | 0.6 |
| 100 | 4 | 0.130 / 0.313 | 0.111 / 0.295 | 17 | 0.7 |
| 200 | 0 | 0.024 / 0.047 | 0.019 / 0.048 | 0 | 1.0 |
| 200 | 1 | 0.103 / 0.165 | 0.088 / 0.168 | 7 | 1.0 |
| 200 | 4 | 0.197 / 0.416 | 0.163 / 0.249 | 29 | 1.0 |
| 400 | 0 | 0.044 / 0.075 | 0.040 / 0.093 | 0 | 1.6 |
| 400 | 1 | 0.185 / 0.278 | 0.172 / 0.292 | 15 | 1.7 |
| 400 | 4 | 0.326 / 0.450 | 0.289 / 0.438 | 53 | 1.7 |
| 800 | 0 | 0.087 / 0.128 | 0.082 / 0.160 | 0 | 4.0 |
| 800 | 1 | 0.367 / 0.472 | 0.352 / 0.491 | 20 | 4.1 |
| 800 | 4 | 0.542 / 0.675 | 0.538 / 0.708 | 64 | 2.9 |
| 1500 | 0 | 0.155 / 0.208 | 0.158 / 0.221 | 0 | 6.9 |
| 1500 | 1 | 0.658 / 0.804 | 0.652 / 0.819 | 33 | 7.4 |
| 1500 | 4 | 0.862 / 1.028 | 0.868 / 1.050 | 64 | 7.1 |

**grid 12x12**

| Vehículos | Gestionados | Demanda off: media / p99 (ms) | Demanda on: media / p99 (ms) | Cuerpos (máx.) | `get_traffic` (ms) |
|---|---|---|---|---|---|
| 100 | 0 | 0.021 / 0.047 | 0.017 / 0.042 | 0 | 2.1 |
| 100 | 1 | 0.064 / 0.099 | 0.053 / 0.083 | 0 | 2.0 |
| 100 | 4 | 0.124 / 0.179 | 0.112 / 0.170 | 2 | 2.0 |
| 200 | 0 | 0.037 / 0.061 | 0.029 / 0.068 | 0 | 2.4 |
| 200 | 1 | 0.118 / 0.172 | 0.089 / 0.152 | 1 | 2.4 |
| 200 | 4 | 0.184 / 0.247 | 0.154 / 0.225 | 5 | 2.3 |
| 400 | 0 | 0.075 / 0.113 | 0.062 / 0.130 | 0 | 3.2 |
| 400 | 1 | 0.238 / 0.317 | 0.201 / 0.322 | 2 | 3.1 |
| 400 | 4 | 0.351 / 0.455 | 0.309 / 0.449 | 9 | 3.1 |
| 800 | 0 | 0.144 / 0.191 | 0.136 / 0.264 | 0 | 4.8 |
| 800 | 1 | 0.439 / 0.556 | 0.413 / 0.620 | 2 | 4.3 |
| 800 | 4 | 0.609 / 0.881 | 0.570 / 0.788 | 15 | 4.5 |
| 1500 | 0 | 0.249 / 0.314 | 0.251 / 0.472 | 0 | 7.1 |
| 1500 | 1 | 0.835 / 1.004 | 0.817 / 1.138 | 7 | 7.0 |
| 1500 | 4 | 1.023 / 1.219 | 1.012 / 1.382 | 32 | 6.9 |
| 1600 | 0 | 0.264 / 0.337 | 0.261 / 0.501 | 0 | 7.5 |
| 1600 | 1 | 0.895 / 1.080 | 0.860 / 1.182 | 6 | 7.5 |
| 1600 | 4 | 1.076 / 1.288 | 1.081 / 1.505 | 32 | 7.4 |
| 3200 | 0 | 0.471 / 0.647 | 0.499 / 1.261 | 0 | 19.5 |
| 3200 | 1 | 1.702 / 2.309 | 1.689 / 2.784 | 9 | 19.4 |
| 3200 | 4 | 2.051 / 2.754 | 2.019 / 3.226 | 50 | 20.4 |

Máquina: la de desarrollo (28 hilos lógicos, un solo hilo usado por la simulación), `rustc 1.99.1`, release. **Solo vale para esta máquina**: no se ha medido en otra.

**Resultado.** Ninguna combinación supera el presupuesto, así que no se encontró un techo de coches por tiempo de simulación en lo medido: el peor p99 por paso fue **3,2 ms con 3 200 coches, demanda en marcha y 4 gestionados** (el peor paso aislado, 4,0 ms): el paso cabe unas 5 veces en un fotograma de 16,7 ms. Con 1 500 coches y 4 gestionados el p99 es de 1,0 a 1,4 ms (≈ 12 a 16 veces). Lo que limita antes es el sitio del mapa (1 552 en la 4x4) y el coste fuera del paso: serializar `get_traffic` (unos 19 a 20 ms con 3 200 coches, 7 ms con 1 500; un cliente que lo pida cada paso a 60 Hz no cabe, pero Godot no lo hace, ver abajo). El coste crece **linealmente** con los coches y con los cuerpos. Lo que más pesa en cuanto hay un gestionado es la física de los cuerpos cercanos: con 1 500 coches en la 4x4 el paso pasa de 0,16 ms sin gestionados a 0,66 ms con uno (33 cuerpos) y a 0,86 ms con cuatro (64 cuerpos, el tope).

**Dónde se va el tiempo** (`-- breakdown`, solo `sim-traffic`, microsegundos por paso, mediana de una ejecución de 1 800 pasos; el JSON y la física no entran):

| Mapa | Coches | Total | Demanda | Sustitución | Orden por carril | Cruces (reservas, semáforos) | Seguimiento (vecino, línea de parada, semáforo, IDM) | Integración |
|---|---|---|---|---|---|---|---|---|
| 4x4 | 800 | 71 | 0,1 | 4,2 | 9,3 | 11,5 | 39,9 | 5,9 |
| 4x4 | 1 500 | 136 | 0,1 | 9,9 | 18,1 | 20,7 | 74,6 | 12,7 |
| 12x12 | 1 600 | 244 | 0,1 | 0,1 | 38,5 | 67,0 | 122,2 | 15,9 |
| 12x12 | 3 200 | 437 | 0,1 | 0,1 | 72,5 | 90,1 | 242,7 | 31,2 |

(Con demanda en marcha, la fase «Demanda» sube a 14 a 30 µs a 1 500 a 3 200 coches: retirar uno recorre todos los vehículos cada 0,25 s simulados.) Con el seguimiento (≈ 50 a 55 % del paso) manda la búsqueda del vecino de delante y de la línea de parada; después, cruces (≈ 15 a 20 %). Los cuerpos físicos no entran en esta tabla porque viven en `sim-api`: se leen como la diferencia entre 0 y 1 o 4 gestionados de la tabla anterior, que con 3 200 coches es de 0,47 a 2,05 ms por paso. No se midió por separado semáforos frente a coches porque se evalúan dentro de las dos fases que los consultan.

**Lo que se arregló y lo que no.** El vecino de delante ya era por carril ordenado (O(1) por coche) y la reserva de cruces mira solo la cabeza de cada carril: no había nada cuadrático ahí. Lo único que recorría todos los vehículos por intento era **colocar un sustituto** (hasta 16 intentos por paso, cada uno O(n)): con 1 500 coches en la 4x4 costaba 41 µs por paso (24 % del total) y ahora 9 µs, con un índice por carril construido una vez por paso. Mismas decisiones, mismos sorteos: el test `equivalence` fija el estado a lo largo de 3 000 pasos con cuatro semillas y tres escenarios (el valor se registró **antes** del cambio y no varió; ningún golden se tocó). Quedan O(n) por vez la retirada por demanda (cada 0,25 s) y `Vec::remove` al salir un coche; no pesan.

**Topes elegidos.**

| Tope | Antes | Ahora | Por qué |
|---|---|---|---|
| `Limits::max_traffic_vehicles` (API, CLI, MCP, Godot) | 256 | **2 048** | Lo máximo medido (3 200 coches) cabe con margen, y 2 048 deja 1,5x en coches y unas 4x en tiempo por paso respecto a 8,33 ms (p99 estimado de unos 2 ms con 4 gestionados, interpolando entre 1 600 y 3 200; es una interpolación). Godot en release está medido hasta 1 500 (2,8 ms por fotograma). Una respuesta `get_traffic` de 2 048 coches pesa más de un megabyte de JSON. |
| `sim_traffic::MAX_VEHICLES` (núcleo) | 1 024 | 4 096 | Tiene que ser mayor o igual que el de la API; un `Limits` con más es rechazado por el núcleo (`limit_exceeded`), sin pánico. Probado hasta 3 200 en el ejemplo. |
| `max_traffic_bodies` | 64 | 64 | Con 4 gestionados se llega al tope (64 cuerpos en la 4x4 a 800 y 1 500 coches); sube el coste lineal con él y no se ha probado más. |

El tope de la API es un `Limits` (`max_traffic_vehicles`), igual que antes. El mapa puede admitir menos (el circuito, 168; la 4x4 sintética, 1 552): se rechaza con `invalid_argument` como siempre.

**Godot** (`apps/godot-project/tests/smoke.gd`, sin ventana y con el renderizador vacío, rejilla 4x4 con 110 semáforos, tiempo medio de `drive()` por fotograma durante 600 fotogramas, sin gestionados que choquen): incluye avanzar el núcleo, `traffic()`, convertir a arrays y rellenar el `MultiMesh`, pero **no dibujar en una GPU**.

| Puente | Sin tráfico | 100 | 200 | 1 000 | 1 500 |
|---|---|---|---|---|---|
| depuración (el de `ci/godot-smoke.sh`) | 0,34 ms | 1,17 | 1,66 | 7,1 | 9,7 |
| release | 0,05 ms | 0,36 | 0,60 | 2,04 | 2,78 |

Extrapolado linealmente, 2 048 coches serían ≈ 3,8 ms por fotograma en release (≈ 23 % de 16,7 ms) y ≈ 13 ms en depuración; **eso es una extrapolación, no una medida** (la 4x4 no admite 2 048). Con muchos coches el núcleo repone menos de lo pedido en la 4x4: con 1 000 pedidos había unos 960 (el tope del smoke admite hasta un 10 % menos). **No se afirma fluidez visual**: nadie ha visto 1 000 o más coches en una GPU; el coste de dibujar tantas instancias de `MultiMesh` no está medido. Con Mayús, `]` y `[` mueven 100 coches.

**Límites de estas medidas.** Una sola máquina; sin GPU; sin P2P (el tráfico no se reparte entre equipos); semáforos sintéticos y tráfico sin cambios de carril ni origen-destino, así que cualquier extrapolación a una ciudad real depende de cuánto se parezca su red a estas rejillas; cuerpos de Rapier hasta 64; la 12x12 no es una red real. El tiempo de un paso incluye el coste de la petición JSON, no el de un cliente que lea el estado cada paso.

**Cómo repetirlo.**

```sh
export CARGO_TARGET_DIR=$PWD/target
cargo run --release -p sim-api --example traffic_physics -- scale        # unos 6 minutos
cargo run --release -p sim-api --example traffic_physics -- scale --quick
cargo run --release -p sim-api --example traffic_physics -- breakdown
cargo run --release -p sim-traffic --example throughput                  # el de H2-2
```

El tiempo solo se mide en el ejemplo; ninguna prueba del conjunto normal compara tiempos de H2-6 (las tres de `throughput` que ya existían siguen comprobando de forma holgada el doble del tiempo real en depuración).

## Qué no se modela

- Cambios de carril y adelantamientos.
- Señales de stop o ceda y prioridad por la derecha: la regla del cruce no distingue vías principal y secundaria. Los semáforos (H2-3) se describen arriba, con sus límites.
- Peatones y ciclistas.
- Colisiones del tráfico entre sí o con cajas fijas; los choques con vehículos gestionados sí se modelan (H2-9), solo cerca de ellos y con los límites de esa sección. Lejos de un gestionado no hay cuerpos y nada colisiona.
- Carriles `bidirectional`: se ignoran.
- Dos conexiones consecutivas de cruce sin carretera entre ellas: la reserva es de un solo salto.
- Grabación y reproducción: el tráfico no entra en las grabaciones, y `enable_traffic` se rechaza en mundos con `record`.
- Nivel de detalle visual: el de simulación (cuerpos solo cerca de gestionados, H2-9) ya existe y se mide en «Escala (H2-6)»; no hay modelos distintos por distancia en Godot. La demanda horaria (H2-5) solo cambia cuántos coches hay, ver su sección y sus límites.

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

