#!/bin/bash
# Looking Glass (unofficial American McGee's Alice engine) for PortMaster.
# Experimental, untested on hardware. Needs the Westonpack runtime and your
# own .pk3 game files in ports/lookingglass/gamedata/base/.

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
free -m

$ESUDO mkdir -p "$CONFDIR"

if ! ls "$DATADIR"/pak0.pk3 >/dev/null 2>&1; then
  pm_message "Game files missing. Copy your .pk3 files into ports/lookingglass/gamedata/base/"
  sleep 5
  exit 1
fi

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

# Gamepad -> keyboard/mouse, so the game sees the controls it uses on PC.
$GPTOKEYB2 "looking-glass" -c "$GAMEDIR/$gptk_filename" &

# headless + crusty_x11egl = an X11 window with OpenGL ES through EGL.
$ESUDO env CRUSTY_BLOCK_INPUT=1 \
$weston_dir/westonwrap.sh headless noop kiosk crusty_x11egl \
LOOKING_GLASS_SETTINGS_DIR="$CONFDIR" \
"$GAMEDIR/looking-glass" --data "$DATADIR"

# Clean up after ourselves
$ESUDO $weston_dir/westonwrap.sh cleanup
if [[ "$PM_CAN_MOUNT" != "N" ]]; then
  $ESUDO umount "${weston_dir}"
fi

pm_finish
