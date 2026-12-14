extends RefCounted
## The one place for the acknowledgements: the credits screen of the menu shows
## `screen_text()`, and the art loader logs `CARLA` and `ART_NOTICE`. Nothing of
## this is drawn anywhere else. `tests/credits.gd` checks that the same names and
## links are in docs/THIRD_PARTY_NOTICES.md, so that the screen and the docs agree.

const CARLA := "Arte: CARLA Simulator, CVC/UAB, https://carla.org"
const ART_NOTICE := "Experimental: pendiente de verificación, solo local, no se distribuye."
const CARLA_NAME := "CARLA Simulator, CVC/UAB, https://carla.org"
const OSM := "© OpenStreetMap contributors, ODbL 1.0, https://opendatacommons.org/licenses/odbl/1-0/"


static func screen_text() -> String:
	return "\n".join([
		"CARLA",
		"Mapas, catálogo de vehículos y arte derivados de %s (código MIT, activos CC-BY), con la autorización del equipo del proyecto CARLA." % CARLA_NAME,
		"El arte de CARLA (paquete .carsymart) es solo local y está pendiente de verificación: no se distribuye.",
		"",
		"OpenStreetMap",
		"Mapa del Eixample: %s." % OSM,
		"",
		"Otros avisos de terceros",
		"Godot Engine 4.7 (MIT, https://godotengine.org/license/), godot-rust gdext (MPL-2.0), Rapier (Apache-2.0) y el resto de dependencias: ver docs/THIRD_PARTY_NOTICES.md.",
	])
