import json, sys, urllib.request
# usage: edges.py REQUESTS.jsonl PORT  -> edges touched per route (deduplicated /expansion features)
for l in open(sys.argv[1]):
    d = json.loads(l)
    if d["action"] != "route":
        continue
    body = dict(d["request"], action="route", dedupe=True, expansion_properties=["edge_id"])
    req = urllib.request.Request(f"http://127.0.0.1:{sys.argv[2]}/expansion", data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    try:
        doc = json.load(urllib.request.urlopen(req, timeout=120))
        print(f"{d['name']}\t{len(doc['features'])}")
    except Exception as e:
        print(f"{d['name']}\tERR {e}")
