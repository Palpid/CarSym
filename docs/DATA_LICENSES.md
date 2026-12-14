# Licencias de datos externos (H2: tráfico del Eixample)

> Nota: esto es un análisis técnico de las fuentes primarias, **no es asesoramiento legal**. Verificado el 2026-12-10. Lo no comprobado se marca como **NO VERIFICADO**.

> El registro por activo (origen, hash, licencia, estado de redistribución) vive en `assets/assets-manifest.json` y se comprueba con `ci/check-assets-manifest.sh`: `docs/ASSETS_MANIFEST.md`. Este documento es el análisis; el manifiesto, el inventario.

## Resumen

| Fuente | Licencia | Atribución | Redistribuir en repo/paquete | Share-alike |
|---|---|---|---|---|
| OpenStreetMap | ODbL 1.0 | "© OpenStreetMap contributors" + enlace a la licencia | Sí, con condiciones | Sí, para bases de datos derivadas |
| Open Data BCN (datasets citados) | CC BY 4.0 | "Source of the data: Barcelona City Council" | Sí, indicando cambios | No |
| OMC / IMD (Generalitat) | NO VERIFICADO | NO VERIFICADO | NO VERIFICADO | NO VERIFICADO |
| CARLA (mapas y activos, H3) | Código MIT; activos propios CC-BY; autorización escrita del equipo CARLA (CVC/UAB) | Reconocimiento de CARLA / CVC / UAB | Sí, dentro del alcance de la autorización | No |

## 1. OpenStreetMap (ODbL 1.0)

Fuentes: <https://www.openstreetmap.org/copyright>, <https://opendatacommons.org/licenses/odbl/1-0/>, <https://osmfoundation.org/wiki/Licence/Attribution_Guidelines>, <https://osmfoundation.org/wiki/Licence/Community_Guidelines>.

- **Atribución.** Hay que acreditar a "OpenStreetMap" y dejar claro que los datos están bajo la ODbL (enlazar a la licencia o incluir su texto). Formas aceptadas: "© OpenStreetMap contributors", "© OpenStreetMap", "Map data from OpenStreetMap". Para juegos y simulaciones las directrices admiten pantalla de inicio, vista de juego, créditos o menú. Si se distribuyen los datos, ponerla en un README o en los metadatos.
- **Redistribuir datos OSM (o un extracto) en el repo/paquete.** Permitido. Al comunicar públicamente la base de datos hay que incluir copia de la licencia y mantener los avisos (ODbL 4.2).
- **Share-alike (ODbL 4.4).** Una *Derivative Database* (base de datos adaptada o extraída de OSM) que se use públicamente debe publicarse solo bajo ODbL (o versión posterior/licencia compatible). Además, quien la use públicamente debe ofrecer a los receptores una copia legible por máquina o un fichero de cambios (ODbL 4.6).
- **Produced Work (ODbL 4.5, 4.3).** Un resultado generado a partir de la base (imagen, mapa renderizado, etc.) no convierte por sí solo en derivada esa obra, pero al usarlo públicamente hay que incluir un aviso (p. ej. "Contains information from OpenStreetMap, which is made available here under the Open Database License (ODbL)").
- **Uso interno** de una base derivada, sin comunicarla al público, no activa el share-alike (ODbL 4.5).
- **Qué implica distribuir un paquete de mapa derivado dentro de un juego.** Interpretación técnica, no legal: un paquete que contenga geometría/red viaria/atributos extraídos de OSM (por ejemplo el `.map` de `docs/MAP_FORMAT.md`) se parece a una Derivative Database. Por tanto: (a) debe ofrecerse bajo ODbL (el paquete de mapa, no necesariamente el código ni el resto del juego); (b) debe incluir la atribución y la licencia; (c) debe ofrecerse una copia legible por máquina. Mantener el paquete de mapa como artefacto separado del binario facilita aislar el alcance del share-alike. Renderizar solo imágenes (Produced Work) tiene menos obligaciones, pero no sirve a una simulación que necesita la red viaria.
- **Mezcla con datos no-OSM.** Las Community Guidelines indican que si un tipo de dato de un corte regional es enteramente no-OSM, ambos conjuntos se tratan como independientes (*Collective Database*). Los criterios de "sustancial" y de geocodificación quedan **NO VERIFICADOS** (la página solo los menciona). Conviene guardar los datos de Open Data BCN en ficheros distintos de los derivados de OSM y no fusionarlos en la misma tabla/capa de datos.
- **Aviso del sitio:** la documentación de OSM tiene licencia CC BY-SA 2.0, aparte de los datos.

