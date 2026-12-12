# Mapa Town05 (CARLA): licencia y atribución

`town05.carsymmap` (id `town05`, versión `1.1.0`) es un paquete de mapa generado por `carla2carsymmap` (`docs/CARLA_IMPORT.md`) a partir del fichero OpenDRIVE oficial de `Town05` de CARLA: 323 carreteras, 21 cruces, 486 carriles de conducción (23,9 km de carril), 59 señales, 211 referencias a señales, 53 controladores y 138 objetos de calzada, 2,0 MB. Es una **conversión** de contenido de CARLA y un artefacto aparte del código de CarSym: lo que se dice aquí vale solo para este mapa.

## Atribución

CARLA Simulator, Computer Vision Center (CVC), Universitat Autònoma de Barcelona (UAB), <https://carla.org>.

## Licencia

Declarada en el paquete: `MIT AND CC-BY-4.0`. CARLA publica su código específico como MIT y sus activos específicos como CC-BY (<https://creativecommons.org/licenses/by/4.0/>). Además, el propietario del proyecto dispone de una autorización escrita del equipo de CARLA (CVC/UAB) para convertir y redistribuir sus mapas, con la condición de mantener el reconocimiento de CARLA; el material de terceros sigue bajo su propia licencia (`docs/DATA_LICENSES.md`, sección 6). Las marcas de vehículos y el contenido de Unreal Engine no se redistribuyen y este mapa no contiene ninguno.

## Origen

| Campo | Valor |
|---|---|
| Fuente | `carla-simulator/scenario_runner`, commit `68842007976396e862268563ef4bfefaa229dab9`, `srunner/scenic/assets/Town05.xodr` |
| Tamaño y SHA-256 de la entrada | 4 651 162 bytes, `7edc53b0be840e177598da7a4ed9571146d7b2595ce280d154c90f92e8a48851` |
| Cabecera de la entrada | OpenDRIVE 1.4, RoadRunner 2019.2.12, 2020-07-29 |
| Versión de CARLA | **No verificada** idéntica a la 0.9.15 fijada para H3 (`docs/CARLA_IMPORT.md`, «Version caveat») |
| Id y versión del paquete | `town05`, `1.1.0` |
| Entrada cruda | `data/raw/carla/Town05.xodr`, **no se versiona** (`ci/fetch-carla-map.sh`) |

## Cambios respecto al original

1. Se quitan los espacios entre elementos, los comentarios y las instrucciones de proceso, y los números de los atributos se redondean a 10 cifras significativas (`carla2carsymmap`). Comprobado por tests: mismas carreteras, cruces, carriles y enlaces; longitud total de carril igual a menos de 1 cm; extensión de la calzada igual a menos de 1 mm. Se quitan además los datos de autoría que ningún lector del proyecto usa y que pueden nombrar activos de juego o productos de terceros: todos los elementos `userData`, y `name` y `text` de señales, objetos y controladores. La entrada de 4,65 MB queda en 1,89 MB.
2. Se añaden 16 puntos de aparición (`spawn-1`..`spawn-16`), elegidos por el conversor sobre carriles de conducción de carreteras normales (no dentro de cruces) de al menos 40 m.
3. Las señales, referencias a señales, controladores y objetos se leen del original y se guardan como datos neutros en la entrada opcional `map.objects.json` del paquete (108 KB): posición (`s`, `t`, altura, rumbo), tipo enumerado, tamaño y agrupación de semáforos; sin nombres, textos, GUID ni `userData`, con ids generados (`docs/MAP_FORMAT.md`). En el tráfico, los carriles de acceso que gobierna un controlador usan su fase y sus cabezas se etiquetan `map`; el resto sigue siendo sintético (`docs/CARLA_IMPORT.md`).
4. Sin barreras ni obstáculos.

## Alcance

- El `.carsymmap` se versiona como obra de CARLA convertida; la entrada cruda no.
- El mapa no se incluye en el binario del juego ni en el paquete de distribución (`ci/package-linux.sh` solo empaqueta `carsym-circuit`).
- Se regenera con `ci/make-town05.sh`; la salida es idéntica byte a byte.
- El propietario aún no ha visto este mapa en Godot.
