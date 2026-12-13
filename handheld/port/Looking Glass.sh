#!/bin/bash
# Looking Glass (unofficial American McGee's Alice engine) for PortMaster.
# Experimental. Needs the Westonpack runtime and your own .pk3 game files
# in ports/lookingglass/gamedata/base/.

# ---- Settings you can change ----------------------------------------------
# (The benchmark launchers set some of these before calling this script.)
# Largest side of world/model textures in pixels. Lower = less memory, blurrier.
# 512 or 256; 0 keeps the original textures.
TEXTURE_MAX=${TEXTURE_MAX:-512}
# Size of each GPU vertex buffer the renderer keeps per draw call, in vertices.
# Lower = less memory. Too low cuts off big pieces of geometry (watch
# "largest world batch" in the log: it must stay below this number).
DRAWCALL_VERTICES=${DRAWCALL_VERTICES:-4096}
# 1 = the graphics library replaces a buffer's storage on every update instead
# of patching it in place (avoids driver copies). 0 = original behaviour.
BUFFER_REALLOC=${BUFFER_REALLOC:-1}
# 1 = hold the graphics chip at its top clock while the game runs. Its automatic
# clock control left it at the lowest speed (360 of 816 MHz) even when it was
# the bottleneck. The usual setting comes back when the game exits (and after
# any restart). 0 = leave it to the system.
GPU_BOOST=${GPU_BOOST:-1}
# 1 = add temporary compressed swap in RAM (zram) while the game runs, if the
# kernel supports it. It is removed again when the game exits.
USE_ZRAM=${USE_ZRAM:-1}
# How turning with the right stick follows its tilt. 1 = straight line, as
# before (a slight tilt already turns quickly); 2 = half tilt turns at a
# quarter of full speed; 3 = even finer near the centre. Full tilt keeps its
# speed either way; the game's own sensitivity setting still scales it all.
LOOK_CURVE=${LOOK_CURVE:-2}
# 1 = clicking the left stick switches running on and off; 0 = hold it to run
# (or to walk, if "Always run" is on in the game's options).
RUN_TOGGLE=${RUN_TOGGLE:-1}
# Size of hint boxes ("press X to pick up", rope prompts and notices). 1 = as
# on a PC monitor; 1.4 = larger, easier to read on the small screen.
HINT_SCALE=${HINT_SCALE:-1.4}
# Size of the health/Will bars and weapon panel (1 = as on a 900-pixel-high
# screen scaled down; 0.5 to 3).
HUD_SCALE=${HUD_SCALE:-1.4}
# 1 = opaque model surfaces are posed and lit on the graphics chip; 0 = on
# the processor, as before (benchmark variant cpu_skin compares).
GPU_SKIN=${GPU_SKIN:-1}
# 1 = collision of the village machinery (gears, platforms) is placed from a
# shape prepared once (much faster). 0 = rebuilt from the map every step, as
# the engine did originally. Only for comparing if something gets stuck there.
FAST_MOVERS=${FAST_MOVERS:-1}
# 1 = every particle of smoke, fire, sparks and so on stops at walls, as
# Looking Glass did (one collision test per particle per frame, a few ms).
# 0 = as in the original game: only the emitters that ask for it ("collision",
# 2 of the game's 584) stop at walls.
PARTICLE_SWEEP=${PARTICLE_SWEEP:-0}
# 1 = level geometry that never moves or changes is kept on the graphics chip
# from loading; each frame only the list of its visible triangles is sent.
# 0 = every vertex is rebuilt and sent again every frame, as before.
STATIC_WORLD=${STATIC_WORLD:-1}
# How see-through surfaces (particles, sprites, glassy parts of models) are
# ordered. look = grouped by look, as the original game's renderer does
# (a handful of draws instead of hundreds; where two different effects
# overlap, the nearer one may blend under the farther, as in the original);
# depth = every triangle strictly back to front (Looking Glass's own way,
# slow where there are many effects, e.g. the pond and the Hatter).
TRANSPARENT_ORDER=${TRANSPARENT_ORDER:-look}
# Music in the main menu before a game starts. auto = the menu soundtrack of
# the original data (sound/music/intro.mus, the only one no level uses; log.txt
# says which track played); 0 = silence; or a .mp3 / .mus path inside the game
# data, for example sound/music/gvillage.mus.
MENU_MUSIC=${MENU_MUSIC:-auto}
# Sky of the second level (Fortress of Doors). original = black void and the
# black far-plane fog of the airship flight, as in the original game;
# remaster = Looking Glass's own swirling sky in the void, no flight fog.
FORTRESS_SKY=${FORTRESS_SKY:-original}
# How Alice walks. original = as in the original game: she keeps facing where
# the camera aims, her legs turn toward the direction of travel (up to 65
# degrees) and she walks or runs backwards when you pull back;
# free = Looking Glass's own style, she turns her whole body to where she goes.
WALK_STYLE=${WALK_STYLE:-original}
# 1 = during normal play, write a "PERF" line to log.txt every 2 seconds:
# frames per second and where the frame time went (README explains the
# fields). Costs very little speed. 0 = off.
PLAY_PROFILE=${PLAY_PROFILE:-1}
# 1 = benchmark: for every scene in BENCH_SCENES, load the level, draw
# BENCH_FRAMES frames with no input (every frame advances the game 0.05 s, so
# 200 frames = 10 s of play), quit, and write the engine's timing report to
# the log; at the end one "BENCH" summary line per scene. A scene is a level
# name (its usual start, often its opening cutscene), "level:entrance" (for
# example fortress1:fortress1_start2, the return visit), or
# "level@x,y,z,angle" (Alice placed at those feet coordinates, facing that
# map angle in degrees, without the opening cutscene). The default list
# covers most worlds; the "@" places are next to the level's largest group
# of enemies. About half a minute per scene.
# BENCH_VARIANTS are experiments run on the first scene only: "base" is the
# normal game, the others only exist in benchmarks (quarter = shade only the
# middle quarter of the screen, simple_shader = plain world shader,
# no_transparent = no transparent surfaces or effects; no_discard / no_lights
# / no_fog = the full world shader without cut-out transparency / dynamic
# lights / fog; keep_fog = the world shader keeps its fog maths even where the
# level has no fog; legacy_shader = one world shader for everything, as
# before; slowgpu = GPU_BOOST off for that run; nosync = GPU_SYNC off for that
# run, so the frame time is what you get in play, but "gpu_wait" is not
# measured; nocache = send every shader setting to the driver on every draw,
# as before; strict_order = draw see-through additive effects strictly back to
# front, as before, instead of grouping same-looking ones; sweep =
# PARTICLE_SWEEP=1; oldshapes = FAST_MOVERS=0; nomerge = transparent
# triangles of one look are not gathered into one draw; ropewake = ropes never
# sleep; dynamic = STATIC_WORLD=0; depth = TRANSPARENT_ORDER=depth; noplanes = no splitting by water planes; cpu_skin = models posed on the processor). Several can be combined with
# commas, e.g. "no_lights,no_fog". The picture may look wrong in them.
BENCHMARK=${BENCHMARK:-0}
BENCH_FRAMES=${BENCH_FRAMES:-200}
BENCH_VARIANTS=${BENCH_VARIANTS:-"base nosync cpu_skin"}
BENCH_SCENES=${BENCH_SCENES:-"gvillage gvillage@-2860,3872,-96,-83 pandemonium pandemonium@-4604,-2580,608,46 fortress1 fortress2@-856,4256,384,-20 skool1@440,2720,80,113 wforest@2008,1304,216,-138 potears1@2616,-408,1456,-175 garden2@1448,-1304,-368,-176 hedge2@784,2724,1028,91 funhouse@1920,-3936,272,167 hatter1@-5080,1680,480,108 jlair1@-4616,3000,2112,-94 centipede1@1272,1512,-600,150 grounds2@-3280,64,592,-173"}
# Benchmark only: 1 = wait for the graphics chip at the end of every frame, so
# the report shows how long it needs ("gpu_wait"). Frames get a bit slower.
GPU_SYNC=${GPU_SYNC:-1}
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

