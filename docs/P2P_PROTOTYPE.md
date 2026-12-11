# Prototipo P2P de dos equipos

Rama `feature/h2-p2p-prototype`. Plan: `odd/tasks/h2-p2p-prototype.md` (P2P-1 a P2P-5). Decisiones de origen: `odd/tasks/h2-traffic-p2p-decisions.md`.

## Qué es y qué no es

Dos procesos, cada uno con su propia física (`sim-physics`) y su propio coche, se conectan con un código de invitación, intercambian el estado de su vehículo a 20 Hz y ven moverse al otro. Si chocan, cada física lo resuelve por su cuenta. Un nodo coordina el reloj y la pertenencia; si muere, el otro lo releva.

**Todo lo medido aquí se midió en `127.0.0.1`, con los dos procesos en la misma máquina.** Localhost no es internet: no hay pérdida, retardo ni reordenación reales, ni NAT, ni cortafuegos, ni dos relojes de cuarzo distintos. **No se ha probado el paso de NAT ni los relés**: están desactivados a propósito (ver «Transporte»). Los retardos, pérdidas y jitter de las tablas son **simulados dentro del proceso** (`crates/sim-net/src/impair.rs`), no medidos en una red. Una prueba con dos máquinas reales y routers de por medio sigue pendiente.

No forma parte del paquete del juego: el binario `p2p-demo` y el crate `sim-net` no los usa ningún otro crate, y la CI lo comprueba.

## Cómo se usa

```sh
# Máquina o terminal A: crea la sesión e imprime la invitación (una línea JSON).
p2p-demo host --script approach --run-seconds 10
# {"event":"invitation","invitation":"endpoint..."}

# Terminal B: entra con el código.
p2p-demo join <invitación> --script approach --run-seconds 10

# Los dos procesos y las medidas, de una vez (añade --full para las trayectorias).
p2p-demo bench --script ram --run-seconds 10 --delay-ms 100 --loss 0.05 --jitter-ms 20
```

Convenciones de `simctl`: una línea JSON por evento en la salida estándar; estado de salida 0 correcto, 1 fallo, 2 uso. `--bind` elige la dirección local (por defecto `127.0.0.1:0`; una dirección de la LAN permite probar con otra máquina de la misma red, **no probado**). Guiones de conducción (`--script`): `idle`, `cruise` (rectas paralelas), `circle`, `approach` (de frente, ambos aceleran), `ram` (el anfitrión aparcado y el invitado lo embiste).

Opciones de simulación del enlace, aplicadas a lo que **recibe** cada nodo: `--delay-ms` (retardo en cada sentido; el viaje de ida y vuelta crece el doble), `--jitter-ms`, `--loss` (solo datagramas; un mensaje fiable «perdido» se retrasa un tiempo de retransmisión y conserva el orden), `--skew-ppm` (reloj que corre rápido o lento) y `--no-sync` (no seguir al coordinador).

## Arquitectura

| Pieza | Dónde |
|---|---|
| Protocolo v1, codificación estricta | `crates/sim-net/src/protocol.rs` |
| Transporte iroh/QUIC, límites, defensa | `crates/sim-net/src/transport.rs` |
| Física local: coche propio y réplica | `crates/sim-net/src/arena.rs` (usa `sim_physics::Simulation`) |
| Bucle del nodo, sesión, reloj, relevo | `crates/sim-net/src/node.rs`, `session.rs`, `clock.rs` |
| Vista interpolada/extrapolada del remoto | `crates/sim-net/src/track.rs` |
| Retardo, pérdida y jitter simulados | `crates/sim-net/src/impair.rs` |
| Informe y comparación de los dos nodos | `crates/sim-net/src/report.rs` |
| Binario | `apps/p2p-demo` |

`sim-core`, `sim-physics` y `sim-api` **no se han tocado** y no dependen de la red. `sim-net` depende de ellos, no al revés.

## Transporte (P2P-1)

`iroh` 1.6.0 (MIT OR Apache-2.0) sobre QUIC (`noq`). El punto final se construye con el preajuste `Minimal`, sin ningún servicio de direcciones (ni DNS ni pkarr), con `RelayMode::Disabled`, un único socket IP en la dirección que se pida y la característica `portmapper` de iroh desactivada (en `Cargo.toml`, `default-features = false`). La identidad de cada nodo es su clave pública; el ticket de iroh (`iroh-tickets`) es la invitación y lleva el id del anfitrión y sus direcciones directas. El que marca verifica la clave del anfitrión en el apretón de manos TLS, y el anfitrión conoce la del invitado por el mismo apretón.

