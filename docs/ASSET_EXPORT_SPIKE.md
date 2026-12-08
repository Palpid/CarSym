# H0-9: exportación de recursos de CARLA 1.0 sin Unreal Editor

Fecha: 2026-12-08. Autorizado por el propietario. Todo el material está fuera del repositorio, en `/desarrollo/carla-package/`.

## Resultado: PASS con límites

- Se exportó `SM_ConstructionCone` a `.glb` (364 vértices, 530 triángulos, 0,48 x 0,71 x 0,48 m, 3 texturas 2048x2048) y Godot 4.7.2 lo carga en modo headless.
- Se extrajo `Town01.xodr` (973.108 bytes). `simctl map validate` lo acepta: 122 carreteras, 12 cruces, 124 carriles de conducción. El paquete contiene además los `.xodr` de otras ciudades.

## Herramientas

- Paquete oficial `CARLA_1.0.tar.gz` (14,1 GB). Contenedores IoStore v8, Oodle, sin cifrado.
- CUE4Parse `431b529168d05c04a6738ce3afc3de303dde5179` (Apache-2.0), con `CUE4PARSE_SKIP_NATIVE=true`.
- Descompresor `OodleSharp` 0.0.1 (C#, MIT según su paquete NuGet). No se descargó ningún binario nativo de Oodle.
- Código de la prueba: `/desarrollo/carla-package/spike/ExportTool/`.

## Límites

- Las propiedades necesitan un fichero `.usmap`. El paquete no lo trae; se usó el de pruebas de UE 5.8 incluido en CUE4Parse, no uno del fork de CARLA. Puede fallar con clases propias de CARLA.
- La geometría es la malla de reserva (LOD0) de un recurso Nanite. La exportación Nanite falla.
- El material es una aproximación PBR. No se exportó colisión. Falta verificación visual.
- El `.glb` conserva 8 canales UV y colores de vértice que conviene podar.
- La geometría de `Town01` no se ha comparado todavía contra CARLA.

## Licencia

- Código de CARLA: MIT. Recursos propios de CARLA: CC BY (exige atribución e indicar cambios).
- La procedencia de cada recurso no está verificada. Los vehículos de marcas reales tienen además derechos de marca.
- Nada extraído se incorpora al repositorio ni a distribuciones hasta verificar su procedencia.
