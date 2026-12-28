#!/bin/sh
# Installs SumTimer for the current user (no root needed).
#
#   curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/urssy/SumTimer/main/packaging/install.sh | sh
#
# Run from a copy of the source it builds it (needs cargo); otherwise it
# downloads the latest release. Options:
#   --no-autostart   do not open SumTimer at login
#   --no-shortcuts   do not add the Super+Alt keyboard shortcuts (GNOME)
#   --no-pin         do not pin it to the taskbar / dock (GNOME)
set -eu

# Everything is inside main, so a download cut short runs nothing.
main() {
REPO=urssy/SumTimer
AUTOSTART=1 SHORTCUTS=1 PIN=1
for arg in "$@"; do
  case "$arg" in
    --no-autostart) AUTOSTART=0 ;;
    --no-shortcuts) SHORTCUTS=0 ;;
    --no-pin) PIN=0 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] ||
  { echo "This installer is for Linux. Windows builds: https://github.com/$REPO/releases" >&2; exit 1; }
ARCH=$(uname -m)
BIN_DIR="$HOME/.local/bin"
BIN="$BIN_DIR/sumtimer"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}"
SRC=""
case "$0" in
  */*) [ -f "$(dirname "$0")/../Cargo.toml" ] && SRC=$(cd "$(dirname "$0")/.." && pwd) ;;
esac
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

if [ -n "$SRC" ]; then
  [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
  command -v cargo >/dev/null || { echo "Building needs Rust: https://rustup.rs" >&2; exit 1; }
  TARGET="${CARGO_TARGET_DIR:-$SRC/target}"
  (cd "$SRC" && CARGO_TARGET_DIR="$TARGET" cargo build --release --locked)
  cp "$TARGET/release/sumtimer" "$SRC/packaging/sumtimer.svg" "$SRC/LICENSE" "$SRC/THIRD_PARTY_LICENSES.txt" "$WORK/"
else
  [ "$ARCH" = x86_64 ] ||
    { echo "No ready-made build for $ARCH; build from source: https://github.com/$REPO" >&2; exit 1; }
  NAME=sumtimer-linux-x86_64
  BASE="https://github.com/$REPO/releases/latest/download"
  curl --proto '=https' --tlsv1.2 -fsSL "$BASE/$NAME.tar.gz" -o "$WORK/$NAME.tar.gz"
  curl --proto '=https' --tlsv1.2 -fsSL "$BASE/SHA256SUMS" -o "$WORK/SHA256SUMS"
  (cd "$WORK" && grep -E "^[0-9a-f]{64}  $NAME\.tar\.gz\$" SHA256SUMS | sha256sum -c - >/dev/null) ||
    { echo "Download does not match its checksum; nothing installed." >&2; exit 1; }
  tar -xzf "$WORK/$NAME.tar.gz" -C "$WORK"
fi

mkdir -p "$BIN_DIR"
case "$BIN" in
  *[\"\`\$\\%]* | *[[:cntrl:]]*)
    echo "Cannot install: path contains characters a desktop entry cannot hold: $BIN" >&2
    exit 1
    ;;
esac
install -m 755 "$WORK/sumtimer" "$BIN"

ENTRY="$DATA/applications/sumtimer.desktop"
FIRST=1
[ -f "$ENTRY" ] && FIRST=0
mkdir -p "$DATA/applications" "$DATA/icons/hicolor/scalable/apps" "$DATA/doc/sumtimer"
cp "$WORK/sumtimer.svg" "$DATA/icons/hicolor/scalable/apps/sumtimer.svg"
cp "$WORK/LICENSE" "$WORK/THIRD_PARTY_LICENSES.txt" "$DATA/doc/sumtimer/"
printf '[Desktop Entry]\nType=Application\nName=SumTimer\nComment=Desktop timer widget with named timers and a stopwatch\nExec="%s"\nIcon=sumtimer\nCategories=Utility;Clock;\nStartupWMClass=sumtimer\n' \
  "$BIN" > "$ENTRY"

# Only on the first install, so turning these off later sticks.
if [ "$FIRST" = 1 ] && [ "$AUTOSTART" = 1 ]; then
  mkdir -p "$CONFIG/autostart"
  printf '[Desktop Entry]\nType=Application\nName=SumTimer\nExec="%s"\nIcon=sumtimer\nX-GNOME-Autostart-enabled=true\n' \
    "$BIN" > "$CONFIG/autostart/sumtimer.desktop"
fi

SCHEMA=org.gnome.settings-daemon.plugins.media-keys
KEYS_BASE=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings
gnome() { command -v gsettings >/dev/null && gsettings list-schemas | grep -qx "$SCHEMA"; }

shortcut() { # id, keys, name, arguments
  path="$KEYS_BASE/sumtimer-$1/"
  list=$(gsettings get $SCHEMA custom-keybindings)
  case "$list" in
    *"'$path'"*) return 0 ;; # already there: keep the user's keys
    "@as []" | "[]") gsettings set $SCHEMA custom-keybindings "['$path']" ;;
    *) gsettings set $SCHEMA custom-keybindings "${list%]}, '$path']" ;;
  esac
  key="$SCHEMA.custom-keybinding:$path"
  gsettings set "$key" name "$3"
  if [ -n "$4" ]; then
    gsettings set "$key" command "\"$BIN\" $4"
  else
    gsettings set "$key" command "\"$BIN\""
  fi
  gsettings set "$key" binding "$2"
}

if [ "$SHORTCUTS" = 1 ] && gnome; then
  shortcut open '<Super><Alt>t' 'SumTimer' ''
  shortcut 10m '<Super><Alt>1' 'Timer 10 minutes' 'start 10m'
  shortcut 30m '<Super><Alt>2' 'Timer 30 minutes' 'start 30m'
  shortcut 1h '<Super><Alt>3' 'Timer 1 hour' 'start 1h'
fi

if [ "$FIRST" = 1 ] && [ "$PIN" = 1 ] && command -v gsettings >/dev/null &&
  pinned=$(gsettings get org.gnome.shell favorite-apps 2>/dev/null); then
  case "$pinned" in
    *"'sumtimer.desktop'"*) ;;
    "@as []" | "[]") gsettings set org.gnome.shell favorite-apps "['sumtimer.desktop']" ;;
    *) gsettings set org.gnome.shell favorite-apps "${pinned%]}, 'sumtimer.desktop']" ;;
  esac
fi

echo "Installed $BIN. Open SumTimer from your app menu, or run: $BIN"
}

main "$@"