## 2. Open Data BCN (Ajuntament de Barcelona)

Términos de uso: <https://opendata-ajuntament.barcelona.cat/en/node/52>.

- **Licencia general:** CC BY 4.0 para la mayoría de datasets. Algunos con datos de terceros usan CC BY-ND 4.0 (la propia página lo describe con una contradicción respecto a adaptaciones; revisar cada dataset). Cada dataset indica su propia licencia, y el Ayuntamiento puede cambiar términos.
- **Atribución requerida:** "Source of the data: Barcelona City Council" (en HTML, enlazada). Hay que identificar los cambios realizados al distribuir.
- **Condiciones adicionales** (Ley 37/2007, art. 8): no alterar el contenido ni distorsionar su sentido, citar la fuente y referenciar los datos más actualizados. Se pide informar al Ayuntamiento de proyectos derivados; puede pedir estadísticas de uso. No sugerir respaldo del Ayuntamiento. Los datos se ofrecen "tal cual", sin garantía; "Open Data BCN" y su logo son marcas registradas.
- **Redistribución en repo/paquete:** permitida por CC BY 4.0 (uso comercial y no comercial), con atribución e indicación de cambios. **Share-alike: ninguno.** Ojo: la advertencia sobre "no alterar" choca con generar datos derivados (p. ej. normalizar o agregar); NO VERIFICADO cómo se interpreta, tratar los datos transformados como "adaptaciones" y documentar los cambios.

### Datasets relevantes (todos CC BY 4.0 según su ficha)

| Dataset | URL | Contenido | Frecuencia |
|---|---|---|---|
| Estado del tráfico por tramos (`trams`) | <https://opendata-ajuntament.barcelona.cat/data/en/dataset/trams> | Nivel de servicio cualitativo 1-5 por tramo (sensores magnéticos, infrarrojos, cámaras). Tiempo real (.dat) e histórico mensual CSV desde oct. 2017. | 5 min |
| Relación de tramos (`transit-relacio-trams`) | <https://opendata-ajuntament.barcelona.cat/data/en/dataset/transit-relacio-trams> | Código de tramo, descripción y coordenadas (CSV ancho y largo): geometría de tramos. | Según necesidad |
| Estado del tráfico por itinerarios (`itineraris`) | <https://opendata-ajuntament.barcelona.cat/data/en/dataset/itineraris> | Estado en tiempo real, comparado con tiempos medios, predicción a 15 min; histórico mensual desde nov. 2017. | 5 min |
| Aforos de movilidad, detalle (`aforaments-detall`) | <https://opendata-ajuntament.barcelona.cat/data/en/dataset/aforaments-detall> | `Valor_IMD`: media de vehículos por punto de aforo, mes y tipo de día. CSV anual 2017-2025. | Anual |
| Inventario de semáforos (`infraestructures-inventari-semafors`) | <https://opendata-ajuntament.barcelona.cat/data/en/dataset/infraestructures-inventari-semafors> | Posición, tipo, distrito/barrio, fechas de alta/baja de cada elemento semafórico. | Semanal |

El dataset `aforaments-equipament` (equipos de aforo, referenciado por `Id_aforament`) **no se ha abierto**: NO VERIFICADO su licencia y campos.

### Volúmenes horarios y ciclos semafóricos

- **Volúmenes horarios: no existen en estos datasets.** `aforaments-detall` da promedios mensuales por tipo de día (no horarios). `trams` e `itineraris` dan un nivel cualitativo 1-5 cada 5 min, no recuentos de vehículos. Existen perfiles horarios implícitos solo a través del histórico de niveles de servicio (cualitativo, no veh/h). No se ha encontrado un dataset de recuentos horarios en Open Data BCN; **NO VERIFICADO** que no exista en otro portal.
- **Ciclos semafóricos: no existen.** El inventario de semáforos solo contiene identidad, tipo, ubicación y fechas; sin fases ni tiempos. No se encontró ningún dataset abierto con planes semafóricos. Habrá que modelar los ciclos con supuestos propios documentados.

