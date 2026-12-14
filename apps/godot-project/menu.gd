extends Control
## The start menu. It only shows what the core lists and reports the choices.

signal drive_requested(map_id: String, vehicle_id: String, spawn_point: String)
signal install_requested(path: String)
signal replay_requested(recording: String)
signal quit_requested
## The selected map changed (or the list was filled): `art` may now be available.
signal map_selected(map_id: String)

## Display names; an id without one is shown as it is.
const MAP_NAMES := {"carsym-circuit": "Circuito CarSym"}
const VEHICLE_NAMES := {"sedan": "Berlina", "compact": "Compacto", "van": "Furgoneta"}
## Header of the hand-picked vehicles; the catalogue rows follow, one header per class.
const BASIC_GROUP := "Vehículos básicos"
## What the optional art package can be shown as: the value and its label.
const ART_QUALITIES := ["off", "low", "full"]
const ART_LABELS := ["Desactivado", "Bajo", "Completo"]
## The same choices for the vehicle art (H3-13), off by default.
const VEHICLE_ART_TITLE := "Arte de vehículos (experimental)"

var map_option := OptionButton.new()
var vehicle_option := OptionButton.new()
var spawn_option := OptionButton.new()
var art_option := OptionButton.new()
var city_option := OptionButton.new()
var vehicle_art_option := OptionButton.new()
var drive_button := Button.new()
var recording_option := OptionButton.new()
var replay_button := Button.new()
var install_button := Button.new()
var credits_button := Button.new()
var quit_button := Button.new()
var file_dialog := FileDialog.new()

var _credits_screen := preload("res://credits_screen.gd").new()
var _status := Label.new()
## Only visible when an art package for the selected map exists.
var _art_box := VBoxContainer.new()
var _art_title := Label.new()
## Only visible when at least one city (OSM buildings) for the selected map exists.
var _city_box := VBoxContainer.new()
## Only visible when a vehicle package exists on this machine.
var _vehicle_art_box := VBoxContainer.new()
## The preset id of every item of `city_option`; the first is "off".
var _city_ids: Array = ["off"]
var _maps: Array = []


## The name shown for a map id (menu and loading screen).
static func map_title(id: String) -> String:
	return MAP_NAMES.get(id, id.capitalize().replace(" ", ""))


func _init() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	var background := ColorRect.new()
	background.color = Color(0.08, 0.10, 0.14)
	background.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	add_child(background)

	var center := CenterContainer.new()
	center.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	add_child(center)
	var column := VBoxContainer.new()
	column.custom_minimum_size = Vector2(560.0, 0.0)
	column.add_theme_constant_override("separation", 10)
	center.add_child(column)

	column.add_child(_label("CarSym", 40))
	column.add_child(_label("Mapa", 18))
	column.add_child(map_option)
	column.add_child(_label("Vehículo (valores provisionales)", 18))
	column.add_child(vehicle_option)
	column.add_child(_label("Punto de salida", 18))
	column.add_child(spawn_option)
	_build_art_row()
	column.add_child(_art_box)
	_build_city_row()
	column.add_child(_city_box)
	_build_vehicle_art_row()
	column.add_child(_vehicle_art_box)
	drive_button.text = "Conducir"
	column.add_child(drive_button)
	column.add_child(_label("Grabaciones", 18))
	column.add_child(recording_option)
	replay_button.text = "Reproducir grabación"
	column.add_child(replay_button)
	install_button.text = "Instalar mapa desde archivo…"
	column.add_child(install_button)
	credits_button.text = "Créditos"
	column.add_child(credits_button)
	quit_button.text = "Salir"
	column.add_child(quit_button)
	var hint := _label("Al conducir, F1 muestra la ayuda y los detalles.", 13)
	hint.modulate = Color(0.7, 0.7, 0.75)
	column.add_child(hint)
	_status.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_status.custom_minimum_size = Vector2(560.0, 60.0)
	column.add_child(_status)

	add_child(_credits_screen)
	file_dialog.access = FileDialog.ACCESS_FILESYSTEM
	file_dialog.file_mode = FileDialog.FILE_MODE_OPEN_FILE
	file_dialog.title = "Instalar un mapa"
	file_dialog.filters = PackedStringArray(["*.carsymmap ; Mapas de CarSym"])
	file_dialog.size = Vector2i(900, 560)
	add_child(file_dialog)

	map_option.item_selected.connect(
		func(_index: int) -> void:
			_show_spawn_points()
			map_selected.emit(map_id())
	)
	drive_button.pressed.connect(_request_drive)
	install_button.pressed.connect(func() -> void: file_dialog.popup_centered())
	credits_button.pressed.connect(func() -> void: _credits_screen.open())
	_credits_screen.closed.connect(func() -> void: take_focus())
	quit_button.pressed.connect(func() -> void: quit_requested.emit())
	replay_button.pressed.connect(
		func() -> void:
			var name := recording_option.get_item_text(recording_option.selected)
			replay_requested.emit(name)
	)
	file_dialog.file_selected.connect(func(path: String) -> void: install_requested.emit(path))