Comprobación de que no hay contacto externo: `strace -f -e trace=connect,sendto,sendmsg,sendmmsg` sobre `p2p-demo bench` (4 s). Todos los `sendmsg` UDP van a `127.0.0.1`; no hay `connect` al puerto 53 ni a ninguna dirección pública. Lo único que no es loopback son consultas netlink al núcleo local (tablas de rutas) y un `connect` UDP a `10.254.254.254:1`, que es la técnica habitual para averiguar la interfaz de salida y **no envía ningún paquete**. Este resultado es de una ejecución, no una garantía formal: iroh sigue enlazando el código de relés y de DNS, solo que sin configurar.

## Protocolo (P2P-2)

Versión 1; el ALPN es `carsym/p2p/1`, así que otra versión ni siquiera completa la conexión, y cada mensaje empieza además por `[versión, etiqueta]`.

| Canal | Mensajes | Cota |
|---|---|---|
| Flujo fiable (un solo flujo bidireccional, longitud `u16` delante) | `Hello`, `Welcome`, `Ping`, `Pong`, `CoordinatorChange`, `Impact`, `Bye` | trama ≤ 512 B |
| Datagrama no fiable | `State` (pose `f64`, orientación `f32`, velocidades `f32`, controles cuantizados a 16 bits, `seq`, `tick`) | ≤ 128 B; mide 85 B |

Decodificación estricta (`decode`): longitud exacta (ni corta ni larga), número finito y en rango (coordenadas ≤ `MAX_COORDINATE`, velocidades ≤ 1000, cuaternión de norma ≈ 1, a lo sumo 8 miembros en `Welcome`), etiqueta conocida. Nunca reserva más de 8 claves ni entra en pánico (prueba con 20 000 entradas aleatorias y todas las truncaciones y ampliaciones de cada mensaje).

Defensa frente a pares hostiles (`transport.rs`), cada una con prueba en `crates/sim-net/tests/transport.rs` o en `apps/p2p-demo/tests/two_process.rs`:

- Longitud de trama 0 o > 512: se cierra la conexión **antes** de reservar nada.
- Más de 8 mensajes mal formados de una conexión: se cierra.
- Cubo de fichas por conexión: 100 mensajes/s fiables y 400 datagramas/s (ráfaga doble). Lo que sobra se descarta y se cuenta; pasados 5 000 descartes se cierra. En la prueba, 3 000 `Ping` seguidos entregan como mucho 300.
- Colas acotadas: 512 entradas entre conexión y bucle, 4 096 en el enlace simulado, 32 estados por pista remota, 128 ticks de historial, 32 KiB de búfer de datagramas en QUIC, un solo flujo bidireccional y ninguno unidireccional.
- Un `State` por el flujo fiable, un mensaje de control por datagrama, un datagrama de más de 128 B y un `Hello` con identidad distinta de la del apretón de manos se rechazan y se cuentan, sin tumbar al nodo.
- Hasta 8 conexiones sin completar a la vez, 3 s para el apretón de manos y 3 s para el primer `Hello`.
- Un `Pong` que no responde a un `Ping` en vuelo, un `Welcome` fuera de fase o un cambio de coordinador de época antigua se descartan.

Límites que **no** cubre: cualquiera que conozca la invitación puede ocupar la única plaza (la sesión de dos nodos admite un invitado); no hay autenticación de personas ni lista de admitidos; no se comprueba que el estado declarado sea plausible (un nodo puede mentir sobre su propia posición o velocidad, que es el límite aceptado de «trampas» de las decisiones previas); no hay cifrado más allá del de QUIC/TLS ni protección frente a un ataque volumétrico de red.

## Autoridad repartida y reloj (P2P-3)

**Propiedad.** Cada nodo simula su coche con `Simulation` y es la única fuente de su estado. Nadie corrige la posición del coche de otro nodo.

**Réplica del vecino.** El núcleo no tiene un cuerpo cinemático que se pueda colocar desde fuera, y `sim-physics` no se podía modificar en esta tarea. La réplica es por eso un segundo vehículo del mismo tipo en la física local, **dinámico, no cinemático**: se maneja con los pedales y el volante que el dueño comunica en cada `State` (la física es determinista, así que sigue de cerca al original) y se recoloca en la pose declarada cuando se aleja más de 1,5 m más lo que explica la antigüedad del estado (`1,5 · velocidad · edad`). Esa recolocación **reinicia el coche en reposo**: el núcleo no permite fijar una velocidad. El estado se envía además al instante cuando cambian los controles (como mucho cada 2 ticks), porque esperar al siguiente envío periódico añadía hasta 50 ms de retraso a la réplica. `RemoteTrack` (`track.rs`) ofrece, para pintar, la pose interpolada entre estados y extrapolada hasta 250 ms; la física no la usa.

