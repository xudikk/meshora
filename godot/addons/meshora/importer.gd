@tool
extends EditorSceneFormatImporter
## Runs the meshora command line tool on a .meshora script and imports the
## resulting .glb with Godot's own glTF importer.

func _get_extensions() -> PackedStringArray:
	return PackedStringArray(["meshora"])

func _get_import_flags() -> int:
	return IMPORT_SCENE

func _import_scene(path: String, flags: int, options: Dictionary) -> Object:
	var bin: String = ProjectSettings.get_setting("meshora/binary_path", "meshora")
	var src := ProjectSettings.globalize_path(path)
	var out := OS.get_cache_dir().path_join("meshora_%s.glb" % str(src.hash()))
	var log := []
	var code := OS.execute(bin, PackedStringArray(["build", src, "-o", out]), log, true)
	if code != 0:
		push_error("Meshora: %s failed (exit %d)\n%s" % [path, code, "\n".join(log)])
		return null
	var doc := GLTFDocument.new()
	var state := GLTFState.new()
	# keep textures inside the imported scene instead of extracting files next to the cache
	state.handle_binary_image = GLTFState.HANDLE_BINARY_EMBED_AS_UNCOMPRESSED
	var err := doc.append_from_file(out, state, flags)
	if err != OK:
		push_error("Meshora: could not read the built model for %s (error %d)" % [path, err])
		return null
	var scene := doc.generate_scene(state)
	DirAccess.remove_absolute(out)
	return scene
