import json, sys
out = sys.argv[1]
def L(lat, lon): return {"lat": lat, "lon": lon}
def w(name, reqs):
    with open(f"{out}/{name}.jsonl", "w") as f:
        for n, a, r in reqs:
            f.write(json.dumps({"name": n, "action": a, "request": r}) + "\n")
DT = {"type": 1, "value": "2026-06-01T08:00"}
# Liechtenstein
va, sc, ba, ru, tr = L(47.141, 9.521), L(47.165, 9.510), L(47.0665, 9.5029), L(47.2376, 9.5275), L(47.105, 9.555)
li25 = [L(round(47.055 + 0.0078 * i, 5), round(9.495 + 0.008 * ((i * 3) % 5), 5)) for i in range(25)]
li = [
    ("auto short Vaduz-Schaan 3km", "route", {"locations": [va, sc], "costing": "auto"}),
    ("auto medium Balzers-Ruggell 25km", "route", {"locations": [ba, ru], "costing": "auto"}),
    ("bicycle Balzers-Ruggell", "route", {"locations": [ba, ru], "costing": "bicycle"}),
    ("pedestrian Vaduz-Schaan", "route", {"locations": [va, sc], "costing": "pedestrian"}),
    ("truck Balzers-Ruggell", "route", {"locations": [ba, ru], "costing": "truck"}),
    ("auto depart_at Balzers-Ruggell", "route", {"locations": [ba, ru], "costing": "auto", "date_time": DT}),
    ("matrix auto 5x5", "sources_to_targets", {"sources": [ba, va, sc, ru, tr], "targets": [ba, va, sc, ru, tr], "costing": "auto"}),
    ("matrix auto 25x25", "sources_to_targets", {"sources": li25, "targets": li25, "costing": "auto"}),
    ("isochrone auto 10/20 min", "isochrone", {"locations": [va], "costing": "auto", "contours": [{"time": 10}, {"time": 20}], "polygons": True}),
    ("isochrone pedestrian 15 min", "isochrone", {"locations": [va], "costing": "pedestrian", "contours": [{"time": 15}]}),
    ("locate 5 points auto", "locate", {"locations": [ba, va, sc, ru, tr], "costing": "auto"}),
]
w("li", li)
# Netherlands
ams, utr, rot, ein, gro, maa, hlm, hag = L(52.3731, 4.8922), L(52.0907, 5.1214), L(51.9225, 4.4792), L(51.4416, 5.4697), L(53.2194, 6.5665), L(50.8514, 5.6910), L(52.3809, 4.6368), L(52.0705, 4.3007)
ams2 = L(52.3600, 4.9400)
cities = [ams, utr, rot, ein, gro, maa, hlm, hag, L(52.1601, 4.4970), L(51.8126, 4.6901), L(52.1561, 5.3878), L(52.2215, 5.1764),
          L(52.5168, 4.6618), L(51.5719, 4.7683), L(51.6978, 5.3037), L(51.8426, 5.8546), L(51.9851, 5.8987), L(52.2215, 6.8937),
          L(52.5168, 6.0830), L(53.2012, 5.7999), L(52.6324, 4.7534), L(52.0116, 4.3571), L(51.4988, 3.6100), L(52.3508, 5.2647), L(52.2112, 5.9699)]
nl = [
    ("auto short Amsterdam centre-east 5km", "route", {"locations": [ams, ams2], "costing": "auto"}),
    ("auto medium Amsterdam-Utrecht 45km", "route", {"locations": [ams, utr], "costing": "auto"}),
    ("auto medium Amsterdam-Eindhoven 125km", "route", {"locations": [ams, ein], "costing": "auto"}),
    ("auto long Groningen-Maastricht 300km", "route", {"locations": [gro, maa], "costing": "auto"}),
    ("bicycle Amsterdam-Utrecht", "route", {"locations": [ams, utr], "costing": "bicycle"}),
    ("pedestrian Amsterdam-Haarlem 20km", "route", {"locations": [ams, hlm], "costing": "pedestrian"}),
    ("truck Amsterdam-Eindhoven", "route", {"locations": [ams, ein], "costing": "truck"}),
    ("auto depart_at Amsterdam-Eindhoven", "route", {"locations": [ams, ein], "costing": "auto", "date_time": DT}),
    ("auto depart_at Groningen-Maastricht", "route", {"locations": [gro, maa], "costing": "auto", "date_time": DT}),
    ("matrix auto 5x5 Randstad", "sources_to_targets", {"sources": cities[:5], "targets": cities[:5], "costing": "auto"}),
    ("matrix auto 25x25 NL", "sources_to_targets", {"sources": cities, "targets": cities, "costing": "auto"}),
    ("isochrone auto 15/30 min Utrecht", "isochrone", {"locations": [utr], "costing": "auto", "contours": [{"time": 15}, {"time": 30}], "polygons": True}),
    ("isochrone pedestrian 15 min Utrecht", "isochrone", {"locations": [utr], "costing": "pedestrian", "contours": [{"time": 15}]}),
    ("locate 5 points auto", "locate", {"locations": cities[:5], "costing": "auto"}),
]
w("nl", nl)
