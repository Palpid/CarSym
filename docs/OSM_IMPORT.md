# Importador OSM → OpenDRIVE (H2-4)

`osm2xodr` (`apps/osm2xodr`) convierte un extracto de OpenStreetMap (XML `.osm`) en un mapa OpenDRIVE que carga `sim-map` y, si se pide, en un paquete `.carsymmap` (`schema_version` 2) que usa el modelo de tráfico (`docs/TRAFFIC_MODEL.md`).

Es una **herramienta offline de desarrollo**: no forma parte del juego ni del paquete de distribución, no la usa ninguna crate del núcleo y no contiene código de red. Solo lee el fichero que se le da. Sus dependencias son las que ya usa el proyecto (`roxmltree`, `serde_json`, `sim-assets`, `sim-map`, `thiserror`), así que el cortafuegos de dependencias (`tests/architecture`) no necesita excepciones. No es accesible desde `simctl`; el paquete resultante sí se maneja con `simctl map validate` y `simctl map install` (`docs/CLI_REFERENCE.md`).

## Estado de los datos (leer primero)

- **Hay un extracto real del Eixample y un mapa derivado versionado: `assets/maps/eixample/eixample.carsymmap`** (id `eixample`, versión `1.0.0`, `ODbL-1.0`, extraído el 2026-12-10, 265 kB; `assets/maps/eixample/ATTRIBUTION.md`). Overpass respondió `502` el 2026-12-11 (un intento, no se reintentó) y el propietario no pudo usar la exportación de openstreetmap.org (cola llena), así que el extracto salió de la **instantánea de Cataluña de Geofabrik del 2026-12-10** (275 MB, `cataluna-latest.osm.pbf`, fuera de git), recortada con `osmium` a la caja `41.3895,2.1625,41.3945,2.1695` y solo `highway`: `data/raw/eixample.osm` (514 vías, 1 437 nodos, gitignorado).
- El test `real_eixample_extract_runs_if_present` ejecuta tráfico y semáforos sobre ese extracto si existe `data/raw/eixample.osm`, con la misma caja con que se empaquetó el mapa; sin él imprime `SKIPPED: ...` y pasa (`ci/check.sh` clona el repositorio: **no ve `data/raw/` y ahí siempre lo salta**). Un "ok" sin la línea `SKIPPED` indica que se ejecutó de verdad.
- **Lo que no se ha hecho:** el propietario aún no ha visto este mapa en Godot, y el tráfico se ha medido solo con `simctl` y los tests. Los planes de semáforos son sintéticos (`docs/TRAFFIC_MODEL.md`).
- Además hay un fixture a mano de 2x2 manzanas (`apps/osm2xodr/tests/fixtures/grid2x2.osm`, obra propia, MIT) y una **rejilla sintética de 4x4 manzanas generada por los tests** (`apps/osm2xodr/tests/common/mod.rs`, obra propia, no es dato de OSM).

## Rejilla sintética 4x4 para la demo de Godot

Para una demo con más calles que el mapa real, la rejilla sintética de 4x4 manzanas (60 calles, 25 cruces, 17,3 km de carril; 5x5 ejes a 133,3 m girados 45°) sirve de mapa grande para ver el tráfico y los semáforos. Es **obra propia (MIT), no datos de OSM**: la genera el propio `osm2xodr` (`apps/osm2xodr/src/synthetic.rs`, el mismo código que usan los tests), el paquete lleva `license: MIT` y un `LICENSES` que dice que no hay datos de OpenStreetMap. No se guarda el `.carsymmap` en el repositorio ni se incluye en la distribución (los mapas de `assets/maps/` se guardan como fuentes, no empaquetados; el único incluido es el circuito).

```sh
ci/make-synthetic-grid.sh synthetic-grid.carsymmap     # o: osm2xodr --synthetic-grid --pack ... --id synthetic-grid
```