## Fills the lists from `SimBridge.catalog`, keeping the previous choices.
func show_catalog(catalog: Dictionary, select_map: String) -> void:
	var wanted := select_map if select_map else map_id()
	var vehicle := vehicle_id()
	_maps = catalog.maps
	map_option.clear()
	for map: Dictionary in _maps:
		var title: String = MAP_NAMES.get(map.id, map.id)
		if map.included:
			title += " (incluido)"
		if map.error:
			title += " (dañado)"
		map_option.add_item(title)
		var index := map_option.item_count - 1
		map_option.set_item_disabled(index, not map.error.is_empty())
		if map.id == wanted and map.error.is_empty():
			map_option.select(index)
	_show_vehicles(catalog.vehicles, vehicle)
	_show_spawn_points()
	show_status("", false)
	map_selected.emit(map_id())


## The hand-picked vehicles first, then the catalogue rows under a header per
## class (as the core names it). Headers are separators: they cannot be chosen.
## Only the generic name is shown; the id stays in the item metadata.
func _show_vehicles(vehicles: Array, selected_id: String) -> void:
	vehicle_option.clear()
	var chosen := false
	var group := ""
	for vehicle: Dictionary in vehicles:
		var class_name_: String = vehicle["class"]
		var title: String = BASIC_GROUP if class_name_.is_empty() else class_name_.capitalize()
		if title != group:
			group = title
			vehicle_option.add_separator(group)
		var label: String = VEHICLE_NAMES.get(vehicle.id, vehicle.name)
		vehicle_option.add_item(label.capitalize() if vehicle.name else label)
		var index := vehicle_option.item_count - 1
		vehicle_option.set_item_metadata(index, vehicle.id)
		vehicle_option.set_item_tooltip(
			index, "%.2f x %.2f x %.2f m, %d kg" % [
				vehicle.size[0], vehicle.size[1], vehicle.size[2], roundi(vehicle.mass_kg)
			]
		)
		if vehicle.id == selected_id:
			vehicle_option.select(index)
			chosen = true
	if not chosen:
		# The default (the first vehicle) when the previous choice is gone.
		for index in vehicle_option.item_count:
			if not vehicle_option.is_item_separator(index):
				vehicle_option.select(index)
				break


## Shows (or hides, with an empty `path`) the art option of the selected map.
## The credit and the notice are not shown on screen, only logged by the loader.
func show_art(map_name: String, path: String) -> void:
	_art_box.visible = not path.is_empty()
	if path.is_empty():
		art_option.select(0)
		return
	_art_title.text = "Arte de %s (experimental)" % map_name
	art_option.tooltip_text = path


## Shows (or hides, with no presets) the city option of the selected map: only the
## presets that exist on disk are offered, plus "Desactivado". `found` is {preset: path};
## `labels` maps a preset to its text. The choice is kept when it is still there.
func show_city(found: Dictionary, labels: Dictionary) -> void:
	var before := city_preset()
	city_option.clear()
	_city_ids = ["off"]
	city_option.add_item("Desactivado")
	for preset: String in labels:
		if found.has(preset):
			city_option.add_item(labels[preset])
			city_option.set_item_tooltip(city_option.item_count - 1, found[preset])
			_city_ids.append(preset)
	_city_box.visible = _city_ids.size() > 1
	city_option.select(maxi(_city_ids.find(before), 0))


