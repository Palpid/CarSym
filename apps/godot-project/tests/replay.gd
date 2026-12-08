extends SceneTree
## Feeds the interface equivalence test (G03) from inside Godot.
##
##   ... --script res://tests/replay.gd -- requests <files root> <requests> <out>
##     answers every JSON request line, one reply line each.
##   ... --script res://tests/replay.gd -- frames <frame count> <world> <out>
##     drives the world described in the file `world` at full throttle through
##     the render-loop path and writes the final authoritative snapshot.

const DT := 1.0 / 60.0


func _initialize() -> void:
	quit(0 if _run(OS.get_cmdline_user_args()) else 1)


func _run(args: PackedStringArray) -> bool:
	var bridge := SimBridge.new()
	if args.size() == 4 and args[0] == "requests":
		if not bridge.allow_files(args[1]):
			return false
		var replies := PackedStringArray()
		for line in FileAccess.get_file_as_string(args[2]).split("\n", false):
			replies.append(bridge.request(line))
		return _write(args[3], "\n".join(replies))
	if args.size() == 4 and args[0] == "frames":
		if not bridge.start(FileAccess.get_file_as_string(args[2])).ok:
			return false
		for i in args[1].to_int():
			if not bridge.frame(DT, 1.0, 0.0, 0.0, 1).ok:
				return false
		return _write(args[3], bridge.snapshot_json())
	push_error("unknown arguments: %s" % [args])
	return false


func _write(path: String, text: String) -> bool:
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		push_error("cannot write " + path)
		return false
	file.store_string(text)
	return true