Para cargarlo en el juego: menú, "Instalar mapa desde archivo…", elegir el fichero, seleccionar "synthetic-grid", un punto de salida (`spawn-1`..`spawn-8`) y "Conducir"; después `T` para tráfico y semáforos (`docs/TRAFFIC_MODEL.md`). También: `simctl map install synthetic-grid.carsymmap`.

## Obtener el extracto

Los extractos crudos van **fuera de git**: `data/raw/` está en `.gitignore`.

**Lo que se hizo (Geofabrik + osmium).** Con Overpass caído. Las órdenes son una reconstrucción equivalente: el comando exacto de `osmium` no se guardó, y el resultado es el que describe `ATTRIBUTION.md`.

```sh
mkdir -p data/raw && cd data/raw
curl -sSLO https://download.geofabrik.de/europe/spain/cataluna-latest.osm.pbf   # 275 MB, instantánea de 2026-12-10
osmium extract -b 2.1625,41.3895,2.1695,41.3945 cataluna-latest.osm.pbf -o box.osm.pbf        # osmium usa W,S,E,N
osmium tags-filter box.osm.pbf w/highway -o eixample.osm        # solo vías con `highway`, con sus nodos
```

(`osmium` se instaló con brew; la caja es la misma de abajo, en el orden `sur,oeste,norte,este` que usa `osm2xodr`.) Anotar la fecha de la instantánea: va en `LICENSES`. El resultado, 514 vías y 1 437 nodos, no se versiona.

**Alternativa: una sola petición a Overpass** (solo lectura, identificador genérico del cliente; si el servidor responde con error, no insistir en bucle):

```sh
curl -sS -m 60 -A "osm2xodr-importer/0.1 (offline OSM conversion tool)" \
  --data-urlencode 'data=[out:xml][timeout:25];way["highway"](41.3895,2.1625,41.3945,2.1695);(._;>;);out;' \
  https://overpass-api.de/api/interpreter -o data/raw/eixample.osm
```

La caja `41.3895,2.1625,41.3945,2.1695` (sur, oeste, norte, este) abarca unas 4x4 manzanas alrededor de Passeig de Gràcia / Carrer d'Aragó / Mallorca / València (la malla de Cerdà tiene unos 133 m entre ejes y está girada unos 45° respecto al norte).

## Convertir

```sh
cargo run --release -p osm2xodr -- data/raw/eixample.osm \
  --out eixample.xodr \
  --pack eixample.carsymmap --id eixample --version 1.0.0 \
  --bbox 41.3895,2.1625,41.3945,2.1695 --extracted 2026-12-10
```

Para regenerar el mapa versionado: la orden de arriba con `--pack assets/maps/eixample/eixample.carsymmap` (sin `--out`), y `simctl map validate` sobre el resultado. Con la misma entrada sale el mismo fichero.

| Opción | Efecto |
|---|---|
| `--out` | escribe el `.xodr` |
| `--pack`, `--id`, `--version` | escribe el `.carsymmap` (licencia `ODbL-1.0` por defecto, `--license` la cambia; para datos propios de prueba, `MIT`) |
| `--bbox S,W,N,E` | descarta lo que queda fuera (grados) y lo registra en `LICENSES` |
| `--extracted` | fecha de la extracción, registrada en `LICENSES` |
| `--origin LAT,LON` | origen de la proyección (por defecto, el centro de las carreteras, redondeado a 1e-5°) |
| `--spawns N` | puntos de aparición del paquete (8 por defecto, máximo 64) |
| `--synthetic-grid` | en lugar de `<input.osm>`, usa la rejilla sintética 4x4 (licencia `MIT` por defecto, sin atribución OSM) |

El resumen sale por stderr: ways usados y descartados, carreteras, cruces, carreteras de conexión, kilómetros de carril y segmentos o movimientos descartados, y una segunda línea con la conectividad del grafo de carriles (`sim-map`, `LaneGraph::connectivity`): carriles, mayor componente fuertemente conexa, qué parte llega a ella o se alcanza desde ella y carriles sin salida. Con la misma entrada y las mismas opciones la salida es idéntica byte a byte (los tests lo comprueban sobre el `.xodr` y el `.carsymmap`).

