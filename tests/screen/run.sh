#!/bin/sh
# Screen tests in a private headless GNOME Shell (own D-Bus, settings and
# display); the real desktop is never touched. Usage: tests/screen/run.sh OUTDIR
set -eu
SRC=$(cd "$(dirname "$0")" && pwd)
OUT=$(mkdir -p "$1" && cd "$1" && pwd)
# Only ever clear a folder this script made, or an empty one.
[ -e "$OUT/.sumtimer-screen" ] || [ -z "$(ls -A "$OUT")" ] ||
  { echo "$OUT is not empty and was not made by this script" >&2; exit 1; }
touch "$OUT/.sumtimer-screen"
rm -rf "$OUT/env" "$OUT/data" "$OUT"/*.png "$OUT"/trace.* "$OUT/done" "$OUT/report.txt" "$OUT/chimes"
E=$OUT/env
mkdir -p "$E/data/gnome-shell/extensions" "$E/config" "$E/cache" "$E/run" "$E/home" "$E/bin"
chmod 700 "$E/run"
cp -r "$SRC/helper" "$E/data/gnome-shell/extensions/gt-test@local"
# `run.sh OUTDIR multi` checks two monitors and workspaces; `look` takes pictures.
# GT_SCALE=1.11 runs with scaled text, as on a desktop with larger fonts.
MONITORS="--virtual-monitor 1920x1080"
[ "${2:-}" = multi ] && MONITORS="--virtual-monitor 2560x1440 --virtual-monitor 2560x1440"
# A generated wallpaper, so screenshots carry nobody's picture.
/usr/bin/python3 "$SRC/wallpaper.py" "$E/wallpaper.png"
# Stand-in audio player that records each time the alarm sound is started.
printf '#!/bin/sh\necho "$1" >> "%s/chimes"\nsleep 1\n' "$OUT" > "$E/bin/pw-play"
chmod +x "$E/bin/pw-play"
env -i MONITORS="$MONITORS" GT_MODE="${2:-run}" GT_SCALE="${GT_SCALE:-1}" PATH="$E/bin:/usr/bin:/bin" LANG=C.UTF-8 HOME="$E/home" GT_OUT="$OUT" GT_SRC="$SRC" \
  GT_APP="${GT_APP:-${CARGO_TARGET_DIR:-$SRC/../../target}/release/sumtimer}" \
  XDG_DATA_HOME="$E/data" XDG_CONFIG_HOME="$E/config" XDG_CACHE_HOME="$E/cache" XDG_RUNTIME_DIR="$E/run" \
  XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland \
  /usr/bin/dbus-run-session -- sh -c '
    gsettings set org.gnome.shell enabled-extensions "[\"gt-test@local\", \"ubuntu-appindicators@ubuntu.com\"]"
    gsettings set org.gnome.shell welcome-dialog-last-shown-version "99"
    gsettings set org.gnome.desktop.interface color-scheme prefer-dark
    gsettings set org.gnome.desktop.interface text-scaling-factor "$GT_SCALE"
    gsettings set org.gnome.desktop.background picture-uri-dark "file://$GT_OUT/env/wallpaper.png"
    gsettings set org.gnome.desktop.background picture-uri "file://$GT_OUT/env/wallpaper.png"
    gnome-shell --headless --wayland-display=gt-test $MONITORS >"$GT_OUT/shell.log" 2>&1 &
    shell=$!
    for i in $(seq 900); do [ -f "$GT_OUT/done" ] && break; kill -0 $shell 2>/dev/null || break; sleep 1; done
    kill $shell 2>/dev/null; wait $shell 2>/dev/null || true
  ' >"$OUT/session.log" 2>&1
cat "$OUT/report.txt"
[ "$(cat "$OUT/done" 2>/dev/null)" = 0 ]
