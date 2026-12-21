#!/usr/bin/env python3
"""Meshora benchmark: start-up, build time, peak memory, file size and triangles on a
fixed set (chair, gear, bolt + nut), with Sculta (npm) alongside when it is installed.

  python3 tools/bench.py [--meshora PATH] [--sculta PATH] [--out bench/latest.json]
                         [--baseline bench/baseline.json]

Writes JSON and a Markdown table (also to $GITHUB_STEP_SUMMARY in CI). Against a baseline
it prints a GitHub warning for every number that got clearly worse (build time 2.5x,
memory 1.5x, triangles or file size 1.15x), so regressions show on each version.
Sculta inputs (bench/sculta/*.sculta) were written by a test agent for the Dec 2026
comparison; Meshora reads none of Sculta's code or documentation.
"""
import json, os, struct, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
B = os.path.join(ROOT, "bench")


def run(cmd, env=None):
    """Run once: (wall ms, peak RSS MB, exit code, stdout)."""
    r, w = os.pipe()
    pid = os.fork()
    if pid == 0:
        os.close(r)
        os.dup2(w, 1)
        nul = os.open(os.devnull, os.O_WRONLY)
        os.dup2(nul, 2)
        os.execvpe(cmd[0], cmd, env or os.environ)
    os.close(w)
    t = time.perf_counter()
    out = b""
    while True:
        c = os.read(r, 65536)
        if not c:
            break
        out += c
    _, st, ru = os.wait4(pid, 0)
    dt = (time.perf_counter() - t) * 1000
    os.close(r)
    rss = ru.ru_maxrss / 1024 if sys.platform != "darwin" else ru.ru_maxrss / 1048576
    return dt, rss, os.waitstatus_to_exitcode(st), out.decode("utf-8", "replace")


def best(cmd, n=3, env=None):
    runs = [run(cmd, env) for _ in range(n)]
    return min(runs, key=lambda x: x[0])


def glb_stats(path):
    d = open(path, "rb").read()
    n = struct.unpack("<I", d[12:16])[0]
    j = json.loads(d[20:20 + n])
    acc = j["accessors"]
    tris = 0
    for m in j["meshes"]:
        for p in m["primitives"]:
            a = acc[p["indices"]] if "indices" in p else acc[p["attributes"]["POSITION"]]
            tris += a["count"] // 3
    # drawn triangles: count each mesh once per node that uses it
    uses = {}
    for nd in j.get("nodes", []):
        if "mesh" in nd:
            uses[nd["mesh"]] = uses.get(nd["mesh"], 0) + 1
    drawn = 0
    for i, m in enumerate(j["meshes"]):
        t = 0
        for p in m["primitives"]:
            a = acc[p["indices"]] if "indices" in p else acc[p["attributes"]["POSITION"]]
            t += a["count"] // 3
        drawn += t * max(1, uses.get(i, 1))
    return {"kb": round(len(d) / 1024, 1), "stored_tris": tris, "tris": drawn, "meshes": len(j["meshes"]), "images": len(j.get("images", []))}


