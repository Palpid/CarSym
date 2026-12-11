# Mapa del Eixample (Barcelona): licencia y atribución

`eixample.carsymmap` (id `eixample`, versión `1.0.0`) es un paquete de mapa generado por `osm2xodr` (`docs/OSM_IMPORT.md`) a partir de datos de OpenStreetMap. Contiene una pequeña zona del Eixample (unas 4x4 manzanas alrededor de Passeig de Gràcia, Aragó, Mallorca y València): 68 calles, 42 cruces, 12,8 km de carril, 265 kB. Es una **base de datos derivada** de OpenStreetMap y un artefacto aparte del código de CarSym (MIT): lo que se dice aquí vale solo para este mapa.

## Atribución

© OpenStreetMap contributors. Los datos de este mapa proceden de OpenStreetMap, <https://www.openstreetmap.org/copyright>.

## Licencia de los datos

Open Database License (ODbL) 1.0: <https://opendatacommons.org/licenses/odbl/1-0/>

El mapa es una base de datos derivada (*Derivative Database*) de OpenStreetMap y se ofrece bajo la ODbL 1.0. El share-alike (ODbL 4.4) se aplica **a los datos de este mapa**: quien lo redistribuya, o redistribuya una base derivada de él, debe hacerlo bajo ODbL, con esta atribución y manteniendo el aviso. **No se aplica al código de CarSym ni al resto del juego**, que se distribuyen aparte y con sus propias licencias (el mapa va en su directorio y su paquete lleva su propio `LICENSES`; no se mezcla con ningún otro dato ni se enlaza dentro de un binario). Una obra producida a partir del mapa (por ejemplo, una captura de pantalla del juego) es una *Produced Work* (ODbL 4.3): basta con la atribución.

## Origen

| Campo | Valor |
|---|---|
| Fuente | OpenStreetMap, instantánea de Cataluña de Geofabrik (`cataluna-latest.osm.pbf`, <https://download.geofabrik.de/europe/spain/cataluna.html>) |
| Fecha de extracción | **2026-12-10** (fecha de la instantánea de Geofabrik) |
| Caja (sur, oeste, norte, este) | 41.3895, 2.1625, 41.3945, 2.1695 |
| Id y versión del paquete | `eixample`, `1.0.0` |
| Licencia declarada en el paquete | `ODbL-1.0`; atribución `(c) OpenStreetMap contributors` |
| Extracto crudo | `data/raw/eixample.osm`, 514 vías y 1 437 nodos solo de `highway`; **no se versiona** (`data/raw/` está en `.gitignore`) |

## Cambios respecto a los datos de OpenStreetMap

1. Recorte de la instantánea a la caja de arriba y solo elementos `highway`, con `osmium` (paso manual previo).
2. `osm2xodr` usa 68 de las 514 vías: `primary`, `secondary`, `tertiary`, `residential` y `service` (sin `parking_aisle`, `driveway`, `drive-through` ni `emergency_access`, y sin `access`/`motor_vehicle`/`motorcar` = `no`/`private`). Se dejan fuera aceras (`footway`, 252), escaleras (52), calles de uso residencial restringido (`living_street`, 42), carriles bici (40), peatonales (19), pasillos (13) y 21 aparcamientos; 6 vías más quedan sin un tramo utilizable dentro de la caja.
3. Proyección a un plano métrico local y conversión a OpenDRIVE: **los carriles, los cruces y las carreteras de conexión se generan** (número de carriles por defecto según `highway`, sin giros prohibidos ni datos de carril reales). Siete tramos de menos de 8 m y 16 movimientos sin trazado razonable se descartan.
4. Se empaqueta como `.carsymmap` (`map.xodr` y `LICENSES`) con manifiesto de `sim-assets`.

## Alcance

- El extracto crudo `.osm` no se versiona; el `.carsymmap` sí, como obra ODbL independiente.
- El mapa no se incluye en el binario del juego ni en el paquete de distribución (`ci/package-linux.sh` solo empaqueta `carsym-circuit`).
- Se regenera con la orden de `docs/OSM_IMPORT.md` y el mismo extracto; la salida es idéntica byte a byte.
- Los fixtures de prueba del importador (`apps/osm2xodr/tests/`) son obra propia (MIT) y no contienen datos de OpenStreetMap.