## Qué se importa

- **Marco de coordenadas** (escrito en el encabezado del `.xodr`, en un comentario y en `<geoReference>`): plano tangente local sobre WGS84 en el origen, X al este, Y al norte, Z arriba, metros, sistema dextrógiro, yaw antihorario desde +X, como el resto del núcleo. La escala es la de los radios de curvatura del elipsoide en el origen; a menos de 1 km del origen el resultado difiere de una proyección geodésica en mucho menos de 0,1 m (test contra haversine). `geoReference` declara `+proj=aeqd` con ese origen porque coincide a esa escala; no es una transformación exacta. Se rechaza un extracto con puntos a más de 50 km del origen.
- **Vías:** `highway` en la lista explícita `primary`, `secondary`, `tertiary`, `residential`, `service`. Se descartan `area=yes`, `access`/`motor_vehicle`/`motorcar` = `no` o `private`, y `service` = `parking_aisle`, `driveway`, `drive-through`, `emergency_access`. El resto (aceras, `footway`, edificios, `_link`, `living_street`, `pedestrian`...) no se importa.
- **Sentido:** `oneway=yes|true|1` (y `junction=roundabout`) un sentido; `oneway=-1|reverse` se invierte el orden de nodos; lo demás, doble sentido. **No se leen restricciones de giro** (`type=restriction`): todos los giros posibles se generan.
- **Carriles por sentido** (`lanes` total si hay etiqueta; si no, valor por defecto), con máximo 4 por sentido:

  | `highway` | doble sentido | un sentido | ancho de carril |
  |---|---|---|---|
  | primary, secondary | 2 | 2 | 3,5 m |
  | tertiary | 1 | 2 | 3,25 m |
  | residential, service | 1 | 1 | 3,0 m |

  En doble sentido `lanes=N` da `ceil(N/2)` por sentido; no se leen `lanes:forward`/`lanes:backward`. Un sentido único se centra sobre el eje de la vía (`laneOffset`).
- **Geometría de carreteras:** la polilínea de OSM, recortada en cada cruce y con las esquinas redondeadas con arcos tangentes (`sim-map` exige línea de referencia continua en rumbo). Una esquina que no admite radio mayor que el semiancho de la calzada más 1 m, o que gira más de unos 69°, parte la vía en ese nodo (un cruce de dos ramales).
- **Cruces:** un nodo donde terminan, se encuentran o se unen vías, o donde cambia algo, es un cruce; los nodos de cruce a menos de 12 m (`merge_distance`) se funden en uno (calzadas separadas, tramos cortos). Cada ramal termina a `6 m + semiancho` del cruce (`2 m + semiancho` en uniones de dos). Los segmentos de menos de 8 m, o que unen un cruce consigo mismo, se descartan (se cuentan en `segments_dropped`).
- **Movimientos:** de cada carril entrante a cada rama saliente salvo vueltas en U (giro de más de 150°). Recto (giro menor de 30°): cada carril al de su posición contada desde el bordillo (los sobrantes se funden en el último); derecha: del carril del bordillo al del bordillo; izquierda: del más interior al más interior. Cada movimiento es una carretera de conexión de un carril, línea-arco-línea tangente entre los centros de carril; si no hay trazado razonable (radio menor de 2,5 m) se descarta y se cuenta en `movements_skipped`. Bajo 8° de giro la conexión es una recta (puede haber un salto de rumbo de unos grados en los extremos).
- **Elevación:** plana, `z = 0` en todo el mapa; no se escribe `elevationProfile`.

## Simplificaciones y límites conocidos