# Everything the port prints goes to a log next to the game files:
# log.txt for normal play, log-bench.txt for the benchmark.
LOGFILE="$GAMEDIR/log.txt"
[ "$BENCHMARK" = "1" ] && LOGFILE="$GAMEDIR/log-bench.txt"
> "$LOGFILE" && exec > >(tee "$LOGFILE") 2>&1
echo "Device: $DEVICE_NAME ($DEVICE_ARCH), CFW: $CFW_NAME, screen: ${DISPLAY_WIDTH}x${DISPLAY_HEIGHT}"
echo "Settings: TEXTURE_MAX=$TEXTURE_MAX DRAWCALL_VERTICES=$DRAWCALL_VERTICES BUFFER_REALLOC=$BUFFER_REALLOC USE_ZRAM=$USE_ZRAM LOOK_CURVE=$LOOK_CURVE RUN_TOGGLE=$RUN_TOGGLE MENU_MUSIC=$MENU_MUSIC HINT_SCALE=$HINT_SCALE HUD_SCALE=$HUD_SCALE GPU_SKIN=$GPU_SKIN FAST_MOVERS=$FAST_MOVERS PARTICLE_SWEEP=$PARTICLE_SWEEP STATIC_WORLD=$STATIC_WORLD TRANSPARENT_ORDER=$TRANSPARENT_ORDER FORTRESS_SKY=$FORTRESS_SKY WALK_STYLE=$WALK_STYLE PLAY_PROFILE=$PLAY_PROFILE BENCHMARK=$BENCHMARK GPU_SYNC=$GPU_SYNC"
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
# cpu/gpu = current clock in MHz: the system lowers it when a chip is idle,
# and also when it gets too hot. temp = temperature of each sensor in degrees
# Celsius (cpu, gpu and so on, as the system names them).
cpufreq=/sys/devices/system/cpu/cpu0/cpufreq
gpufreq=$(ls -d /sys/class/devfreq/* 2>/dev/null | grep -i -E "gpu|mali" | head -n 1)
[ -z "$gpufreq" ] && gpufreq=$(ls -d /sys/class/devfreq/* 2>/dev/null | head -n 1)
echo "CPU clock control: governor=$(cat $cpufreq/scaling_governor 2>/dev/null) min=$(($(cat $cpufreq/scaling_min_freq 2>/dev/null || echo 0) / 1000))MHz max=$(($(cat $cpufreq/scaling_max_freq 2>/dev/null || echo 0) / 1000))MHz"
echo "GPU clock control: ${gpufreq:-none} governor=$(cat $gpufreq/governor 2>/dev/null) min=$(($(cat $gpufreq/min_freq 2>/dev/null || echo 0) / 1000000))MHz max=$(($(cat $gpufreq/max_freq 2>/dev/null || echo 0) / 1000000))MHz"
# Sensor names without the "_thermal_zone"-style tail, then degrees Celsius.
temps() {
  for zone in /sys/class/thermal/thermal_zone*; do
    [ -r "$zone/temp" ] || continue
    name=$(sed 's/[-_]thermal.*//; s/[-_]zone.*//' "$zone/type" 2>/dev/null)
    printf "%s:%s " "${name:-${zone##*/}}" "$(( $(cat "$zone/temp" 2>/dev/null || echo 0) / 1000 ))"
  done
}
# The temperatures at which the system starts holding the clocks down
# ("passive") or shuts down ("critical"), once at the start.
thermal_limits() {
  for zone in /sys/class/thermal/thermal_zone*; do
    [ -r "$zone/type" ] || continue
    limits=""
    for trip in "$zone"/trip_point_*_temp; do
      [ -r "$trip" ] || continue
      kind=$(cat "${trip%_temp}_type" 2>/dev/null)
      limits="$limits $(( $(cat "$trip" 2>/dev/null || echo 0) / 1000 ))C${kind:+($kind)}"
    done
    echo "  $(cat "$zone/type"): now $(( $(cat "$zone/temp" 2>/dev/null || echo 0) / 1000 ))C, limits:${limits:- none listed}"
  done
}
echo "Thermal sensors:"
thermal_limits
# GPU_BOOST: raise the GPU's lowest allowed clock to its highest, and put the
# saved value back afterwards.
gpu_min_saved=""
gpu_boost_on() {
  [ "$GPU_BOOST" = "1" ] && [ -n "$gpufreq" ] && [ -z "$gpu_min_saved" ] || return 0
  gpu_min_saved=$(cat "$gpufreq/min_freq" 2>/dev/null)
  [ -n "$gpu_min_saved" ] || return 0
  if cat "$gpufreq/max_freq" > "$gpufreq/min_freq" 2>/dev/null; then
    echo "GPU clock held at $(($(cat "$gpufreq/min_freq") / 1000000))MHz while the game runs"
  else
    echo "GPU clock could not be raised; leaving it to the system"
    gpu_min_saved=""
  fi
}
gpu_boost_off() {
  [ -n "$gpu_min_saved" ] || return 0
  echo "$gpu_min_saved" > "$gpufreq/min_freq" 2>/dev/null
  echo "GPU clock back to automatic (lowest allowed $(($(cat "$gpufreq/min_freq" 2>/dev/null || echo 0) / 1000000))MHz)"
  gpu_min_saved=""
}
(
  while true; do
    sleep 2
    pid=$(pidof looking-glass 2>/dev/null)
    game="game=?"
    [ -n "$pid" ] && game=$(awk '/^(VmRSS|RssAnon|RssFile|RssShmem):/ {sub(":", "", $1); printf "%s=%dMB ", $1, $2 / 1024}' "/proc/${pid%% *}/status" 2>/dev/null)
    clocks="cpu=$(($(cat $cpufreq/scaling_cur_freq 2>/dev/null || echo 0) / 1000)) gpu=$(($(cat $gpufreq/cur_freq 2>/dev/null || echo 0) / 1000000))"
    echo "MEM $(date +%T) $(free -m | awk '/Mem:/ {printf "used=%s avail=%s", $3, $7} /Swap:/ {printf " swap_used=%s", $3}') $clocks temp[ $(temps)] $game"
  done
) &
mem_logger=$!