## 3. OMC / IMD (Observatori de la Mobilitat de Catalunya)

Fuentes: <https://omc.cat/en/about-us>, <https://omc.cat/w/capacity-plan>.

- La página de OMC explica que la IMD (intensidad media diaria de vehículos en un punto de la vía) se puede obtener; el aforo procede de la red viaria de la Generalitat de Catalunya (Servicio de equipamientos viarios de la Dirección General de Infraestructuras de Movilidad, traducción propia del inglés) y el portal lo gestiona la ATM por encargo de la Generalitat. Describe sus datos como públicos y agregados.
- **Licencia, texto de atribución, permiso de redistribución e impacto share-alike: NO VERIFICADOS.** Las páginas halladas no declaran licencia. No usar ni incluir datos OMC en el repo hasta revisar el aviso legal del OMC y el portal de datos abiertos de la Generalitat, o pedir confirmación por escrito.
- La IMD de la ciudad de Barcelona ya está disponible bajo CC BY 4.0 en `aforaments-detall` (sección 2), por lo que no es necesario OMC para el Eixample.
- **Horarios / ciclos:** la IMD es media diaria; no es una serie horaria. NO VERIFICADO si OMC ofrece series horarias.

## Recomendaciones para el repo

1. Aviso de créditos del juego/simulador: "© OpenStreetMap contributors (ODbL 1.0, https://www.openstreetmap.org/copyright)" y "Source of the data: Barcelona City Council".
2. Paquete de mapa derivado de OSM: publicarlo bajo ODbL, como artefacto separado, con licencia y atribución dentro.
3. Mantener los datos de Open Data BCN en ficheros separados del paquete OSM y registrar cada transformación.
4. Añadir estas fuentes a `docs/THIRD_PARTY_NOTICES.md` cuando se incorporen datos reales.
5. Datos horarios y ciclos semafóricos: generarlos sintéticamente (calibrados con IMD y niveles de servicio) y declararlo como supuesto.

## 4. Aplicación (H2-4)

El importador `osm2xodr` y el directorio `assets/maps/eixample/` aplican la sección 1: el mapa derivado de OSM se mantiene como artefacto separado, con su atribución y la ODbL, y fuera del binario y del paquete de distribución. Ver `docs/OSM_IMPORT.md`. Overpass falló el 2026-12-11 (502, sin reintentos); el extracto salió de la instantánea de Cataluña de Geofabrik del 2026-12-10, recortada con `osmium` a una caja de unas 4x4 manzanas y solo `highway`. **Desde H2-10 hay datos de OSM en el repositorio**: `assets/maps/eixample/eixample.carsymmap` (265 kB, id `eixample`, versión `1.0.0`, `ODbL-1.0`, atribución "(c) OpenStreetMap contributors", extraído el 2026-12-10), la base de datos derivada, como artefacto separado del código MIT. Su `ATTRIBUTION.md` y el `LICENSES` del paquete dicen qué es, de dónde viene y qué se cambió (recorte, solo `highway`, conversión a OpenDRIVE con carriles y cruces generados); el share-alike afecta a ese fichero, no al código; el extracto crudo (`data/raw/`) sigue fuera de git. Si algún día se redistribuye el juego con este mapa dentro, hay que acompañarlo del texto de la ODbL y de la atribución (sección 1, y `docs/THIRD_PARTY_NOTICES.md`).

## 5. Aplicación (H2-5)

La demanda por hora del día (`docs/TRAFFIC_MODEL.md`, sección «Demanda por hora del día») **no usa ningún dato de esta lista**: la curva incorporada es una estimación genérica inventada, **sin calibrar con la IMD ni con ningún otro dato** (a diferencia de lo que sugería el punto 5 de la sección 3), y sale etiquetada `profile_source: "estimate"` en la API y en el HUD. Un perfil con datos reales (por ejemplo, de una fuente de la sección 2 una vez verificada su licencia) entra por `enable_traffic` con `source` y `attribution` obligatorios; esa atribución es responsabilidad de quien aporta el perfil y no se incluye en el repositorio.

