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
__version__ = "0.2.0"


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


def _cli() -> None:
    _meshora.run_cli(_sys.argv[1:])
