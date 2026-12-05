#!/bin/bash
# Looking Glass (unofficial American McGee's Alice engine) for PortMaster.
# Experimental. Needs the Westonpack runtime and your own .pk3 game files
# in ports/lookingglass/gamedata/base/.

# ---- Settings you can change ----------------------------------------------
# Largest side of world/model textures in pixels. Lower = less memory, blurrier.
# 512 or 256; 0 keeps the original textures.
TEXTURE_MAX=512
# Size of each GPU vertex buffer the renderer keeps per draw call, in vertices.
# Lower = much less memory. 16384 by default, 8192 if memory is still short.
# Too low cuts off big pieces of level geometry (watch "largest world batch"
# in the log: it must stay below this number).
DRAWCALL_VERTICES=16384
# 1 = add temporary compressed swap in RAM (zram) while the game runs, if the
# kernel supports it. It is removed again when the game exits.
USE_ZRAM=1
# ---------------------------------------------------------------------------

# PortMaster preamble
XDG_DATA_HOME=${XDG_DATA_HOME:-$HOME/.local/share}
if [ -d "/opt/system/Tools/PortMaster/" ]; then
  controlfolder="/opt/system/Tools/PortMaster"
elif [ -d "/opt/tools/PortMaster/" ]; then
  controlfolder="/opt/tools/PortMaster"
elif [ -d "$XDG_DATA_HOME/PortMaster/" ]; then
  controlfolder="$XDG_DATA_HOME/PortMaster"
else
  controlfolder="/roms/ports/PortMaster"
fi
source $controlfolder/control.txt
[ -f "${controlfolder}/mod_${CFW_NAME}.txt" ] && source "${controlfolder}/mod_${CFW_NAME}.txt"
get_controls

GAMEDIR=/$directory/ports/lookingglass
DATADIR="$GAMEDIR/gamedata/base"
CONFDIR="$GAMEDIR/conf"
gptk_filename="lookingglass.gptk"

# Everything the port prints goes to log.txt next to the game files.
> "$GAMEDIR/log.txt" && exec > >(tee "$GAMEDIR/log.txt") 2>&1
echo "Device: $DEVICE_NAME ($DEVICE_ARCH), CFW: $CFW_NAME, screen: ${DISPLAY_WIDTH}x${DISPLAY_HEIGHT}"
echo "Settings: TEXTURE_MAX=$TEXTURE_MAX DRAWCALL_VERTICES=$DRAWCALL_VERTICES USE_ZRAM=$USE_ZRAM"
free -m

$ESUDO mkdir -p "$CONFDIR"

if ! ls "$DATADIR"/pak0.pk3 >/dev/null 2>&1; then
  pm_message "Game files missing. Copy your .pk3 files into ports/lookingglass/gamedata/base/"
  sleep 5
  exit 1
fi

# Optional temporary zram swap (compressed RAM). Skipped if unsupported.
zram_on=0
if [ "$USE_ZRAM" = "1" ] && ! grep -q zram /proc/swaps; then
  [ -e /sys/block/zram0 ] || $ESUDO modprobe zram num_devices=1 2>/dev/null
  if [ -e /sys/block/zram0 ] && [ "$(cat /sys/block/zram0/disksize)" = "0" ]; then
    echo lz4 > /sys/block/zram0/comp_algorithm 2>/dev/null
    if echo 512M > /sys/block/zram0/disksize && mkswap /dev/zram0 >/dev/null && swapon /dev/zram0; then
      zram_on=1
    fi
  fi
fi
if [ "$zram_on" = "1" ]; then echo "zram swap: on"; else echo "zram swap: not available"; fi

# Mount the Weston runtime: it provides the X11 window layer the engine expects.
weston_dir=/tmp/weston
$ESUDO mkdir -p "${weston_dir}"
weston_runtime="weston_pkg_0.2"
if [ ! -f "$controlfolder/libs/${weston_runtime}.squashfs" ]; then
  if [ ! -f "$controlfolder/harbourmaster" ]; then
    pm_message "This port requires the latest PortMaster to run, please go to https://portmaster.games/ for more info."
    sleep 5
    exit 1
  fi
  $ESUDO $controlfolder/harbourmaster --quiet --no-check runtime_check "${weston_runtime}.squashfs"
fi
if [[ "$PM_CAN_MOUNT" != "N" ]]; then
  $ESUDO umount "${weston_dir}"
fi
$ESUDO mount "$controlfolder/libs/${weston_runtime}.squashfs" "${weston_dir}"

cd "$GAMEDIR" || exit 1

# Every 2 seconds, write memory use to the log (lines start with "MEM").
# game: VmRSS = all the game's RAM; RssAnon = its own data (heap), RssFile =
# mapped files and code, RssShmem = shared memory (often graphics buffers).
(
  while true; do
    sleep 2
    pid=$(pidof looking-glass 2>/dev/null)
    game="game=?"
    [ -n "$pid" ] && game=$(awk '/^(VmRSS|RssAnon|RssFile|RssShmem):/ {sub(":", "", $1); printf "%s=%dMB ", $1, $2 / 1024}' "/proc/${pid%% *}/status" 2>/dev/null)
    echo "MEM $(date +%T) $(free -m | awk '/Mem:/ {printf "used=%s avail=%s", $3, $7} /Swap:/ {printf " swap_used=%s", $3}') $game"
  done
) &
mem_logger=$!

# Gamepad -> keyboard/mouse, so the game sees the controls it uses on PC.
$GPTOKEYB2 "looking-glass" -c "$GAMEDIR/$gptk_filename" &

# headless + crusty_x11egl = an X11 window with OpenGL ES through EGL.
$ESUDO env CRUSTY_BLOCK_INPUT=1 \
$weston_dir/westonwrap.sh headless noop kiosk crusty_x11egl \
LOOKING_GLASS_SETTINGS_DIR="$CONFDIR" LOOKING_GLASS_TEXTURE_MAX="$TEXTURE_MAX" \
LOOKING_GLASS_DRAWCALL_VERTICES="$DRAWCALL_VERTICES" \
"$GAMEDIR/looking-glass" --data "$DATADIR"

kill "$mem_logger" 2>/dev/null
echo "Kernel messages about memory (empty = no out-of-memory kill):"
dmesg 2>/dev/null | grep -i -E "out of memory|oom-kill|killed process" | tail -n 10

# Clean up after ourselves
$ESUDO $weston_dir/westonwrap.sh cleanup
if [[ "$PM_CAN_MOUNT" != "N" ]]; then
  $ESUDO umount "${weston_dir}"
fi
if [ "$zram_on" = "1" ]; then
  swapoff /dev/zram0
  echo 1 > /sys/block/zram0/reset
fi

pm_finish
