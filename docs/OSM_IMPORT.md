# Importador OSM → OpenDRIVE (H2-4)

`osm2xodr` (`apps/osm2xodr`) convierte un extracto de OpenStreetMap (XML `.osm`) en un mapa OpenDRIVE que carga `sim-map` y, si se pide, en un paquete `.carsymmap` (`schema_version` 2) que usa el modelo de tráfico (`docs/TRAFFIC_MODEL.md`).

Es una **herramienta offline de desarrollo**: no forma parte del juego ni del paquete de distribución, no la usa ninguna crate del núcleo y no contiene código de red. Solo lee el fichero que se le da. Sus dependencias son las que ya usa el proyecto (`roxmltree`, `serde_json`, `sim-assets`, `sim-map`, `thiserror`), así que el cortafuegos de dependencias (`tests/architecture`) no necesita excepciones. No es accesible desde `simctl`; el paquete resultante sí se maneja con `simctl map validate` y `simctl map install` (`docs/CLI_REFERENCE.md`).

## Estado de los datos (leer primero)

- **No hay todavía ningún extracto real del Eixample en el repositorio ni se ha generado `eixample.carsymmap`.** La única petición a Overpass (2026-12-11, un solo intento) devolvió `502 Gateway Timeout` ("server at capacity") y, como se acordó, no se reintentó en bucle. Hasta que se obtenga el extracto, todo lo medido se hizo con un fixture a mano de 2x2 manzanas (`apps/osm2xodr/tests/fixtures/grid2x2.osm`, obra propia, MIT) y con una **rejilla sintética de 4x4 manzanas generada por los tests** (`apps/osm2xodr/tests/common/mod.rs`, obra propia, no es dato de OSM). Los números de abajo son de esos dos mapas.
- El test `real_eixample_extract_runs_if_present` ejecuta tráfico y semáforos sobre el extracto real si existe `data/raw/eixample.osm`; sin él imprime `SKIPPED: ...` y pasa. Un "ok" de ese test sin la línea `SKIPPED` indica que se ejecutó de verdad.

## Rejilla sintética 4x4 para la demo de Godot

Mientras no haya extracto real, la rejilla sintética de 4x4 manzanas (60 calles, 25 cruces, 17,3 km de carril; 5x5 ejes a 133,3 m girados 45°) sirve de mapa grande para ver el tráfico y los semáforos. Es **obra propia (MIT), no datos de OSM**: la genera el propio `osm2xodr` (`apps/osm2xodr/src/synthetic.rs`, el mismo código que usan los tests), el paquete lleva `license: MIT` y un `LICENSES` que dice que no hay datos de OpenStreetMap. No se guarda el `.carsymmap` en el repositorio ni se incluye en la distribución (los mapas de `assets/maps/` se guardan como fuentes, no empaquetados; el único incluido es el circuito).

```sh
ci/make-synthetic-grid.sh synthetic-grid.carsymmap     # o: osm2xodr --synthetic-grid --pack ... --id synthetic-grid
```

Para cargarlo en el juego: menú, "Instalar mapa desde archivo…", elegir el fichero, seleccionar "synthetic-grid", un punto de salida (`spawn-1`..`spawn-8`) y "Conducir"; después `T` para tráfico y semáforos (`docs/TRAFFIC_MODEL.md`). También: `simctl map install synthetic-grid.carsymmap`.

## Obtener el extracto (una sola petición de solo lectura)

Los extractos crudos van **fuera de git**: `data/raw/` está en `.gitignore`. Un único `curl` contra la API pública de Overpass, solo carreteras (`highway`) y sus nodos, con un identificador genérico del cliente:

```sh
mkdir -p data/raw
curl -sS -m 60 -A "osm2xodr-importer/0.1 (offline OSM conversion tool)" \
  --data-urlencode 'data=[out:xml][timeout:25];way["highway"](41.3895,2.1625,41.3945,2.1695);(._;>;);out;' \
  https://overpass-api.de/api/interpreter -o data/raw/eixample.osm
```

Ese `bbox` (sur, oeste, norte, este) abarca unas 4x4 manzanas alrededor de Passeig de Gràcia / Carrer d'Aragó / Mallorca / València (la malla de Cerdà tiene unos 133 m entre ejes y está girada unos 45° respecto al norte). Se pidió sin `meta`, de modo que no se descargan usuarios ni marcas de tiempo. Si el servidor responde con error, no insistir en bucle: esperar y reintentar a mano, o usar otro servidor o un extracto de Geofabrik recortado. Anotar la fecha de la descarga: va en `LICENSES`.

## Convertir