**Coordinador.** El que crea la sesión coordina: lleva la lista de miembros, fija el tick de arranque (2 s después de que entre el invitado) y su reloj es la referencia. El tick compartido es `floor(reloj_del_coordinador · 60)`. El invitado estima ese reloj con `Ping`/`Pong` (cada 100 ms hasta la primera muestra, luego cada 250 ms) a lo NTP: `offset = t_coord + rtt/2 − t_recepción`, descartando las muestras con un viaje de ida y vuelta mucho mayor que el mejor, y arranca su física cuando tiene la primera estimación. Para seguir el tick compartido da hasta 5 pasos de física por vuelta del bucle. El bucle consulta cada 1 ms.

**Relevo.** Si un nodo no oye nada del otro en 1,5 s, o la conexión se cierra, lo da por perdido. Si era el coordinador, cada superviviente elige al de **menor clave pública entre los miembros que quedan**; no hace falta votar porque todos calculan lo mismo (`session::elect`, con pruebas de tres miembros en orden distinto). El nuevo coordinador sube la época, congela el desfase de reloj que tenía y sigue contando ticks desde el mismo punto; retira la réplica y continúa. Con dos nodos la elección es trivial; **no se ha probado con tres nodos por red** (el protocolo y `Membership` admiten hasta 8, el transporte de la prueba solo conecta dos) ni que el nuevo coordinador admita a un invitado nuevo de punta a punta, ni qué pasa si el coordinador muerto vuelve.

## Regla de choques entre dueños distintos (P2P-4)

**Regla elegida: cada dueño resuelve el contacto en su propia física contra la última réplica conocida del otro, y avisa del impacto; el aviso se registra, no se aplica.**

- Cada nodo detecta el contacto entre su coche y la réplica con los eventos de colisión de `sim-physics` y aplica la respuesta física **solo a su propio coche**. La respuesta que sufre la réplica no se envía a nadie: la réplica se rehace con lo que diga su dueño.
- Se envía `Impact { tick, velocidad relativa }` al otro nodo. Sirve para medir la discrepancia, no para empujar a nadie: si se aplicase, un nodo malicioso podría mover el coche de otro.

Por qué esta y no otra:

| Alternativa | Por qué no |
|---|---|
| El coordinador arbitra los choques | Es un árbitro central en una red sin servidor; añade un viaje de ida y vuelta al contacto y concentra las trampas en un nodo. Valdría con coordinador de confianza. |
| Ambos aplican el impulso que calculó un solo nodo | Un nodo podría empujar al otro con impulsos arbitrarios. |
| Rebobinar y reproducir (lag compensation) | Exige guardar y restaurar estado del núcleo, que no ofrece esa operación; mucho más trabajo. |
| Sin colisión entre coches de equipos distintos | Es lo más sencillo y más honesto con la latencia, pero no cumple lo que se pidió demostrar. |

**Lo que mide `bench`** (ver tablas): diferencia entre los ticks en que cada nodo ve el primer contacto, velocidad relativa vista por cada uno y distancia entre un coche en su física y su réplica en la otra.

**Lo que esta regla no puede garantizar:**

1. Que los dos nodos vean el mismo choque. Con un retardo de un sentido de 200 ms, el nodo cuyo coche no se mueve ve el contacto 13 ticks (217 ms) después que el que embiste, y la réplica del vecino va por detrás de su dueño hasta 1,5 m (embestida) o 1,7 m (de frente).
2. Que los coches no se solapen en la realidad común. Cada nodo choca contra una réplica atrasada, así que en el «mundo real» los dos coches pueden atravesarse unos metros (del orden de `velocidad · retardo`) antes de que alguna física vea el contacto.
3. Que el resultado post-impacto coincida. Cada coche sigue su propia física; la réplica del otro se aparta de él (medias de 0,5 a 1,2 m en las pruebas con retardo) y, si se recoloca, pierde la velocidad.
4. Nada ante un nodo tramposo: puede no declarar el contacto ni su posición real.
5. Que no se pierda un contacto: la recolocación de la réplica (que la deja parada) puede dejar pasar un choque. En una ejecución de depuración con un criterio de recolocación más estricto y 200 ms, el anfitrión **no vio ningún choque** mientras el invitado sí. El criterio actual (que tolera `1,5 · velocidad · edad` de retraso) evita ese caso en las pruebas, pero no lo descarta en general.

