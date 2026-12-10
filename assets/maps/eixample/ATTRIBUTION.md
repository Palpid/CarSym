# Mapa del Eixample (Barcelona): licencia y atribución

**Estado: sin datos.** Este directorio está reservado para el mapa derivado de OpenStreetMap que genera `osm2xodr` (`docs/OSM_IMPORT.md`). Todavía no hay extracto ni mapa: la petición a Overpass del 2026-12-11 falló con `502` y no se reintentó. Cuando se genere, este fichero se completa con la fecha real y se añade el `.carsymmap` junto a él.

## Atribución

© OpenStreetMap contributors. Los datos de mapa que se generen aquí proceden de OpenStreetMap, <https://www.openstreetmap.org/copyright>.

## Licencia de los datos

Open Database License (ODbL) 1.0: <https://opendatacommons.org/licenses/odbl/1-0/>

El mapa generado es una base de datos derivada (*Derivative Database*) de OpenStreetMap. Se ofrece bajo la ODbL 1.0. El share-alike (ODbL 4.4) se aplica **solo a los datos de este mapa**, no al código de CarSym ni a ninguna otra parte del juego, que se distribuyen aparte y con sus propias licencias.

## Origen

| Campo | Valor |
|---|---|
| Fuente | OpenStreetMap, API Overpass pública (`https://overpass-api.de/api/interpreter`) |
| Consulta | `way["highway"]` con sus nodos, una sola petición de solo lectura |
| Caja pedida (sur, oeste, norte, este) | 41.3895, 2.1625, 41.3945, 2.1695 |
| Fecha de extracción | **pendiente** (intento fallido el 2026-12-11) |
| Cambios | Vías filtradas por una lista explícita de `highway`, proyectadas a un plano métrico local y convertidas a OpenDRIVE por `osm2xodr`; los carriles, cruces y carreteras de conexión se generan. Ver `docs/OSM_IMPORT.md` |

## Alcance

- El extracto crudo `.osm` no se versiona (`data/raw/` está en `.gitignore`).
- El mapa no se incluye en el binario del juego ni en el paquete de distribución.
- Los fixtures de prueba del importador (`apps/osm2xodr/tests/`) son obra propia (MIT) y no contienen datos de OpenStreetMap.
