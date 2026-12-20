@tool
extends EditorPlugin

var importer: EditorSceneFormatImporter

func _enter_tree() -> void:
	if not ProjectSettings.has_setting("meshora/binary_path"):
		ProjectSettings.set_setting("meshora/binary_path", "meshora")
		ProjectSettings.set_initial_value("meshora/binary_path", "meshora")
	importer = preload("importer.gd").new()
	add_scene_format_importer_plugin(importer)

func _exit_tree() -> void:
	remove_scene_format_importer_plugin(importer)
	importer = null