## Mediciones (P2P-5)

Binario de release, un solo equipo, 60 ticks/s, estado a 20 Hz. Retardos en **un** sentido y por nodo (el viaje de ida y vuelta es el doble). Los datos salen de `p2p-demo bench` (ver «Reproducir»). El tick dura 16,7 ms.

### Latencia en localhost (60 s, `cruise`)

| Medida | Valor |
|---|---|
| Ida y vuelta de aplicación (`Ping`/`Pong` por el bucle) | media 2,5 ms, p95 2,7 ms, máx. 3,1 ms |
| Estimación de QUIC (`rtt`) | 0,3 a 0,6 ms |

La diferencia es el sondeo de 1 ms del bucle en cada extremo y los pasos de física, no la red. Mide el coste del bucle de este prototipo; no es la latencia de una red.

### Ancho de banda por par (20 Hz, 60 s, sin simulación)

| Sentido | Bytes/s en el cable (QUIC) | de ellos, estado | de ellos, flujo fiable |
|---|---|---|---|
| Enviado | 3 815 a 3 918 | 1 702 (85 B × 20) | 287 a 382 (`Ping`/`Pong`) |
| Recibido | 3 815 a 3 918 | | |

Unos 31 kbit/s por par y sentido. Los bytes de QUIC cuentan lo que hay dentro de los datagramas UDP, sin las cabeceras IP/UDP de 28 B por paquete, que habría que añadir. Con 100 ms, 20 ms de jitter y 5 % de pérdida el consumo no cambia (3 846 a 3 911 B/s). Crece con el número de pares (malla completa) y si se sube la frecuencia; no se midió con más de dos.

### Deriva de reloj (30 s, el invitado con el reloj torcido)

Los dos procesos comparten un oscilador, así que la deriva natural es 0: 60 s dieron +4,7 ppm, que es el ruido de la medida (resolución del orden de `2 ms / duración`). Para ver qué ocurre con relojes distintos se inyecta una deriva en el invitado. «Desalineación» es el tiempo real entre el instante en que los dos procesos llegan al mismo tick (se mide con el reloj de la máquina).

| Deriva inyectada | Deriva medida | Desalineación con sincronización | Sin sincronización |
|---|---|---|---|
| 0 | +4,7 ppm | media 0,19 ms, máx. 1,5 ms (60 s) | |
| +500 ppm | −501,2 ppm | media 0,17 ms, máx. 1,5 ms | media 8,6 ms, máx. 16,2 ms (crece 0,5 ms/s) |
| +5 000 ppm | −4 973 ppm | media 1,1 ms, máx. 1,4 ms | media 85 ms, máx. 158 ms |

El signo es el del reloj del coordinador respecto al del invitado. Un par de cuarzos reales difiere decenas de ppm: 0,6 a 6 ms por minuto, que la corrección cada 250 ms absorbe de sobra. La desalineación mínima observada (≈1,4 ms) es el sondeo del bucle.

### Retardo, pérdida y jitter simulados

`ram`: el invitado embiste al anfitrión parado a una velocidad relativa de 8,17 m/s. «Δ choque» es la diferencia de ticks entre el primer contacto del anfitrión y el del invitado (el del anfitrión, que está parado, llega más tarde). «Error de réplica» es la distancia entre un coche en su física y su réplica en la del otro nodo, en el mismo tick, antes y después del primer contacto.

| Enlace (cada sentido) | RTT p50 / p95 | Δ choque | Velocidad relativa vista (A / B) | Error de réplica antes (media / máx.) | Después (media / máx.) | Desalineación (media / máx.) |
|---|---|---|---|---|---|---|
| 0 ms | 3 / 3 ms | 1 tick | 8,17 / 8,17 | 0,04 / 0,13 m | 0,06 / 0,08 m | 0,2 / 1,4 ms |
| 100 ms | 204 / 205 ms | 7 ticks | 8,17 / 8,17 | 0,24 / 0,86 m | 0,48 / 0,73 m | 0,2 / 1,4 ms |
| 200 ms | 404 / 405 ms | 13 ticks | 8,17 / 8,17 | 0,42 / 1,54 m | 0,90 / 1,45 m | 0,4 / 1,4 ms |
| 100 ms + 20 ms jitter + 5 % | 229 / 472 ms | 7 ticks | 8,17 / 8,17 | 0,24 / 0,86 m | 0,48 / 0,73 m | 7,7 / 32,9 ms |
| 200 ms + 40 ms jitter + 5 % | 595 / 1 066 ms | 16 ticks | 8,17 / 8,17 | 0,49 / 1,86 m | 1,18 / 1,97 m | 10,9 / 55,5 ms |

