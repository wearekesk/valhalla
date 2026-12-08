#!/bin/bash
# usage: serve_bench.sh REGION ROUNDS LAT_ITERS TPUT_SECS
set -u
# H2H_DIR holds data/*.pbf, cfg/<cpp|rs>-<region>.json, req/<region>.jsonl, tiles/ and bin/perf_requests
H=${H2H_DIR:?set H2H_DIR}
cd $H
R=$1; ROUNDS=$2; N=$3; SECS=$4
PORT=18801
O=out/serve/$R
mkdir -p $O
python3 -I -c "
import json,sys
for l in open('req/$R.jsonl'):
    d=json.loads(l)
    if '25x25' in d['name'] or d['action']=='isochrone': continue
    print(l.strip())" > req/$R.tput.jsonl

wait_idle() { while pgrep -f "bin/cargo test" >/dev/null || pgrep -x rustc >/dev/null; do sleep 20; done; }

start() { # engine tiles
  docker rm -f h2h-srv >/dev/null 2>&1
  docker run -d --name h2h-srv --cpus 10 -p $PORT:8002 -v $H:/h2h h2h-$1:bench valhalla_service /h2h/cfg/$2-$R.json 8 >/dev/null
  for k in $(seq 1 120); do
    if [ $1 = rs ]; then pat="Listening on"; else pat="Tile extract successfully loaded"; fi
    if docker logs h2h-srv 2>&1 | grep -q "$pat" && curl -s -m 2 localhost:$PORT/status >/dev/null; then
      echo "  bound: $(docker logs h2h-srv 2>&1 | grep "$pat" | tail -1 | cut -c1-120)"; return 0; fi
    sleep 0.5
  done
  echo "server did not come up"; docker logs h2h-srv 2>&1 | tail -5; exit 1
}

for r in $(seq 1 $ROUNDS); do
  for sc in cpp:cpp rs:rs rs:cpp cpp:rs; do
    e=${sc%%:*}; t=${sc##*:}
    wait_idle
    echo "$(date +%T) round $r engine $e tiles $t load: $(sysctl -n vm.loadavg)" | tee -a $O/log.txt
    start $e $t | tee -a $O/log.txt
    mkdir -p $O/body_${e}_on_${t}
    bin/perf_requests httplat 127.0.0.1:$PORT req/$R.jsonl 2 $O/body_${e}_on_${t} > /dev/null
    bin/perf_requests httplat 127.0.0.1:$PORT req/$R.jsonl $N > $O/lat_${e}_on_${t}_$r.txt
    for th in 1 4 8; do
      bin/perf_requests http 127.0.0.1:$PORT req/$R.tput.jsonl $th $SECS | tee -a $O/tput_${e}_on_${t}_$r.txt
    done
    docker stats --no-stream --format '{{.MemUsage}}' h2h-srv | tee -a $O/mem_${e}_on_${t}_$r.txt
    docker rm -f h2h-srv >/dev/null
  done
done