```sh
cargo run --release -p osm2xodr -- data/raw/eixample.osm \
  --out eixample.xodr \
  --pack eixample.carsymmap --id eixample --version 1.0.0 \
  --bbox 41.3895,2.1625,41.3945,2.1695 --extracted 2026-12-11
```

| Opción | Efecto |
|---|---|
| `--out` | escribe el `.xodr` |
| `--pack`, `--id`, `--version` | escribe el `.carsymmap` (licencia `ODbL-1.0` por defecto, `--license` la cambia; para datos propios de prueba, `MIT`) |
| `--bbox S,W,N,E` | descarta lo que queda fuera (grados) y lo registra en `LICENSES` |
| `--extracted` | fecha de la extracción, registrada en `LICENSES` |
| `--origin LAT,LON` | origen de la proyección (por defecto, el centro de las carreteras, redondeado a 1e-5°) |
| `--spawns N` | puntos de aparición del paquete (8 por defecto, máximo 64) |
| `--synthetic-grid` | en lugar de `<input.osm>`, usa la rejilla sintética 4x4 (licencia `MIT` por defecto, sin atribución OSM) |

El resumen sale por stderr: ways usados y descartados, carreteras, cruces, carreteras de conexión, kilómetros de carril y segmentos o movimientos descartados. Con la misma entrada y las mismas opciones la salida es idéntica byte a byte (los tests lo comprueban sobre el `.xodr` y el `.carsymmap`).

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
- Tamaños acotados: 128 MiB de entrada, 8 000 000 de nodos XML, 1 000 000 de nodos OSM, 200 000 vías, 2 000 nodos por vía, 256 etiquetas por vía. Se rechazan DTD, coordenadas fuera de rango y ids repetidos. El paquete resultante debe caber en los límites de `docs/MAP_FORMAT.md` (mapa de 4 MiB como máximo).

## Resultado medido

Mapa sintético de 4x4 manzanas (rejilla de 5x5 calles girada 45°, a 133 m, con una avenida de 4 carriles, una vía primaria, calles de un sentido y topes en los bordes; **no es OSM**), `cargo run -p osm2xodr`:

| | |
|---|---|
| Carreteras (tramos entre cruces) | 60 |
| Cruces | 25 |
| Carreteras de conexión | 270 |
| Carriles | 17,3 km de carril (calles y conexiones) |
| Movimientos descartados / segmentos descartados | 0 / 0 |

Tráfico (20 000 pasos = 333 s simulados, semilla 7, depuración):

| Coches | Semáforos | Mayor parada seguida de un coche | Velocidad media |
|---|---|---|---|
| 60 | no | 39 s | 6,4 m/s |
| 60 | sí | 107 s | 4,3 m/s |
| 120 | no | 51 s | 4,0 m/s |
| 120 | sí | 124 s | 3,2 m/s |

El fixture de 2x2 manzanas (25 coches): 20 s y 73 s. "Parada" es velocidad menor de 0,1 m/s; un cruce sirve una sola conexión cada vez, así que hay colas, pero ningún coche queda parado para siempre.

## Licencia de los datos (ODbL)

El mapa generado es una base de datos derivada de OpenStreetMap (`docs/DATA_LICENSES.md`, sección 1): se ofrece bajo **ODbL 1.0**, con "© OpenStreetMap contributors" y el enlace a la licencia. El share-alike afecta **solo a los datos del mapa**, no al código ni al juego. Por eso:

- vive en su propio directorio, `assets/maps/eixample/`, con su `ATTRIBUTION.md`;
- el paquete lleva su `LICENSES` con atribución, licencia, caja y fecha (`osm2xodr --pack` lo genera);
- **no se incluye en el binario ni en el paquete de distribución** todavía (`ci/package-linux.sh` solo empaqueta `carsym-circuit`);
- el extracto crudo no se versiona; el `.carsymmap` derivado sí podrá versionarse, como obra ODbL independiente, cuando exista.

Los fixtures de prueba son obra propia (MIT).

## Hallazgos del importador en `sim-traffic`

La primera ejecución del tráfico sobre este mapa encontró bloqueos que el circuito y los cruces sintéticos no mostraban; se corrigieron en `crates/sim-traffic` (`docs/TRAFFIC_MODEL.md`, "Prioridad en cruces"):

1. Un vehículo detrás de otro con destino distinto podía reservar el cruce y dejar a la cabeza de la cola sin turno para siempre. Ahora solo reserva el primero de cada carril.
2. Con un flujo continuo hacia una conexión, otras conexiones esperaban sin límite. Nadie se une al pelotón mientras otro espera.
3. Entre varios que piden a la vez ganaba siempre el que paraba más cerca de la línea. Ahora gana el que lleva más tiempo pidiendo.
