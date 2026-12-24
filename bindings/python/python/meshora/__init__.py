"""Meshora: a 3D modeling engine for AI agents.

    import meshora
    out = meshora.build('oak = wood(#b98a58)\\ntop = box(1.2, 0.04, 0.7).mat(oak)\\nexport top')
    open("table.glb", "wb").write(out.glb)

The command line tool is installed too: `meshora build model.meshora -o model.glb`.
"""
import json as _json
import sys as _sys
from dataclasses import dataclass as _dataclass, field as _field
from typing import Optional as _Optional

from . import _meshora

__all__ = ["build", "save", "reference", "cheatsheet", "library", "Result"]
__version__ = "0.10.0"


@_dataclass
class Result:
    ok: bool
    report: str
    info: dict
    glb: bytes
    png: _Optional[bytes]
    #: lighter copies by name: "mid" and "far" with a phone profile, "lod1"... with `lods`
    lods: dict = _field(default_factory=dict)


def build(script: str, preview: bool = False, view: str = "iso", profile: _Optional[str] = None,
          ktx2: _Optional[bool] = None, lods: _Optional[int] = None, pose: _Optional[str] = None) -> Result:
    """Build a script. `preview=True` also renders a PNG (view: iso, front, side, back, top, grid).

    profile: full (default), web (three.js), phone (near, mid and far copies, few draw calls)
    or phone-web. ktx2: textures that stay compressed in graphics memory. lods: 0 to 3 copies.
    pose: show moving parts in this pose in the preview, e.g. "open" or "open:0.5,spin:0.1".
    """
    d = _meshora.build(script, preview, view, profile, ktx2, lods, pose)
    info = _json.loads(d["info"])
    copies = {i["name"]: b for i, b in zip(info.get("lods", []), d["lods"])}
    return Result(d["ok"], d["report"], info, d["glb"], d["png"], copies)


def save(script: str, path: str, **options) -> Result:
    """Build a script and write the .glb file, with lighter copies next to it (name.mid.glb,
    name.far.glb) when `profile="phone"`. Raises ValueError with the error line on failure."""
    r = build(script, **options)
    if not r.ok:
        raise ValueError(r.report.strip())
    with open(path, "wb") as f:
        f.write(r.glb)
    stem = path[:-4] if path.endswith(".glb") else path
    for name, data in r.lods.items():
        with open(f"{stem}.{name}.glb", "wb") as f:
            f.write(data)
    return r


def reference() -> str:
    """Full language reference (Markdown)."""
    return _meshora.reference()


def cheatsheet() -> str:
    """One-screen summary of the language, handy inside prompts."""
    return _meshora.cheatsheet()


def library(name: _Optional[str] = None) -> _Optional[str]:
    """Ready models: without a name the list, with a name that script (None when there is none)."""
    return _meshora.library(name)


_RAW = "https://raw.githubusercontent.com/xudikk/meshora/main/textures/"


def download_textures(folder: _Optional[str] = None) -> str:
    """Download the CC0 photo texture library (about 35 MB) to ~/.meshora/textures,
    where Meshora finds it on its own. Returns the folder."""
    import os
    import urllib.request

    folder = folder or os.path.join(os.path.expanduser("~"), ".meshora", "textures")
    os.makedirs(folder, exist_ok=True)

    def get(rel: str) -> bytes:
        with urllib.request.urlopen(_RAW + rel, timeout=120) as r:
            return r.read()

    manifest = get("manifest.json")
    for name in _json.loads(manifest):
        os.makedirs(os.path.join(folder, name), exist_ok=True)
        for f in ("color.jpg", "normal.jpg", "rough.jpg", "ao.jpg"):
            try:
                data = get(f"{name}/{f}")
            except Exception:
                if f in ("color.jpg", "normal.jpg"):
                    raise
                continue
            with open(os.path.join(folder, name, f), "wb") as out:
                out.write(data)
    with open(os.path.join(folder, "manifest.json"), "wb") as out:
        out.write(manifest)
    return folder


def _cli() -> None:
    args = _sys.argv[1:]
    if args[:2] == ["textures", "download"]:
        print("photo textures in " + download_textures(args[2] if len(args) > 2 else None))
        return
    _meshora.run_cli(args)