## The chosen preset id, or `off` (also whenever the option is hidden).
func city_preset() -> String:
	if not _city_box.visible:
		return "off"
	return _city_ids[city_option.selected]


func city_visible() -> bool:
	return _city_box.visible


## Shows (or hides, with an empty `path`) the vehicle art option. Nothing about the
## package, its credit or its notice is on screen; those are in the log and the credits screen.
func show_vehicle_art(path: String) -> void:
	_vehicle_art_box.visible = not path.is_empty()
	if path.is_empty():
		vehicle_art_option.select(0)
		return
	vehicle_art_option.tooltip_text = path


## `off`, `low` or `full`; `off` whenever the option is hidden.
func vehicle_art_quality() -> String:
	if not _vehicle_art_box.visible:
		return "off"
	return ART_QUALITIES[vehicle_art_option.selected]


func vehicle_art_visible() -> bool:
	return _vehicle_art_box.visible


## `off`, `low` or `full`; `off` whenever the option is hidden.
func art_quality() -> String:
	if not _art_box.visible:
		return "off"
	return ART_QUALITIES[art_option.selected]


func art_visible() -> bool:
	return _art_box.visible


## The ids of the vehicles that can be chosen, in the order shown.
func vehicle_ids() -> Array:
	var ids := []
	for index in vehicle_option.item_count:
		if not vehicle_option.is_item_separator(index):
			ids.append(vehicle_option.get_item_metadata(index))
	return ids


## Lists the saved recordings, newest first.
func show_recordings(names: PackedStringArray) -> void:
	recording_option.clear()
	for recording: String in names:
		recording_option.add_item(recording)
	replay_button.disabled = names.is_empty()


func show_status(message: String, is_error: bool) -> void:
	_status.text = message
	_status.modulate = Color(1.0, 0.5, 0.45) if is_error else Color(0.7, 0.95, 0.7)


func status() -> String:
	return _status.text


func credits_screen() -> Control:
	return _credits_screen


func take_focus() -> void:
	if is_inside_tree():
		drive_button.grab_focus.call_deferred()


func map_ids() -> Array:
	return _maps.map(func(map: Dictionary) -> String: return map.id)


func map_id() -> String:
	var index := map_option.selected
	return _maps[index].id if index >= 0 and index < _maps.size() else ""


func vehicle_id() -> String:
	var index := vehicle_option.selected
	return vehicle_option.get_item_metadata(index) if index >= 0 else ""


func spawn_point() -> String:
	var index := spawn_option.selected
	return spawn_option.get_item_text(index) if index >= 0 else ""


func _show_spawn_points() -> void:
	spawn_option.clear()
	var index := map_option.selected
	if index >= 0 and index < _maps.size():
		for point: String in _maps[index].spawn_points:
			spawn_option.add_item(point)
	drive_button.disabled = spawn_option.item_count == 0


func _request_drive() -> void:
	drive_requested.emit(map_id(), vehicle_id(), spawn_point())


func _build_art_row() -> void:
	_art_box.visible = false
	_art_box.add_theme_constant_override("separation", 4)
	_art_title.add_theme_font_size_override("font_size", 18)
	_art_box.add_child(_art_title)
	for label: String in ART_LABELS:
		art_option.add_item(label)
	art_option.select(0)
	_art_box.add_child(art_option)


func _build_vehicle_art_row() -> void:
	_vehicle_art_box.visible = false
	_vehicle_art_box.add_theme_constant_override("separation", 4)
	var title := Label.new()
	title.text = VEHICLE_ART_TITLE
	title.add_theme_font_size_override("font_size", 18)
	_vehicle_art_box.add_child(title)
	for label: String in ART_LABELS:
		vehicle_art_option.add_item(label)
	vehicle_art_option.select(0)
	_vehicle_art_box.add_child(vehicle_art_option)


func _build_city_row() -> void:
	_city_box.visible = false
	_city_box.add_theme_constant_override("separation", 4)
	var title := Label.new()
	title.text = "Edificios de OSM (experimental)"
	title.add_theme_font_size_override("font_size", 18)
	_city_box.add_child(title)
	city_option.add_item("Desactivado")
	_city_box.add_child(city_option)


func _label(text: String, size: int) -> Label:
	var label := Label.new()
	label.text = text
	label.add_theme_font_size_override("font_size", size)
	return label