- **Chaflanes del Eixample:** no se modelan. En OSM los ejes de las calles se cruzan en un nodo; el chaflán es de los edificios. El cruce se resuelve con ramales recortados y conexiones en arco. No hay aceras, bordillos ni edificios.
- Sin elevación, sin marcas viales reales, sin aparcamiento, carril bici ni carril bus; el número de carriles es una estimación por defecto, no un dato.
- Sin restricciones de giro (`type=restriction`), sin sentidos prohibidos por vehículo, sin prioridades ni señales de stop/ceda: el modelo de tráfico no las usa.
- Sin planes de semáforo reales (no hay datos abiertos, `docs/DATA_LICENSES.md`): `enable_signals` genera planes sintéticos. Los semáforos de OSM (`highway=traffic_signals`) no se leen.
- Rotondas y bucles de una sola vía cerrados sobre sí mismos (inicio y fin en el mismo nodo) se pierden salvo que otra vía los corte; los giros de más de unos 69° se convierten en cruces de dos ramales.
- Conexiones entre carriles distintos: el tráfico no cambia de carril, así que un carril solo puede seguir por las conexiones que se le generan.
- Tamaños acotados: 128 MiB de entrada, 8 000 000 de nodos XML, 1 000 000 de nodos OSM, 200 000 vías, 2 000 nodos por vía, 256 etiquetas por vía. Se rechazan DTD, coordenadas fuera de rango y ids repetidos. El paquete resultante debe caber en los límites de `docs/MAP_FORMAT.md` (mapa de 16 MiB como máximo).

## Resultado medido

Mapa sintético de 4x4 manzanas (rejilla de 5x5 calles girada 45°, a 133 m, con una avenida de 4 carriles, una vía primaria, calles de un sentido y topes en los bordes; **no es OSM**), `cargo run -p osm2xodr`:

| | |
|---|---|
| Carreteras (tramos entre cruces) | 60 |
| Cruces | 25 |
| Carreteras de conexión | 270 |
| Carriles | 17,3 km de carril (calles y conexiones) |
| Movimientos descartados / segmentos descartados | 0 / 0 |

Tráfico (20 000 pasos = 333 s simulados, semilla 7, lanzamiento; modelo de cruces de H2-10, `cargo test --release -p osm2xodr --test traffic -- --nocapture`):

| Coches | Semáforos | Mayor parada seguida de un coche | Velocidad media |
|---|---|---|---|
| 60 | no | 29 s | 8,1 m/s |
| 60 | sí | 33 s | 5,7 m/s |
| 120 | no | 29 s | 6,2 m/s |
| 120 | sí | 56 s | 4,8 m/s |

(Antes de H2-10: 39 s / 6,4 m/s, 107 s / 4,3 m/s, 51 s / 4,0 m/s y 124 s / 3,2 m/s.) El fixture de 2x2 manzanas (25 coches): 41 s sin semáforos y 39 s con ellos (antes 20 s y 73 s: el pelotón de una conexión ya no frena a todo el cruce, y la mayor parada de un coche concreto puede subir o bajar). "Parada" es velocidad menor de 0,1 m/s.

### Eixample real (H2-10)

Importación de `data/raw/eixample.osm` con la caja de arriba (`osm2xodr`, stderr):

| | |
|---|---|
| Vías de OSM usadas / descartadas | 68 / 446 |
| Carreteras (tramos entre cruces) | 68 |
| Cruces | 42 |
| Carreteras de conexión | 191 |
| Carriles de conducción | 397, 12,82 km de carril (calles y conexiones) |
| Segmentos descartados / movimientos descartados | 7 / 16 |
| Tamaño del `.carsymmap` | 265 kB |

