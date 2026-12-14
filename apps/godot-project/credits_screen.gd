extends Control
## The credits screen of the menu: the acknowledgements of `credits.gd`, nothing
## else. Esc, the gamepad's Back or "Volver" close it.

const Credits := preload("res://credits.gd")

signal closed

var _back := Button.new()
var _text := Label.new()


func _init() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	visible = false
	var background := ColorRect.new()
	background.color = Color(0.08, 0.10, 0.14)
	background.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	background.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(background)
	var center := CenterContainer.new()
	center.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	add_child(center)
	var column := VBoxContainer.new()
	column.custom_minimum_size = Vector2(680.0, 0.0)
	column.add_theme_constant_override("separation", 14)
	center.add_child(column)
	var title := Label.new()
	title.text = "Créditos"
	title.add_theme_font_size_override("font_size", 40)
	column.add_child(title)
	_text.text = Credits.screen_text()
	_text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_text.custom_minimum_size = Vector2(680.0, 0.0)
	column.add_child(_text)
	_back.text = "Volver (Esc)"
	_back.pressed.connect(close)
	column.add_child(_back)


func open() -> void:
	visible = true
	_back.grab_focus.call_deferred()


func close() -> void:
	if visible:
		visible = false
		closed.emit()


func text() -> String:
	return _text.text


func back_button() -> Button:
	return _back


func _input(event: InputEvent) -> void:
	if visible and InputMap.has_action("menu") and event.is_action_pressed("menu"):
		close()
		get_viewport().set_input_as_handled()
