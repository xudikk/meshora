# Meshora for Godot 4

Drop `.meshora` scripts into your project and they import as 3D scenes, like `.glb` files.
Edit a script and Godot re-imports the model.

1. Install the `meshora` command (`cargo install --git https://github.com/xudikk/meshora`).
2. Copy `addons/meshora` into your project and enable **Meshora** in Project > Project Settings > Plugins.
3. If `meshora` is not on your PATH, set **meshora/binary_path** in Project Settings to its full path.

Tested with Godot 4.3.