# Gamepad -> keyboard/mouse, so the game sees the controls it uses on PC.
# Its per-event messages would flood the log, so they are discarded.
# Westonpack also watches it as the signal to close.
start_gptokeyb() {
  pidof gptokeyb2 > /dev/null 2>&1 && return
  $GPTOKEYB2 "looking-glass" -c "$GAMEDIR/$gptk_filename" > /dev/null 2>&1 &
}
start_gptokeyb

# LOOKING_GLASS_LINUX_PAD=0: the game's own gamepad reader stays off, because
# gptokeyb already turns the pad into keyboard and mouse (otherwise every
# stick and button would act twice).
# LOOKING_GLASS_STICK_LOOK: full tilt of the right stick reaches the game as
# about 437 mouse counts a second (7 counts every 16 ms: deadzone_scale and
# mouse_delay in lookingglass.gptk); change both together.
game_env=(LOOKING_GLASS_SETTINGS_DIR="$CONFDIR" LOOKING_GLASS_TEXTURE_MAX="$TEXTURE_MAX"
  LOOKING_GLASS_DRAWCALL_VERTICES="$DRAWCALL_VERTICES" MINIQUAD_BUFFER_REALLOC="$BUFFER_REALLOC"
  LOOKING_GLASS_LINUX_PAD=0 LOOKING_GLASS_RUN_TOGGLE="$RUN_TOGGLE"
  LOOKING_GLASS_MENU_MUSIC="$MENU_MUSIC" LOOKING_GLASS_FORTRESS_SKY="$FORTRESS_SKY" LOOKING_GLASS_WALK_STYLE="$WALK_STYLE"
  LOOKING_GLASS_HINT_SCALE="$HINT_SCALE" LOOKING_GLASS_HUD_SCALE="$HUD_SCALE" LOOKING_GLASS_GPU_SKIN="$GPU_SKIN"
  LOOKING_GLASS_CACHED_SHAPES="$FAST_MOVERS" LOOKING_GLASS_PARTICLE_SWEEP="$PARTICLE_SWEEP"
  LOOKING_GLASS_STATIC_WORLD="$STATIC_WORLD" LOOKING_GLASS_TRANSPARENT_ORDER="$TRANSPARENT_ORDER")