**Qué se descarta y por qué.** 446 vías: 252 `footway`, 52 `steps`, 42 `living_street`, 40 `cycleway`, 19 `pedestrian`, 13 `corridor`, 1 `bus_stop`, 21 `service=parking_aisle` y 6 que no dejan un tramo utilizable dentro de la caja. Todo eso se descarta correctamente salvo una decisión que conviene saber: **`living_street` no se importa** (42 vías, todas a 10 km/h: los tramos de Carrer del Consell de Cent, los laterales de Passeig de Gràcia y algún tramo de Pau Claris, Roger de Llúria y Rambla de Catalunya). Son calles que se pueden conducir por ellas, así que el mapa no tiene esos tramos. Se dejaron fuera porque el modelo no tiene velocidad por vía ni sentido restringido por vehículo; si se incluyen, el modelo las trataría como calles normales. Los 7 segmentos descartados son de menos de 8 m o unen un cruce consigo mismo; los 16 movimientos descartados son giros cuyo arco no admite un radio de 2,5 m.

**Conectividad del grafo de carriles** (sin cambio de carril, un carril solo sigue por las conexiones que se le generan): el mayor componente fuertemente conexo, donde un coche puede circular sin fin, tiene solo **24 carriles, el 6,0 % de los carriles y 0,64 km de 12,82**; el 8,1 % de los carriles llega a él y el 14,1 % se alcanza desde él; 38 carriles no tienen salida (los de la caja del mapa). Es decir, **casi toda la red es de paso: los coches entran por un borde del recorte y salen por otro**, no circulan sin fin. En las medidas de abajo un coche vive de media unos 85 s (588 salidas en 333 s con 150 coches) y recorre unos 300 m antes de salir. Las causas son el recorte (la zona es de unas 4x4 manzanas), calles de sentido único que no se cierran dentro de la caja y que un coche no cambia de carril (un carril central solo sigue recto). No se restringe el tráfico al componente grande: dejaría 24 carriles, y los coches de paso son tráfico legítimo. Un intento de permitir giros desde todos los carriles de una calle no mejoró el componente (24 carriles) y empeoró la velocidad media; se descartó.

**Tráfico por `simctl`** (mapa del paquete, `session` con `create_world` `{"map":{"path":...}}`, `enable_traffic` semilla 7, `enable_signals` sintéticos semilla 3, 20 000 pasos = 333 s, lectura cada 60 pasos; la parada se mide en muestras de 1 s):

| Coches | Semáforos | Velocidad media | Mayor parada | Salidas del mapa | Pasos/s |
|---|---|---|---|---|---|
| 100 | no | 4,6 m/s | 67 s | 532 | 79 700 |
| 100 | sí | 3,9 m/s | 80 s | 435 | 75 700 |
| 200 | no | 3,2 m/s | 44 s | 759 | 50 100 |
| 200 | sí | 3,0 m/s | 90 s | 640 | 48 200 |

Pasos/s es el tiempo de pared de una sola orden `advance_simulation` de 20 000 pasos, incluido el arranque de `simctl` y la carga del mapa; el tiempo real son 60. El test del extracto (150 coches con semáforos, tráfico directo, misma caja que el paquete) da una parada máxima de 89 s y una velocidad media de 3,5 m/s, y sin la caja (todo el extracto) 100 s y 3,5 m/s. Antes de H2-10 el mismo test fallaba con 320 s (todo el tiempo de la prueba), 1,0 m/s y 135 salidas. **Límites:** una máquina, un solo mapa pequeño, semáforos sintéticos, sin cambios de carril ni origen-destino, y no se ha visto en Godot.

## Licencia de los datos (ODbL)

El mapa generado es una base de datos derivada de OpenStreetMap (`docs/DATA_LICENSES.md`, sección 1): se ofrece bajo **ODbL 1.0**, con "© OpenStreetMap contributors" y el enlace a la licencia. El share-alike afecta **solo a los datos del mapa**, no al código ni al juego. Por eso:

- vive en su propio directorio, `assets/maps/eixample/`, con su `ATTRIBUTION.md`;
- el paquete lleva su `LICENSES` con atribución, licencia, caja y fecha (`osm2xodr --pack` lo genera);
- **no se incluye en el binario ni en el paquete de distribución** todavía (`ci/package-linux.sh` solo empaqueta `carsym-circuit`);
- el extracto crudo no se versiona; el `.carsymmap` derivado sí (`assets/maps/eixample/eixample.carsymmap`), como obra ODbL independiente, con la fuente (Geofabrik 2026-12-10), la fecha y los cambios en su `ATTRIBUTION.md` y en el `LICENSES` del paquete.

