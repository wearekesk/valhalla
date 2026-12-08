import glob, re, statistics, sys
# usage: build_agg.py out/build REGION
d, R = sys.argv[1], sys.argv[2]

def parse(f):
    s = open(f).read()
    if "Elapsed (wall clock)" in s:  # GNU time -v
        w = s.split("Elapsed (wall clock) time (h:mm:ss or m:ss): ")[1].split("\n")[0]
        parts = [float(x) for x in w.split(":")]
        wall = sum(p * 60 ** (len(parts) - 1 - i) for i, p in enumerate(parts))
        user = float(re.search(r"User time \(seconds\): ([\d.]+)", s).group(1))
        sys_ = float(re.search(r"System time \(seconds\): ([\d.]+)", s).group(1))
        rss = int(re.search(r"Maximum resident set size \(kbytes\): (\d+)", s).group(1)) / 1024
        ok = "exited with non-zero" not in s
    else:  # BSD time -l
        m = re.search(r"([\d.]+) real\s+([\d.]+) user\s+([\d.]+) sys", s)
        wall, user, sys_ = float(m.group(1)), float(m.group(2)), float(m.group(3))
        rss = int(re.search(r"(\d+)\s+maximum resident set size", s).group(1)) / 1024 / 1024
        ok = True
    return wall, user, sys_, rss, ok

def med(v):
    return f"{statistics.median(v):.2f} [{min(v):.2f}–{max(v):.2f}]"

print("| Engine | Step | Runs | Wall s | User s | Sys s | Peak RSS MiB |")
print("|---|---|---|---|---|---|---|")
for e in ["cpp", "rs", "native"]:
    for step in ["tiles", "extract"]:
        rows = [parse(f) for f in sorted(glob.glob(f"{d}/{R}_{e}_*.{step}.time"))]
        bad = [r for r in rows if not r[4]]
        rows = [r for r in rows if r[4]]
        if not rows:
            continue
        print(f"| {e} | {step} | {len(rows)}{' (+%d failed)' % len(bad) if bad else ''} | {med([r[0] for r in rows])} | {med([r[1] for r in rows])} | {med([r[2] for r in rows])} | {statistics.median([r[3] for r in rows]):.0f} [{min(r[3] for r in rows):.0f}–{max(r[3] for r in rows):.0f}] |")
