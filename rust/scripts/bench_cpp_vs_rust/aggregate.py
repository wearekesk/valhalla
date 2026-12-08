import glob, re, statistics, sys, os
# usage: aggregate.py OUT_DIR(out/serve/<region>)  -> markdown tables
d = sys.argv[1]
scen = ["cpp_on_cpp", "rs_on_rs", "rs_on_cpp", "cpp_on_rs"] + (["native_rs_on_rs"] if glob.glob(f"{d}/lat_native_rs_on_rs_*.txt") else [])
lat = {}  # (scen, name) -> list of (p50, p99)
order = []
for s in scen:
    for f in sorted(glob.glob(f"{d}/lat_{s}_*.txt")):
        for line in open(f).read().splitlines()[1:]:
            m = re.match(r"(.*?)\s+(\d{3})\s+([\d.]+)\s+([\d.]+)\s+([\d.]+)\s+([\d.]+)\s+(\d+)$", line)
            if not m:
                continue
            name = m.group(1).strip()
            if name not in order:
                order.append(name)
            lat.setdefault((s, name), []).append((float(m.group(4)), float(m.group(5)), m.group(2)))

def fmt(v):
    if not v:
        return "-"
    p50 = [x[0] for x in v]
    p99 = [x[1] for x in v]
    st = "" if all(x[2] == "200" for x in v) else f" ({v[0][2]})"
    return f"{statistics.median(p50):.2f} [{min(p50):.2f}–{max(p50):.2f}] / {statistics.median(p99):.2f}{st}"

print("| Request | " + " | ".join(scen) + " | Rust/C++ (own tiles) |")
print("|---|" + "---|" * (len(scen) + 1))
for n in order:
    a = lat.get(("cpp_on_cpp", n)); b = lat.get(("rs_on_rs", n))
    ratio = f"{statistics.median([x[0] for x in b]) / statistics.median([x[0] for x in a]):.2f}" if a and b else "-"
    print(f"| {n} | " + " | ".join(fmt(lat.get((s, n))) for s in scen) + f" | {ratio} |")

print()
print("| Scenario | 1 thread req/s | 4 threads req/s | 8 threads req/s | p50/p99 ms @8 |")
print("|---|---|---|---|---|")
for s in scen:
    res = {}
    for f in sorted(glob.glob(f"{d}/tput_{s}_*.txt")):
        for line in open(f):
            m = re.match(r"threads (\d+): \d+ requests in [\d.]+ s = (\d+) req/s, p50 ([\d.]+) ms, p95 ([\d.]+) ms, p99 ([\d.]+) ms", line)
            if m:
                res.setdefault(int(m.group(1)), []).append((int(m.group(2)), float(m.group(3)), float(m.group(5))))
    def t(k):
        v = res.get(k, [])
        if not v:
            return "-"
        r = [x[0] for x in v]
        return f"{statistics.median(r):.0f} [{min(r)}–{max(r)}]"
    v8 = res.get(8, [])
    tail = f"{statistics.median([x[1] for x in v8]):.1f} / {statistics.median([x[2] for x in v8]):.1f}" if v8 else "-"
    print(f"| {s} | {t(1)} | {t(4)} | {t(8)} | {tail} |")
mem = {}
for s in scen:
    vals = [open(f).read().strip() for f in sorted(glob.glob(f"{d}/mem_{s}_*.txt"))]
    if vals:
        print(f"\nmem {s}: {vals}")