[ "$LOOK_CURVE" != "1" ] && game_env+=(LOOKING_GLASS_STICK_LOOK="437.5,$LOOK_CURVE")
game_args=(--data "$DATADIR")

# headless + crusty_x11egl = an X11 window with OpenGL ES through EGL.
run_game() {
  $ESUDO env CRUSTY_BLOCK_INPUT=1 \
  $weston_dir/westonwrap.sh headless noop kiosk crusty_x11egl "$@"
}

if [ "$BENCHMARK" = "1" ]; then
  rm -rf "$GAMEDIR/profile"
  first_scene=${BENCH_SCENES%% *}
  # One run: scene, variant (or "base"), number for the report folder.
  bench_run() {
    local scene="$1" variant="$2" n="$3" map entry="" at="" yaw="" args=()
    map=${scene%%[@:]*}
    case "$scene" in
      *:*) entry=${scene#*:} ;;
      *@*) at=${scene#*@}; IFS=, read -r ax ay az yaw <<< "$at"; at="$ax,$ay,$az" ;;
    esac
    args=(--map "$map")
    [ -n "$entry" ] && args+=(--entry "$entry")
    [ -n "$at" ] && args+=(--start-at "$at")
    [ -n "$yaw" ] && args+=(--start-yaw "$yaw")
    local diag="" sync="$GPU_SYNC" uniform_cache=1 sweep="$PARTICLE_SWEEP" shapes="$FAST_MOVERS"
    [ "$variant" != "base" ] && diag="$variant"
    case ",$variant," in
      *,slowgpu,*) gpu_boost_off ;;
      *) gpu_boost_on ;;
    esac
    case ",$variant," in *,nosync,*) sync=0 ;; esac
    case ",$variant," in *,nocache,*) uniform_cache=0 ;; esac
    case ",$variant," in *,sweep,*) sweep=1 ;; esac
    case ",$variant," in *,oldshapes,*) shapes=0 ;; esac
    merge=1; case ",$variant," in *,nomerge,*) merge=0 ;; esac
    ropesleep=1; case ",$variant," in *,ropewake,*) ropesleep=0 ;; esac
    staticw="$STATIC_WORLD"; case ",$variant," in *,dynamic,*) staticw=0 ;; esac
    torder="$TRANSPARENT_ORDER"; case ",$variant," in *,depth,*) torder=depth ;; esac
    planes=1; case ",$variant," in *,noplanes,*) planes=0 ;; esac
    start_gptokeyb
    echo "BENCHMARK $n $scene $variant start $(date +%T): $BENCH_FRAMES frames"
    # BENCH_DT: every frame advances the game by 0.05 s, so all runs show
    # the same moments of the level however fast they run.
    run_game "${game_env[@]}" LOOKING_GLASS_FRAME_PROFILE="$GAMEDIR/profile/$n" \
      LOOKING_GLASS_GPU_SYNC="$sync" LOOKING_GLASS_BENCH_DT=0.05 LOOKING_GLASS_DIAG="$diag" \
      MINIQUAD_UNIFORM_CACHE="$uniform_cache" LOOKING_GLASS_PARTICLE_SWEEP="$sweep" \
      LOOKING_GLASS_CACHED_SHAPES="$shapes" LOOKING_GLASS_MERGE_TRANSPARENT="$merge" \
      LOOKING_GLASS_ROPE_SLEEP="$ropesleep" LOOKING_GLASS_STATIC_WORLD="$staticw" \
      LOOKING_GLASS_TRANSPARENT_ORDER="$torder" LOOKING_GLASS_TRANSPARENT_PLANES="$planes" \
      "$GAMEDIR/looking-glass" "${game_args[@]}" "${args[@]}" --frames "$BENCH_FRAMES" 2>&1 \
      | sed "s/^BENCH /BENCH $n $scene $variant /" | tee -a "$GAMEDIR/profile/summary.txt"
    echo "BENCHMARK $n $scene $variant end $(date +%T)"
  }
  mkdir -p "$GAMEDIR/profile"
  n=0
  runs=()
  for variant in $BENCH_VARIANTS; do
    n=$((n + 1)); bench_run "$first_scene" "$variant" "$(printf %02d $n)"; runs+=("$(printf %02d $n) $first_scene $variant")
  done
  for scene in ${BENCH_SCENES#"$first_scene"}; do
    n=$((n + 1)); bench_run "$scene" base "$(printf %02d $n)"; runs+=("$(printf %02d $n) $scene base")
  done
  echo "Engine timing report: per frame, median / 95th percentile / mean."
  echo "Plain names are milliseconds, names starting with n_ are counts."
  echo "frame_interval = whole frame; p01..p12 = the engine's work in order;"
  echo "gl_submit_* / driver_* = handing geometry to the graphics driver;"
  echo "gpu_wait* = waiting for the graphics chip; present = showing the frame."
  for run in "${runs[@]}"; do
    echo "=== REPORT $run ==="
    cat "$GAMEDIR/profile/${run%% *}"/*.json 2>/dev/null || echo "(no report written)"
    echo
  done
  echo "=== SUMMARY (run scene variant map: fps, frame mean/median/p95 ms, ...) ==="
  grep "^BENCH " "$GAMEDIR/profile/summary.txt" 2>/dev/null || echo "(no summary lines)"
else
  gpu_boost_on
  # PLAY_PROFILE: the timing profiler runs without waiting for the graphics
  # chip, so the game runs as in normal play; "present" then includes the wait.
  play_env=()
  [ "$PLAY_PROFILE" = "1" ] && play_env=(LOOKING_GLASS_FRAME_PROFILE="$GAMEDIR/profile/play"
    LOOKING_GLASS_PERF_WINDOW=2 LOOKING_GLASS_GPU_SYNC=0)
  run_game "${game_env[@]}" "${play_env[@]}" "$GAMEDIR/looking-glass" "${game_args[@]}"
fi
gpu_boost_off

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
