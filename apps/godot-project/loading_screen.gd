extends Control
## The loading screen of the optional art: opaque, above the 3D view and the HUD,
## so that nothing of the world is seen while it is built piece by piece. It only
## shows what the game tells it and reports a cancel; it owns no logic.

## Set by the Cancel button; the game reads and clears it with `take_cancel`.
var _cancel_requested := false

var _title := Label.new()
var _status := Label.new()
var _bar := ProgressBar.new()
var _message := Label.new()
var _cancel := Button.new()


func _init() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	# Nothing below it gets a click.
	mouse_filter = Control.MOUSE_FILTER_STOP
	visible = false
	var background := ColorRect.new()
	background.color = Color(0.05, 0.07, 0.10, 1.0)
	background.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	background.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(background)
	var center := CenterContainer.new()
	center.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	add_child(center)
	var column := VBoxContainer.new()
	column.custom_minimum_size = Vector2(560.0, 0.0)
	column.add_theme_constant_override("separation", 12)
	center.add_child(column)

	_title.add_theme_font_size_override("font_size", 40)
	_title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	column.add_child(_title)
	_status.add_theme_font_size_override("font_size", 20)
	_status.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	column.add_child(_status)
	_bar.min_value = 0.0
	_bar.max_value = 100.0
	_bar.show_percentage = false
	_bar.custom_minimum_size = Vector2(560.0, 22.0)
	column.add_child(_bar)
	_message.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_message.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_message.modulate = Color(1.0, 0.7, 0.45)
	_message.visible = false
	column.add_child(_message)
	_cancel.text = "Cancelar (Esc)"
	_cancel.pressed.connect(func() -> void: _cancel_requested = true)
	column.add_child(_cancel)


## Shows the screen for `map_title`. Only the name, the bar, the percentage and
## Cancel are on screen; credits and notices go to the log (see `ArtLoader`).
func begin(map_title: String) -> void:
	_title.text = map_title
	_cancel_requested = false
	_message.visible = false
	_cancel.visible = true
	_bar.value = 0.0
	visible = true
	_cancel.grab_focus.call_deferred()


## `fraction` is 0 to 1; the percentage in `status` is the game's own text.
func show_progress(fraction: float, status: String) -> void:
	_bar.value = clampf(fraction, 0.0, 1.0) * 100.0
	_status.text = status


## Replaces the status with a message (a stall, a fallback) and hides Cancel.
func show_message(text: String) -> void:
	_message.text = text
	_message.visible = true
	_cancel.visible = false


func end() -> void:
	visible = false


## True once if Cancel was pressed since the last call.
func take_cancel() -> bool:
	var asked := _cancel_requested
	_cancel_requested = false
	return asked


func status_text() -> String:
	return _status.text


func message_text() -> String:
	return _message.text if _message.visible else ""


func bar_value() -> float:
	return _bar.value


func cancel_button() -> Button:
	return _cancel


func texts() -> String:
	return "\n".join([_title.text, _status.text, message_text()])
