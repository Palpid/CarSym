extends RefCounted
## The one place for the acknowledgements: the credits screen of the menu shows
## `screen_text()`, and the art loader logs `CARLA` and `ART_NOTICE`. Nothing of
## this is drawn anywhere else. `tests/credits.gd` checks that the same names and
## links are in docs/THIRD_PARTY_NOTICES.md, so that the screen and the docs agree.

const CARLA := "Arte: CARLA Simulator, CVC/UAB, https://carla.org"
const ART_NOTICE := "Experimental: pendiente de verificación, solo local, no se distribuye."
const CARLA_NAME := "CARLA Simulator, CVC/UAB, https://carla.org"
const OSM := "© OpenStreetMap contributors, ODbL 1.0, https://opendatacommons.org/licenses/odbl/1-0/"
const OSM2WORLD := "OSM2World (MIT, https://github.com/tordanik/OSM2World)"
const AMBIENTCG := "ambientCG (CC0 1.0, https://ambientcg.com)"
const VEHICLE_NOTICE := "Experimental: vehículos de CARLA, solo uso personal local, no se distribuyen; las marcas y los diseños de los fabricantes no están cubiertos por el permiso del proyecto CARLA."
const CITY_NOTICE := "Experimental: edificios de OSM, solo local, no se distribuyen."
const CITY_CARLA := "Estilo CARLA (local): texturas de %s, solo uso personal local." % CARLA_NAME


## The line the city node logs when it loads (never drawn on screen): the data credit, the
## tool, the textures of the preset and the notice.
static func city_log(preset: String) -> String:
	var textures := CITY_CARLA if preset == "local-carla" else "Texturas: %s" % AMBIENTCG
	return " | ".join([OSM, OSM2WORLD, textures, CITY_NOTICE])


static func screen_text() -> String:
	return "\n".join([
		"CARLA",
		"Mapas, catálogo de vehículos y arte derivados de %s (código MIT, activos CC-BY), con la autorización del equipo del proyecto CARLA." % CARLA_NAME,
		"El arte de CARLA (paquete .carsymart) es solo local y está pendiente de verificación: no se distribuye.",
		"Vehículos de CARLA (experimental, solo uso personal local): no se distribuyen. Las marcas y los diseños de los fabricantes no están cubiertos por el permiso del proyecto CARLA.",
		"",
		"OpenStreetMap",
		"Mapa del Eixample: %s." % OSM,
		"Edificios de OSM (experimental, solo local): mallas generadas con %s desde esos datos; el estilo CC0 usa texturas de %s; %s Ninguno se distribuye." % [OSM2WORLD, AMBIENTCG, CITY_CARLA],
		"",
		"Otros avisos de terceros",
		"Godot Engine 4.7 (MIT, https://godotengine.org/license/), godot-rust gdext (MPL-2.0), Rapier (Apache-2.0) y el resto de dependencias: ver docs/THIRD_PARTY_NOTICES.md.",
	])
