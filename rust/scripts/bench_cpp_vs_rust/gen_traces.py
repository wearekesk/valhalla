import json, math, sys
# usage: gen_traces.py ROUTE_RESPONSE.json OUT.jsonl LABEL SPACING_M MAX_POINTS
resp, out, label, spacing, maxp = sys.argv[1], sys.argv[2], sys.argv[3], float(sys.argv[4]), int(sys.argv[5])

def decode(s, prec=1e6):
    pts, i, lat, lon = [], 0, 0, 0
    while i < len(s):
        for which in (0, 1):
            shift = res = 0
            while True:
                b = ord(s[i]) - 63
                i += 1
                res |= (b & 0x1F) << shift
                shift += 5
                if b < 0x20:
                    break
            d = ~(res >> 1) if res & 1 else res >> 1
            if which == 0:
                lat += d
            else:
                lon += d
        pts.append((lat / prec, lon / prec))
    return pts

def dist(a, b):
    r = 6371000.0
    dl = math.radians(b[0] - a[0]); dn = math.radians(b[1] - a[1])
    x = math.sin(dl / 2) ** 2 + math.cos(math.radians(a[0])) * math.cos(math.radians(b[0])) * math.sin(dn / 2) ** 2
    return 2 * r * math.asin(math.sqrt(x))

shape = []
for leg in json.load(open(resp))["trip"]["legs"]:
    shape += decode(leg["shape"])
pts, acc = [shape[0]], 0.0
for a, b in zip(shape, shape[1:]):
    acc += dist(a, b)
    if acc >= spacing:
        pts.append(b)
        acc = 0.0
pts = pts[:maxp]
locs = [{"lat": round(p[0], 6), "lon": round(p[1], 6)} for p in pts]
with open(out, "a") as f:
    body = {"shape": locs, "costing": "auto", "shape_match": "map_snap"}
    f.write(json.dumps({"name": f"trace_route {label} {len(locs)} pts", "action": "trace_route", "request": body}) + "\n")
    f.write(json.dumps({"name": f"trace_attributes {label} {len(locs)} pts", "action": "trace_attributes", "request": body}) + "\n")
print(len(locs), "points")
