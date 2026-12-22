#!/usr/bin/env python3
"""Speed, memory and size of the 0.10 comparison: the scripts fresh AI agents wrote for the
same two tasks (task_chair.md, task_gear.md), built with each tool. Best of 3, one process each.

  python3 bench/compare-0.10/run.py --meshora PATH --meshora-npm PATH --sculta PATH --blender PYTHON_WITH_BPY
"""
import json, os, sys, tempfile

D = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(D, "..", "..", "tools"))
from bench import best, run, glb_stats

a = sys.argv[1:]
tools = {k: a[a.index("--" + k) + 1] for k in ["meshora", "meshora-npm", "sculta", "blender"] if "--" + k in a}
tmp = tempfile.mkdtemp()
glb = os.path.join(tmp, "out.glb")


def command(tool, model):
    exe, src = tools[tool], os.path.join(D, model)
    if tool == "sculta":
        return [exe, "eval", "--scene", src + ".sculta", "-o", glb]
    if tool == "blender":
        return [exe, src + ".py", glb]
    return [exe, "build", src + ".meshora", "-o", glb]


res = {}
for tool, exe in tools.items():
    res[tool] = {}
    start = [exe, "-c", "import bpy"] if tool == "blender" else [exe, "--help"]
    dt, rss, _, _ = best(start)
    res[tool]["startup"] = {"ms": round(dt, 1), "mb": round(rss)}
    for model in ["chair_1", "chair_2", "gear_1", "gear_2"]:
        cmd = command(tool, model)
        e = {}
        if tool.startswith("meshora"):
            e["first_ms"] = round(run(cmd, dict(os.environ, MESHORA_NO_CACHE="1"))[0])
        dt, rss, code, _ = best(cmd)
        assert code == 0, (tool, model)
        e.update({"ms": round(dt), "mb": round(rss)}, **glb_stats(glb))
        if tool == "meshora":
            run(cmd + ["--web"])
            e["web_kb"] = round(os.path.getsize(glb) / 1024)
        res[tool][model] = e
        print(tool, model, e, flush=True)
json.dump(res, open(os.path.join(D, "speed.json"), "w"), indent=1)
