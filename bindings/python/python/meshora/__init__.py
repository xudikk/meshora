"""Meshora: a 3D modeling engine for AI agents.

    import meshora
    out = meshora.build('oak = wood(#b98a58)\\ntop = box(1.2, 0.04, 0.7).mat(oak)\\nexport top')
    open("table.glb", "wb").write(out.glb)

The command line tool is installed too: `meshora build model.meshora -o model.glb`.
"""
import json as _json
import sys as _sys
from dataclasses import dataclass as _dataclass
from typing import Optional as _Optional

from . import _meshora

__all__ = ["build", "save", "reference", "cheatsheet", "Result"]
__version__ = "0.3.0"


@_dataclass
class Result:
    ok: bool
    report: str
    info: dict
    glb: bytes
    png: _Optional[bytes]


def build(script: str, preview: bool = False, view: str = "iso") -> Result:
    """Build a script. `preview=True` also renders a PNG (view: iso, front, side, back, top, grid)."""
    d = _meshora.build(script, preview, view)
    return Result(d["ok"], d["report"], _json.loads(d["info"]), d["glb"], d["png"])


def save(script: str, path: str) -> Result:
    """Build a script and write the .glb file. Raises ValueError with the error line on failure."""
    r = build(script)
    if not r.ok:
        raise ValueError(r.report.strip())
    with open(path, "wb") as f:
        f.write(r.glb)
    return r


def reference() -> str:
    """Full language reference (Markdown)."""
    return _meshora.reference()


def cheatsheet() -> str:
    """One-screen summary of the language, handy inside prompts."""
    return _meshora.cheatsheet()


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
