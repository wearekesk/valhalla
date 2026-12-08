import json, math, sys, os
# usage: parity.py REQUESTS.jsonl DIR_A DIR_B  (response bodies NN.json from perf_requests httplat)
reqs = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
da, db = sys.argv[2], sys.argv[3]

def diffs(a, b, path, out, tol):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append((path + "/" + k, "missing in " + ("A" if k not in a else "B")))
            else:
                diffs(a[k], b[k], path + "/" + k, out, tol)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append((path, f"len {len(a)} vs {len(b)}"))
        for i, (x, y) in enumerate(zip(a, b)):
            diffs(x, y, f"{path}[{i}]", out, tol)
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        if a != b and (tol == 0 or abs(a - b) > tol * max(1.0, abs(a), abs(b))):
            out.append((path, f"{a} vs {b}"))
    elif a != b:
        sa, sb = str(a), str(b)
        out.append((path, f"{sa[:60]!r} vs {sb[:60]!r}"))

def area(ring):
    # planar shoelace in degrees^2 scaled to km^2 at the ring latitude
    lat0 = math.radians(sum(p[1] for p in ring) / len(ring))
    s = 0.0
    for (x1, y1), (x2, y2) in zip(ring, ring[1:] + ring[:1]):
        s += x1 * y2 - x2 * y1
    return abs(s) / 2 * 111.32 * 111.32 * math.cos(lat0)

def iso_areas(doc):
    res = []
    for f in doc.get("features", []):
        g = f["geometry"]
        if g["type"] == "Polygon":
            res.append(round(area(g["coordinates"][0]), 3))
        elif g["type"] == "MultiPolygon":
            res.append(round(sum(area(p[0]) for p in g["coordinates"]), 3))
        elif g["type"] == "LineString":
            res.append(len(g["coordinates"]))
    return res

def summary(name, action, a, b):
    if action in ("route", "trace_route") and "trip" in a and "trip" in b:
        sa, sb = a["trip"]["summary"], b["trip"]["summary"]
        ma = sum(len(l["maneuvers"]) for l in a["trip"]["legs"])
        mb = sum(len(l["maneuvers"]) for l in b["trip"]["legs"])
        shp = all(x["shape"] == y["shape"] for x, y in zip(a["trip"]["legs"], b["trip"]["legs"]))
        return f"len {sa['length']} vs {sb['length']} km, time {sa['time']} vs {sb['time']} s, maneuvers {ma} vs {mb}, shape {'same' if shp else 'DIFFERENT'}"
    if action == "isochrone":
        return f"contour areas km2 / line points: {iso_areas(a)} vs {iso_areas(b)}"
    if action == "sources_to_targets":
        def flat(d):
            return [(c.get("distance"), c.get("time")) for row in d["sources_to_targets"] for c in row]
        fa, fb = flat(a), flat(b)
        nd = sum(1 for x, y in zip(fa, fb) if x != y)
        return f"{nd}/{len(fa)} cells differ"
    if action == "trace_attributes":
        return f"edges {len(a.get('edges', []))} vs {len(b.get('edges', []))}"
    return ""

for i, r in enumerate(reqs):
    fa, fb = f"{da}/{i:02}.json", f"{db}/{i:02}.json"
    if not (os.path.exists(fa) and os.path.exists(fb)):
        print(f"{r['name']:<42} MISSING")
        continue
    ba, bb = open(fa, "rb").read(), open(fb, "rb").read()
    if ba == bb:
        print(f"{r['name']:<42} IDENTICAL bytes")
        continue
    a, b = json.loads(ba), json.loads(bb)
    if a == b:
        print(f"{r['name']:<42} JSON-EQUAL (key order/format only)")
        continue
    d0 = []
    diffs(a, b, "", d0, 1e-6)
    if not d0:
        print(f"{r['name']:<42} FLOAT-FORMAT only (|rel| <= 1e-6)")
        continue
    print(f"{r['name']:<42} DIFFERENT: {len(d0)} paths; {summary(r['name'], r['action'], a, b)}")
    for p, m in d0[:8]:
        print(f"      {p}: {m}")