def main():
    a = sys.argv[1:]
    opt = lambda k, d=None: a[a.index(k) + 1] if k in a else d
    meshora = opt("--meshora", os.path.join(ROOT, "target", "release", "meshora"))
    sculta = opt("--sculta")
    out_json = opt("--out", os.path.join(B, "latest.json"))
    baseline = opt("--baseline", os.path.join(B, "baseline.json"))
    tmp = tempfile.mkdtemp()
    res = {"date": time.strftime("%Y-%m-%d"), "tools": {}}

    # Meshora
    m = {}
    dt, rss, _, _ = best([meshora, "--help"], 5)
    m["startup"] = {"ms": round(dt, 1), "mb": round(rss, 1)}
    box = os.path.join(tmp, "box.meshora")
    open(box, "w").write("b = box(1, 1, 1)\nexport b\n")
    dt, rss, _, _ = best([meshora, "build", box, "-o", os.path.join(tmp, "box.glb")], 5)
    m["simple"] = {"ms": round(dt, 1), "mb": round(rss, 1)}
    for name in ["chair", "gear", "bolt_nut"]:
        src = os.path.join(B, name + ".meshora")
        glb = os.path.join(tmp, name + ".glb")
        tmf = os.path.join(tmp, name + ".3mf")
        cold_env = dict(os.environ, MESHORA_NO_CACHE="1")
        cold = run([meshora, "build", src, "-o", glb], cold_env)
        dt, rss, code, out = best([meshora, "build", src, "-o", glb, "--3mf", tmf, "--json"])
        info = json.loads(out) if code == 0 else {}
        chk = info.get("check", {})
        e = {"ms": round(dt, 1), "cold_ms": round(cold[0], 1), "mb": round(rss, 1), "closed": f"{chk.get('closed_parts')}/{chk.get('parts')}"}
        e.update(glb_stats(glb))
        web = os.path.join(tmp, name + ".web.glb")
        run([meshora, "build", src, "-o", web, "--web"])
        e["web_kb"] = round(os.path.getsize(web) / 1024, 1)
        m[name] = e
    res["tools"]["meshora"] = m

    # Sculta (npm package; only the chair and gear have inputs)
    if sculta:
        s = {}
        dt, rss, _, _ = best([sculta, "--help"], 3)
        s["startup"] = {"ms": round(dt, 1), "mb": round(rss, 1)}
        for name in ["chair", "gear"]:
            src = os.path.join(B, "sculta", name + ".sculta")
            glb = os.path.join(tmp, name + ".sculta.glb")
            dt, rss, code, out = best([sculta, "eval", "--scene", src, "-o", glb])
            if code != 0 or not os.path.exists(glb):
                s[name] = {"error": out[-300:]}
                continue
            wt = out.count("WT=ok")
            parts = out.count(" V=")
            e = {"ms": round(dt, 1), "mb": round(rss, 1), "closed": f"{wt}/{parts}"}
            e.update(glb_stats(glb))
            s[name] = e
        res["tools"]["sculta"] = s

    json.dump(res, open(out_json, "w"), indent=1)
    md = table(res)
    print(md)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        open(os.environ["GITHUB_STEP_SUMMARY"], "a").write(md + "\n")
    if baseline and os.path.exists(baseline):
        compare(json.load(open(baseline)), res)


def table(res):
    rows = ["| tool | model | build ms (cold) | peak MB | triangles | GLB KB (web) | closed |", "|---|---|---|---|---|---|---|"]
    for tool, t in res["tools"].items():
        st = t.get("startup", {})
        rows.append(f"| {tool} | start-up (--help) | {st.get('ms')} | {st.get('mb')} | | | |")
        if "simple" in t:
            rows.append(f"| {tool} | one box | {t['simple']['ms']} | {t['simple']['mb']} | | | |")
        for name in ["chair", "gear", "bolt_nut"]:
            e = t.get(name)
            if not e:
                continue
            if "error" in e:
                rows.append(f"| {tool} | {name} | error | | | | |")
                continue
            cold = f" ({e['cold_ms']})" if "cold_ms" in e else ""
            web = f" ({e['web_kb']})" if "web_kb" in e else ""
            rows.append(f"| {tool} | {name} | {e['ms']}{cold} | {e['mb']} | {e['tris']} | {e['kb']}{web} | {e['closed']} |")
    return "\n".join(rows)


def compare(base, cur):
    lim = {"ms": 2.5, "mb": 1.5, "tris": 1.15, "kb": 1.15}
    bm, cm = base["tools"].get("meshora", {}), cur["tools"].get("meshora", {})
    worse = 0
    for name, e in cm.items():
        for k, f in lim.items():
            old, new = bm.get(name, {}).get(k), e.get(k)
            if old and new and new > old * f and new - old > (5 if k == "ms" else 0):
                print(f"::warning title=Benchmark::{name} {k} went from {old} to {new}")
                worse += 1
    print(f"compared with baseline: {worse} numbers clearly worse")


if __name__ == "__main__":
    main()
