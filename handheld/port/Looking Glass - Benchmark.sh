#!/bin/bash
# Benchmark: loads the first level, draws 200 frames without input and quits,
# once per experiment in BENCH_VARIANTS (see Looking Glass.sh), a few minutes.
# Writes ports/lookingglass/log-bench.txt with the timing reports at the end.
# Do not press anything.
export BENCHMARK=1
here=$(dirname "$(readlink -f "$0")")
for dir in "$here" /mnt/mmc/ROMS/Ports /mnt/sdcard/ROMS/Ports /roms/ports; do
  [ -f "$dir/Looking Glass.sh" ] && exec bash "$dir/Looking Glass.sh"
done
echo "Looking Glass.sh not found next to this launcher"