`approach` (de frente, velocidad relativa ≈ 14,8 m/s): los dos nodos ven el contacto en el mismo tick en todos los casos (simetría), con el mismo valor de velocidad. El error de réplica antes del contacto sube de 0,07 m (0 ms) a 0,49 m (100 ms) y 0,90 m (200 ms, máx. 1,66 m; en esta prueba cada nodo recolocó la réplica una vez).

`cruise` (20 s, error estacionario de la réplica, sin choque): 0,23 m (0 ms), 1,54 m (100 ms), 3,04 m (200 ms), es decir, la réplica va **retrasada `velocidad · retardo`**. Es inherente a mostrar al vecino con la información que llega, y es lo que habría que compensar (extrapolar, o mostrar a todos «en el pasado» con la misma regla).

Pérdida del 5 %: se perdieron 10 a 23 estados por nodo y prueba; el contacto se vio igual y no hubo recolocaciones. Con jitter la desalineación del reloj sube hasta 55 ms porque el jitter vuelve asimétricos los sentidos y la estimación a lo NTP lo supone simétrico.

### Qué pasa si el coordinador muere a mitad de sesión

`p2p-demo bench --script cruise --run-seconds 12 --kill-host-after 5` mata el proceso del anfitrión (`SIGKILL`, sin `Bye`) a los 5 s de conducción. El invitado: lo da por perdido tras **1,5 s de silencio** (la constante `SILENCE_US`), se declara coordinador en la época 1 en el tick 540, sigue simulando y enviando durante 301 ticks más (5 s) hasta el final del guion (720 ticks en total, como si no hubiera pasado nada), retira la réplica y no registra errores. Con la salida limpia del anfitrión (`Bye`) el relevo es inmediato y queda anotado como causa `bye`.

Durante esos 1,5 s la réplica del coche muerto sigue moviéndose con sus últimos controles (no se congela) y después desaparece. No hay reconexión: si el anfitrión vuelve no se reincorpora a la sesión.

### Coste

`p2p-demo` en release: 24 MB frente a 7,7 MB de `simctl`; 272 crates en el árbol normal de `sim-net` frente a 88 de `simctl`. Primera compilación en release del binario: 56 s en esta máquina. No se midió memoria residente.

## Pruebas automáticas

| Qué | Dónde |
|---|---|
| Protocolo: ida y vuelta, cotas, versión, truncaciones, números no finitos, miembros de más, 20 000 entradas aleatorias | `crates/sim-net/tests/protocol.rs` |
| Transporte y pares hostiles (longitud enorme o cero, basura, inundación, datagramas abusivos, flujos de más, invitación inválida) | `crates/sim-net/tests/transport.rs` |
| Réplica y detección de contacto | `crates/sim-net/tests/arena.rs` |
| Reloj, enlace simulado, pista remota, elección | pruebas unitarias de `crates/sim-net/src` |
| Dos procesos en localhost: conexión con código y vista del vecino; choque visto por los dos; retardo y pérdida; muerte del coordinador; pares hostiles frente a un anfitrión real; invitación inválida; uso erróneo | `apps/p2p-demo/tests/two_process.rs` |
| Cortafuegos de dependencias | `tests/architecture/tests/firewall.rs`, `ci/check-network-isolation.sh`, guarda en `ci/dist-inventory.py` |

Ninguna prueba contacta con relés ni con servicios públicos.

## Cortafuegos de dependencias