## 6. CARLA (H3: mapas y activos)

Fuentes: <https://github.com/carla-simulator/carla/blob/0.9.15/README.md> (sección "Licenses"), <https://github.com/carla-simulator/carla/blob/0.9.15/Util/ContentVersions.txt>.

- **Licencias publicadas.** El README de CARLA declara que el código específico de CARLA es MIT y que sus activos específicos son CC-BY. Los ficheros `.xodr` oficiales de las ciudades (`Town01`..) son contenido de CARLA (Computer Vision Center, CVC, Universitat Autònoma de Barcelona, UAB).
- **Autorización escrita.** El propietario del proyecto dispone de una autorización escrita del equipo del proyecto CARLA (CVC/UAB) para convertir, portar y redistribuir los mapas y activos propiedad de CARLA, con la condición de mantener el reconocimiento de CARLA; el material de terceros sigue bajo su propia licencia. Una segunda comunicación escrita del mismo equipo (diciembre de 2026) confirma que cubre la copia de Town05 de ScenarioRunner usada aquí, la geometría viaria de Town10HD y Town15 (incluso con fines comerciales, salvo datos cartográficos externos con licencia propia), el uso de enunciados descriptivos de compatibilidad con la API de CARLA sin sugerir que sea un producto oficial, y que no hay inventario de licencias por activo: parte del contenido visual de CARLA viene de terceros (por ejemplo Unreal Marketplace). Una tercera comunicación escrita (diciembre de 2026) amplía el permiso a mallas, texturas, materiales y vehículos propiedad de CARLA, con uso comercial y licencia abierta a elegir, con reconocimiento de CARLA y CVC/UAB; reconoce que no hay inventario histórico de orígenes y que el contenido de terceros identificable conserva su licencia. Decisión del propietario: asumir ese riesgo residual; todo lo extraído entra en `assets/assets-manifest.json` como `pending_verification` y no se distribuye hasta revisarlo. El texto de la autorización no se reproduce ni se guarda en este repositorio.
- **Inventario del contenido (H3-7).** `docs/CARLA_CONTENT_INVENTORY.md` resume (solo cifras) los 43 337 ficheros del tarball de contenido fijado; la lista por fichero (ruta, tamaño, SHA-256, pistas) se queda en local (`data/raw/`). Las «pistas de terceros» (nombres de fabricante en carpetas de vehículos, rutas con nombres de proveedor, tipografías, audio) son heurísticas de ruta para quien revise, no hallazgos legales; la ausencia de pista no prueba autoría de CARLA. El resumen figura en el manifiesto como `carla-content-inventory` (`pending_verification`, no se distribuye).
- **Fuera de alcance (terceros).** Las marcas y nombres comerciales de los vehículos y el contenido de Unreal Engine son de terceros y **no se redistribuyen**: el catálogo de vehículos usa nombres genéricos y conserva el id de blueprint de CARLA solo como procedencia.
- **Catálogo de vehículos (H3-5).** `assets/vehicles/carla-vehicles.json` contiene solo datos (medidas, masa, clase) con nombres genéricos; no lleva mallas, texturas ni logotipos, y los nombres de marca y modelo no se redistribuyen: únicamente el id de blueprint de CARLA queda como procedencia. Entra en el binario. Medidas del repositorio de CARLA (MIT), reconocimiento "CARLA Simulator, CVC/UAB, <https://carla.org>"; detalles, fuentes y estimaciones en `docs/VEHICLE_CATALOGUE.md`.
- **Señales y objetos (H3-8).** Del `.xodr` de `Town05` se extraen señales, referencias, controladores y objetos de calzada a `map.objects.json` solo como datos neutros: posiciones, tipos enumerados, tamaños y agrupación, con ids generados. No se copian nombres, textos, GUID ni `userData` (pueden nombrar activos de Unreal o productos de terceros), y el conversor quita además esos datos del `.xodr` del paquete. Siguen siendo datos de CARLA (misma licencia y atribución que el mapa); el formato está en `docs/MAP_FORMAT.md`.
- **Texturas, materiales, mallas y colocaciones (H3-9, etapas 1 y 2; H3-11, etapa 3).** `apps/carla-art` extrae del tarball de contenido, solo para `Town05`, las texturas fuente (PNG incrustados en los paquetes del editor, sin recodificar), los parámetros básicos de sus materiales y la geometría de las mallas estáticas (nivel de detalle 0, UV0, una tabla de ranuras hacia los materiales; y, en el mismo paquete, dónde está colocada cada malla en el mapa: posición, rotación, escala y materiales sobrescritos, en el marco del proyecto) a un paquete de arte aparte, `.carsymart` (`docs/ART_PACKAGE.md`). Es contenido de CARLA con la misma licencia y atribución que el mapa (CC-BY-4.0 declarada; el contenido de terceros conserva la suya y no está verificado): el paquete no se versiona, nace `pending_verification` y `ships_in_distribution: false`, y solo el formato figura en el manifiesto (`carla-art-package-format`). Nunca entran los vehículos, ni lo que la lista de exclusión nombre (marcas y modelos, logotipos, matrículas, carteles); dentro del paquete todo tiene nombre generado, y la correspondencia con las rutas originales se queda en `data/raw/`.
- **Visor de arte en Godot (H3-12).** El menú de Godot ofrece «Arte de Town05 (experimental)» solo si la máquina tiene el paquete `.carsymart` local (variable `CARSYM_ART_PACKAGE`, `--art-package=` o `data/raw/`); lo dibuja sobre la carretera sin colisión alguna y sin que la simulación lo sepa. El reconocimiento «CARLA Simulator, CVC/UAB, https://carla.org» y el aviso de que es contenido pendiente de verificación y solo local están en la pantalla «Créditos» del menú (`apps/godot-project/credits.gd`, una sola fuente; `tests/credits.gd` comprueba que coincide con este documento y con `docs/THIRD_PARTY_NOTICES.md`) y en una línea del registro al cargar el arte; no se dibujan en el HUD, ni en la pantalla de carga ni en el cuerpo del menú. El paquete nunca se copia al proyecto ni a la exportación: `ci/check-assets-manifest.sh` falla si `/data/raw/` deja de estar ignorado, si el preset de exportación deja de excluir `*.carsymart`, si aparece un enlace o un paquete dentro de `apps/godot-project` o si `ci/package-linux.sh` nombra `data/raw`; el filtro de nombres de la distribución (`carla`, `town`) se mantiene. Detalles: `docs/ART_PACKAGE.md`, «Godot loader».
- **Versión fijada.** CARLA 0.9.15, contenido `20231108_c5101a5` (última línea de `Util/ContentVersions.txt`, verificada el 2026-12-11). Cómo se obtiene el `.xodr` y con qué hash: `docs/CARLA_IMPORT.md`.
- **Atribución.** Todo mapa derivado de CARLA debe llevar en su `LICENSES`/`ATTRIBUTION.md` el reconocimiento "CARLA Simulator, CVC/UAB, <https://carla.org>" y la nota de que es una conversión.

## 7. Ciudad 3D desde OpenStreetMap (H3-14, solo investigación)

Detalle en `docs/CITY_VISUALS.md`. OSM2World (MIT, <https://github.com/tordanik/OSM2World>, `LICENSE.txt` comprobado) es una herramienta offline que no se redistribuye. Un glb generado con datos de OpenStreetMap es una obra producida/base derivada bajo **ODbL 1.0**: el crédito «© OpenStreetMap contributors» va solo en la pantalla de créditos y en los logs, nunca en el HUD. El preset `cc0` usa únicamente texturas de ambientCG (CC0 1.0, <https://docs.ambientcg.com/license/>), con URL y SHA-256 en `assets/city-visuals/cc0-textures.json`. El preset `local-carla` usa cuatro texturas de CARLA solo en local: restringido, nunca se distribuye y el comprobador de exportación falla si algo `*local-carla*` sale de `data/raw/`.
