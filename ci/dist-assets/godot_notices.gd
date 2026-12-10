extends SceneTree
## Writes the licence notices of the engine that runs this script to the file
## named after `--`. ci/package-linux.sh runs it with the editor of the same
## version as the shipped export template.


func _initialize() -> void:
	var file := FileAccess.open(OS.get_cmdline_user_args()[0], FileAccess.WRITE)
	if file == null:
		push_error("cannot write the notices")
		quit(1)
		return
	file.store_line("Godot Engine %s (https://godotengine.org)\n" % Engine.get_version_info().string)
	file.store_line(Engine.get_license_text())
	file.store_line("\n==== Components ====\n")
	for component: Dictionary in Engine.get_copyright_info():
		file.store_line(component.name)
		for part: Dictionary in component.parts:
			for holder: String in part.copyright:
				file.store_line("  Copyright " + holder)
			file.store_line("  License: " + part.license)
		file.store_line("")
	file.store_line("==== License texts ====")
	var texts: Dictionary = Engine.get_license_info()
	for id: String in texts:
		file.store_line("\n---- %s ----\n" % id)
		file.store_line(texts[id])
	file.close()
	quit(0)
