#!/bin/bash
# Benchmark with the original buffer updates, for comparison. Writes
# ports/lookingglass/log-bench-old.txt. Do not press anything.
export BENCHMARK=1 BUFFER_REALLOC=0
here=$(dirname "$(readlink -f "$0")")
for dir in "$here" /mnt/mmc/ROMS/Ports /mnt/sdcard/ROMS/Ports /roms/ports; do
  [ -f "$dir/Looking Glass.sh" ] && exec bash "$dir/Looking Glass.sh"
done
echo "Looking Glass.sh not found next to this launcher"
