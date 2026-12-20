#!/usr/bin/env python3
"""Download Meshora's photo texture library: CC0 PBR sets from ambientCG (ambientcg.com).

Usage: python tools/fetch_textures.py [out_dir]   (default: ./textures)

Every set ends up as <out>/<name>/{color,normal,rough,ao}.jpg at 1024 px plus a
manifest.json, and CREDITS.md lists where each set came from. Meshora picks the
sets up automatically (see the "photo textures" part of the reference).
All ambientCG assets are CC0 1.0: free for any use, no attribution required;
we credit them anyway.
"""
import io, json, os, sys, urllib.parse, urllib.request, zipfile

# name -> (search words, preferred asset ids, metres covered by one tile, metal)
SETS = {
    "leather": ("leather", ["Leather037", "Leather034", "Leather026", "Leather011"], 0.5, 0.0),
    "fabric":  ("fabric", ["Fabric030", "Fabric026", "Fabric045", "Fabric004"], 0.5, 0.0),
    "wood":    ("wood", ["Wood049", "Wood066", "Wood051", "Wood067"], 1.0, 0.0),
    "planks":  ("wood floor", ["WoodFloor041", "WoodFloor051", "WoodFloor043"], 2.0, 0.0),
    "metal":   ("brushed metal", ["Metal032", "Metal049A", "Metal012", "Metal009"], 0.5, 1.0),
    "painted": ("painted metal", ["PaintedMetal004", "PaintedMetal006", "PaintedMetal009"], 1.0, 0.0),
    "concrete": ("concrete", ["Concrete034", "Concrete031", "Concrete042A"], 2.0, 0.0),
    "marble":  ("marble", ["Marble006", "Marble012", "Marble016"], 1.0, 0.0),
    "brick":   ("bricks", ["Bricks059", "Bricks076A", "Bricks085"], 2.0, 0.0),
    "tiles":   ("tiles", ["Tiles074", "Tiles101", "Tiles093"], 1.0, 0.0),
    "plastic": ("plastic", ["Plastic010", "Plastic006", "Plastic008"], 0.5, 0.0),
    "rubber":  ("rubber", ["Rubber004", "Rubber001"], 0.5, 0.0),
}
UA = {"User-Agent": "meshora-texture-fetch/1.0"}


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120) as r:
        return r.read()


def search(words):
    url = "https://ambientcg.com/api/v2/full_json?type=Material&sort=Popular&limit=10&q=" + urllib.parse.quote(words)
    try:
        data = json.loads(get(url))
    except Exception as e:
        print("  search failed:", e)
        return []
    return [a.get("assetId") for a in data.get("foundAssets", []) if a.get("assetId")]


def pick(names, key):
    for n in names:
        lo = n.lower()
        if lo.endswith(key) and not lo.endswith("normaldx.jpg"):
            return n
    return None


def try_asset(aid, folder):
    try:
        blob = get(f"https://ambientcg.com/get?file={aid}_1K-JPG.zip")
        z = zipfile.ZipFile(io.BytesIO(blob))
    except Exception as e:
        print(f"  {aid}: {e}")
        return False
    names = z.namelist()
    want = {"color": pick(names, "_color.jpg"), "normal": pick(names, "_normalgl.jpg"),
            "rough": pick(names, "_roughness.jpg"), "ao": pick(names, "_ambientocclusion.jpg")}
    if not want["color"] or not want["normal"]:
        print(f"  {aid}: no colour or normal map")
        return False
    os.makedirs(folder, exist_ok=True)
    for k, n in want.items():
        if n:
            open(os.path.join(folder, k + ".jpg"), "wb").write(z.read(n))
    return True


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "textures"
    os.makedirs(out, exist_ok=True)
    manifest, credits = {}, ["# Photo textures", "",
        "All sets come from [ambientCG](https://ambientcg.com) and are licensed CC0 1.0 (public domain).", ""]
    for name, (words, ids, size, metal) in SETS.items():
        print(name)
        folder = os.path.join(out, name)
        chosen = None
        for aid in ids + [a for a in search(words) if a not in ids]:
            if try_asset(aid, folder):
                chosen = aid
                break
        if not chosen:
            print("  skipped")
            continue
        manifest[name] = {"source": f"https://ambientcg.com/view?id={chosen}", "size": size, "metal": metal}
        credits.append(f"- `{name}`: [{chosen}](https://ambientcg.com/view?id={chosen}) by ambientCG, CC0")
    json.dump(manifest, open(os.path.join(out, "manifest.json"), "w"), indent=1)
    open(os.path.join(out, "CREDITS.md"), "w").write("\n".join(credits) + "\n")
    print(f"{len(manifest)} sets in {out}")


if __name__ == "__main__":
    main()
