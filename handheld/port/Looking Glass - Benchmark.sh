#!/bin/bash
# Benchmark: loads each scene of BENCH_SCENES (16 places in 13 levels, see
# Looking Glass.sh), draws 200 frames without input and quits; the first
# scene also once per experiment in BENCH_VARIANTS. About 9 minutes.
# Writes ports/lookingglass/log-bench.txt: timing reports, then one summary
# line per scene at the very end. Do not press anything.
export BENCHMARK=1
here=$(dirname "$(readlink -f "$0")")
for dir in "$here" /mnt/mmc/ROMS/Ports /mnt/sdcard/ROMS/Ports /roms/ports; do
  [ -f "$dir/Looking Glass.sh" ] && exec bash "$dir/Looking Glass.sh"
done
echo "Looking Glass.sh not found next to this launcher"
