# Runs BeaverTV on Linux with made-up films and games, under Wine. For the
# pictures of the README, and to look at a change without a Windows PC.
#
#   source tools/demo/run.sh     in bash, from anywhere in the repository
#   prepare                      once: tools, a film, a new Windows folder
#   servers; app                 the made-up servers, then the app
#   k Down Return; shot name     press keys, take target/demo/name.png
#   stop                         ends all of it
#
# tools/README.md says what it needs.

REPO=$(git rev-parse --show-toplevel)
export DEMO=$REPO/target/demo DISPLAY=:97 WINEPREFIX=$REPO/target/demo/wine
TARGET=x86_64-pc-windows-gnu
SIZE=${SIZE:-1920x1080}
# Wine and mpv stop with "free(): invalid pointer" when they get the whole
# environment of a cloud container, so they start with an empty one.
bare() { env -i HOME="$HOME" PATH="$PATH" DISPLAY="$DISPLAY" WINEPREFIX="$WINEPREFIX" WINEDEBUG=-all "$@"; }

prepare() {
  mkdir -p "$DEMO/mpv" "$DEMO/hls"
  (cd "$REPO" && cargo build -p tv-app --target $TARGET) || return
  local gcc=x86_64-w64-mingw32-gcc
  $gcc -O1 -o "$DEMO/mpv/mpv.exe" "$REPO/tools/demo/mpv_bridge.c" -lws2_32 || return
  $gcc -O1 -o "$DEMO/Moonlight.exe" "$REPO/tools/demo/moonlight.c" || return
  python3 "$REPO/tools/demo/jellyfin.py" still "$DEMO/film.png" || return
  # A film of 1 h 48 min with one picture, and a short piece for "converted" ones.
  [ -s "$DEMO/film.mkv" ] || ffmpeg -v error -y -loop 1 -framerate 1 -i "$DEMO/film.png" -f lavfi -i anullsrc=r=8000:cl=stereo \
    -t 6480 -pix_fmt yuv420p -preset ultrafast -tune stillimage "$DEMO/film.mkv" || return
  display
  bare wineboot -u >/dev/null 2>&1
  python3 "$REPO/tools/demo/moonlight.py" write && bare wine regedit "$DEMO/moonlight.reg"
}

display() {
  xdpyinfo >/dev/null 2>&1 && return
  setsid Xvfb $DISPLAY -screen 0 ${SIZE}x24 >/dev/null 2>&1 &
  sleep 1
}

servers() {
  display
  for name in jellyfin.py moonlight.py mpv_host.py; do
    setsid python3 "$REPO/tools/demo/$name" >"$DEMO/$name.log" 2>&1 &
  done
}

app() {
  # mpv.exe is looked for in the folder "mpv" beside the program.
  cp "$REPO/target/$TARGET/debug/BeaverTV.exe" "$DEMO/"
  (cd "$DEMO" && setsid env -i HOME="$HOME" PATH="$PATH" DISPLAY="$DISPLAY" WINEPREFIX="$WINEPREFIX" \
    WINEDEBUG=-all BEAVERTV_RENDERER=glow BEAVERTV_MOONLIGHT="Z:$DEMO/Moonlight.exe" \
    wine BeaverTV.exe >"$DEMO/app.log" 2>&1 &)
  sleep "${1:-8}"
}

k() {
  local window
  for key in "$@"; do
    window=$(xdotool search --name '^BeaverTV$' | head -1)
    xdotool windowfocus "$window" 2>/dev/null
    xdotool key --delay 60 "$key"
    sleep .4
  done
}

shot() { import -window root "$DEMO/$1.png"; }

stop() {
  bare wineserver -k
  pkill -f "$REPO/tools/demo/"
  pkill -f "^Xvfb $DISPLAY "
}
