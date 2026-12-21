#!/usr/bin/env python3
"""Build the documentation site into site/dist: every example as .glb + preview PNG,
an index for the gallery, the language reference and llms.txt.
Usage: python3 site/build.py [path/to/meshora]"""
import json, os, shutil, subprocess, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bin_ = sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, "target", "release", "meshora")
dist = os.path.join(root, "site", "dist")
shutil.rmtree(dist, ignore_errors=True)
os.makedirs(os.path.join(dist, "models"))

CATEGORY = {
    "gaming_chair": "furniture", "sofa": "furniture", "desk": "furniture", "table": "furniture",
    "bookshelf": "furniture", "bed": "furniture", "floor_lamp": "furniture",
    "sword": "weapons", "axe": "weapons", "shield": "weapons",
    "house": "buildings", "tower": "buildings", "lantern_post": "buildings",
    "crate_barrel": "props", "shop_counter": "store", "pc_case": "store", "fridge": "store", "pc_table": "store", "glass_rack": "store", "shapes": "shapes", "materials": "materials",
    "gear_train": "mechanical",
}
items = []
for folder in ["examples", os.path.join("examples", "library")]:
    for f in sorted(os.listdir(os.path.join(root, folder))):
        if not f.endswith(".meshora"):
            continue
        name = f[:-8]
        src = os.path.join(root, folder, f)
        out = os.path.join(dist, "models", name)
        r = subprocess.run([bin_, "build", src, "-o", out + ".glb", "--preview", out + ".png", "--size", "640x480", "--json"],
                           capture_output=True, text=True)
        if r.returncode != 0:
            sys.exit(f"{f}: {r.stdout}{r.stderr}")
        info = json.loads(r.stdout)
        shutil.copy(src, out + ".meshora.txt")
        items.append({"name": name, "category": CATEGORY.get(name, "other"), "triangles": info["triangles"],
                      "kb": info["kb"], "size": [round(x, 2) for x in info["size_m"]], "materials": info["materials"]})
        print(f"{name}: {info['triangles']} triangles, {info['kb']} KB")
with open(os.path.join(dist, "models", "index.json"), "w") as fh:
    json.dump(items, fh, indent=1)
ref = subprocess.run([bin_, "docs"], capture_output=True, text=True).stdout
open(os.path.join(dist, "reference.md"), "w").write(ref)
shutil.copy(os.path.join(root, "llms.txt"), os.path.join(dist, "llms.txt"))
shutil.copy(os.path.join(root, "llms-full.txt"), os.path.join(dist, "llms-full.txt"))
shutil.copy(os.path.join(root, "site", "index.html"), os.path.join(dist, "index.html"))
open(os.path.join(dist, ".nojekyll"), "w").close()
print(f"site: {len(items)} models -> {dist}")