- `NETWORK_CRATES` (`sim-net`, `p2p-demo`) están fuera de la lista `ALLOWED_EXTERNAL`, que **no ha crecido**: ni `iroh` ni nada de su cierre entra en ella, y una prueba lo vigila. Para los crates de red se exige otra cosa (`network_violations`): todo paquete externo que alcanzan viene de crates.io (no de una ruta, git ni otro registro) y ninguno alcanza la capa de presentación.
- Ningún crate del núcleo ni binario del paquete puede alcanzar `sim-net`, `p2p-demo`, `iroh`, `iroh-relay` ni `noq` (prueba sintética y prueba sobre el espacio de trabajo real). Se comprobó que añadir `iroh-tickets` a `sim-map` hace fallar la prueba.
- **Hallazgo**: los metadatos de un espacio de trabajo unifican las características de todos los miembros. Con `sim-net` dentro, `tokio/net` (y `mio`, `socket2`) y `rand_core` aparecían bajo `sim-api` y `mcp-server`, que no los piden. El cortafuegos de antes, que leía `cargo metadata`, dio falsos positivos. Ahora cada miembro se resuelve por separado con `cargo tree -p` (lo que ese crate enlaza solo), conservando todas las características, todas las plataformas y las dependencias normales, de compilación y de desarrollo.
- `ci/check-network-isolation.sh` (en `ci/check.sh`) repite la comprobación con `cargo tree` y `ci/dist-inventory.py` falla si un crate de red llega a un binario empaquetado.

`CAPABILITY_MATRIX.md` no cambia: se genera de `sim_api::OPERATIONS` y el prototipo no añade ninguna operación a `sim-api`.

## Licencias

Ver `docs/THIRD_PARTY_NOTICES.md`: 181 crates de terceros solo del prototipo, ninguna sin licencia ni copyleft; cuatro identificadores SPDX (BSD-3-Clause, BSD-2-Clause, ISC y CDLA-Permissive-2.0) quedan fuera de la política actual del empaquetado, que no se ha tocado porque la red no va en el paquete.

## Recomendación para H2

Lo que funciona: el transporte, el relevo de coordinador entre dos nodos, el reloj compartido a 1,4 ms de resolución en localhost, la defensa frente a mensajes hostiles y un ancho de banda de ~4 KB/s por par que cabe en cualquier conexión. Lo que cuesta: 181 crates y 24 MB; y, sobre todo, que **la regla de choques por réplica reproduce la latencia del enlace como discrepancia física** (unos 0,5 m por cada 100 ms a 15 m/s).

Antes de portar el tráfico:

1. **Cuerpo cinemático colocable** (hecho en H2-9, sin usar todavía en `sim-net`): `sim_physics::Simulation::set_props` crea, mueve cada paso por velocidad hasta una pose objetivo y retira cajas Rapier (`Prop`, modo `Kinematic`), con el tamaño de un coche, acotadas a `MAX_PROPS` (256), deterministas y que los vehículos golpean y a los que sienten la velocidad. Es lo que la réplica necesita: sustituir el coche dinámico de `arena.rs` por un `Prop` colocado en la última pose y velocidad conocidas del vecino evitaría que pierda la velocidad al recolocarse. **No se ha cambiado `sim-net`**: la réplica sigue siendo el coche dinámico descrito arriba. Un `Prop` no es un actor (no sale en eventos ni en instantáneas), de modo que habría que informar del contacto con `Simulation::prop_contacts`.
2. Decidir si cada equipo simula también el tráfico cercano: el esquema «dueño de un solo vehículo» no se generaliza solo; hace falta asignar y traspasar la propiedad de los coches del tráfico, y esto no se ha probado.
3. Probar con dos máquinas reales, con NAT y con relés (activarlos es una decisión de despliegue: iroh los ofrece, pero implican servidores y datos que salen de la LAN).
4. Elegir una política de trampas y confianza (hoy ninguna), y decidir si el apodo de «equipo» tiene identidad más allá de la clave.
5. Con más de dos nodos hay que añadir la malla (los invitados deben conectarse entre sí): `Welcome` ya lleva la lista de miembros, falta que los usen.

## Reproducir

```sh
export CARGO_TARGET_DIR=...   # un directorio con espacio
cargo build -p p2p-demo --release
target/release/p2p-demo bench --script cruise --run-seconds 60                       # latencia, ancho de banda
target/release/p2p-demo bench --script cruise --run-seconds 30 --skew-ppm 500        # deriva con sincronización
target/release/p2p-demo bench --script cruise --run-seconds 30 --skew-ppm 500 --no-sync
target/release/p2p-demo bench --script ram --run-seconds 10 --delay-ms 100 --loss 0.05 --jitter-ms 20
target/release/p2p-demo bench --script cruise --run-seconds 12 --kill-host-after 5   # muerte del coordinador
cargo test -p sim-net -p p2p-demo -p architecture-tests
```

Las cifras de arriba salen de una sola pasada de cada orden (excepto la deriva con sincronización, repetida tras afinar el estimador); varían unas décimas entre ejecuciones y no tienen intervalos de confianza.
