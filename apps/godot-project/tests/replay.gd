extends SceneTree
## Feeds the interface equivalence tests (G03, G08) from inside Godot.
##
##   ... --script res://tests/replay.gd -- requests <files root> <requests> <out>
##     answers every JSON request line, one reply line each.
##   ... --script res://tests/replay.gd -- frames <frame count> <world> <out>
##     drives the world described in the file `world` at full throttle through
##     the render-loop path and writes the final authoritative snapshot.
##   ... --script res://tests/replay.gd -- record <frame count> <world> <out>
##     drives with changing controls and uneven frames, saves the recording as
##     the game does and writes its name and the snapshot.
##   ... --script res://tests/replay.gd -- playback <recording name> <out>
##     watches a saved recording to its end and writes the tick of the first
##     divergence (-1 for none) and the snapshot.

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
	if args.size() == 4 and args[0] == "record":
		return _record(bridge, args[1].to_int(), args[2], args[3])
	if args.size() == 3 and args[0] == "playback":
		return _playback(bridge, args[1], args[2])
	push_error("unknown arguments: %s" % [args])
	return false


func _record(bridge: SimBridge, frames: int, world: String, out: String) -> bool:
	if not bridge.start(FileAccess.get_file_as_string(world)).ok:
		return false
	for i in frames:
		var delta := DT * (2.5 if i % 3 == 0 else 1.0)
		var steer := 0.0 if i < 60 else 0.01 * ((i / 60) % 3 - 1)
		if not bridge.frame(delta, 1.0, 0.0, steer, 1).ok:
			return false
	var saved := bridge.save_recording()
	if not saved.ok:
		push_error(saved.error)
		return false
	return _write(out, JSON.stringify({"name": saved.name, "snapshot": bridge.snapshot_json()}))


func _playback(bridge: SimBridge, recording: String, out: String) -> bool:
	var stage := bridge.replay(recording)
	if not stage.ok:
		push_error(stage.error)
		return false
	# Far more frames than the recordings of the test need.
	for i in 100000:
		var frame := bridge.frame(DT, 0.0, 0.0, 0.0, 1)
		if not frame.ok:
			push_error(frame.error)
			return false
		if frame.replay.finished:
			return _write(out, JSON.stringify(
				{"divergence": frame.replay.divergence, "snapshot": bridge.snapshot_json()}
			))
	return false


func _write(path: String, text: String) -> bool:
	var file := FileAccess.open(path, FileAccess.WRITE)
	if file == null:
		push_error("cannot write " + path)
		return false
	file.store_string(text)
	return true