Los fixtures de prueba son obra propia (MIT).

## Hallazgos del importador en `sim-traffic`

La primera ejecución del tráfico sobre este mapa encontró bloqueos que el circuito y los cruces sintéticos no mostraban; se corrigieron en `crates/sim-traffic` (`docs/TRAFFIC_MODEL.md`, "Prioridad en cruces"):

1. Un vehículo detrás de otro con destino distinto podía reservar el cruce y dejar a la cabeza de la cola sin turno para siempre. Ahora solo reserva el primero de cada carril.
2. Con un flujo continuo hacia una conexión, otras conexiones esperaban sin límite. Nadie se une al pelotón mientras otro espera.
3. Entre varios que piden a la vez ganaba siempre el que paraba más cerca de la línea. Ahora gana el que lleva más tiempo pidiendo.

## Hallazgos del extracto real (H2-10)

El test con el extracto real falló (parada de 320 s, velocidad media 1,0 m/s, 135 salidas). Se instrumentó `sim-traffic` y se miró qué coches estaban parados, dónde y por qué, en lugar de suponer; resultaron **tres causas distintas en `sim-traffic`, ninguna en la topología importada**, y se corrigieron sin tocar los umbrales del test ni nada específico de este mapa:

1. **Carriles más cortos que un coche.** Donde dos cruces están a menos de unos 20 m (el extracto los tiene a 6-30 m), la calle entre ellos mide 3 a 9 m, menos que un coche con su hueco. Un coche parado en la línea de ese carril no puede sacar su parte trasera del cruce anterior, no lo libera, y los cruces de alrededor se bloquean en anillo. Evidencia: al final de la prueba 13 coches tenían un cruce reservado y estaban parados con el centro a 1,2-2,2 m del inicio de carriles de 2,8 a 6,2 m, esperando el cruce siguiente. Corrección: el cruce anterior se libera cuando el coche ha llegado todo lo adentro que puede del carril corto (`clear_distance`). Parada máxima 320 s a 314 s, velocidad media 1,0 a 1,8 m/s (con otras causas aún sin resolver); en un fixture de calles a 18 m el mismo test pasa de 314 s a 22 s.
2. **Inanición por el desempate.** Un coche (el 52) llevaba más de 300 s el primero de su carril: durante cada verde el cruce atendía a otros, porque el tiempo de espera se reiniciaba con cada rojo y entonces los que esperaban se ordenaban por lo cerca de la línea que se habían parado. Corrección: el tiempo de espera cuenta a través del rojo. 314 s a 199 s.
3. **Un cruce sirve una sola conexión cada vez.** Con 6 carriles por sentido (`lanes=6`), un cruce de dos arterias tiene conexiones de 31 m y 10 carriles que compiten; sirve unos pocos coches por verde. Corrección: dos conexiones del mismo cruce que no comparten espacio de calzada van a la vez (`docs/TRAFFIC_MODEL.md`). 199 s a 100 s, velocidad media 1,8 a 3,5 m/s; la rejilla sintética mejora (60 coches sin semáforos: 39 s a 29 s, 6,4 a 8,1 m/s).

Cada causa tiene su test (con mutación comprobada; `docs/TEST_REPORT.md`). Sigue sin resolver el interbloqueo físico de una trama de calles de un sentido con manzanas más cortas que dos coches y densidad alta (en un fixture de bloques de 24 m, 40 coches: paradas de unos 270 s): un anillo de carriles cortos llenos no se deshace sin cambiar de carril. Esa pauta no aparece en el extracto real a 150 coches (89 s) ni a 200 por la API (90 s).
