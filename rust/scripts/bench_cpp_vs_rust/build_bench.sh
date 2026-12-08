#!/bin/bash
# usage: build_bench.sh REGION PBF RUNS
set -u
# H2H_DIR holds data/*.pbf, cfg/<cpp|rs>-<region>.json, req/<region>.jsonl, tiles/ and bin/perf_requests
H=${H2H_DIR:?set H2H_DIR}
cd $H
R=$1; PBF=$2; RUNS=$3
mkdir -p out/build
for i in $(seq 1 $RUNS); do
  for e in cpp rs; do
    while pgrep -f "bin/cargo test" >/dev/null || pgrep -x rustc >/dev/null; do sleep 20; done
    docker run --rm -v $H:/h2h h2h-$e:bench rm -rf /h2h/tiles/$e/$R /h2h/tiles/$e/$R.tar
    echo "$(date +%T) $R $e run $i load: $(sysctl -n vm.loadavg)" | tee -a out/build/log.txt
    docker run --rm -v $H:/h2h h2h-$e:bench /usr/bin/time -v -o /h2h/out/build/${R}_${e}_${i}.tiles.time \
      valhalla_build_tiles -c /h2h/cfg/$e-$R.json /h2h/data/$PBF > out/build/${R}_${e}_${i}.tiles.log 2>&1
    docker run --rm -v $H:/h2h h2h-$e:bench /usr/bin/time -v -o /h2h/out/build/${R}_${e}_${i}.extract.time \
      valhalla_build_extract -c /h2h/cfg/$e-$R.json > out/build/${R}_${e}_${i}.extract.log 2>&1
    grep -E "Elapsed|Maximum resident" out/build/${R}_${e}_${i}.tiles.time | tr '\n' ' ' | tee -a out/build/log.txt; echo | tee -a out/build/log.txt
  done
done
