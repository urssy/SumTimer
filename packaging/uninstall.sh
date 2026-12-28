#!/bin/sh
# Removes what install.sh added. Your timers and settings are kept.
set -eu

# Everything is inside main, so a download cut short runs nothing.
main() {
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}"
pkill -x sumtimer 2>/dev/null || true
rm -f "$HOME/.local/bin/sumtimer" "$DATA/applications/sumtimer.desktop" \
  "$DATA/icons/hicolor/scalable/apps/sumtimer.svg" "$CONFIG/autostart/sumtimer.desktop"

if command -v gsettings >/dev/null; then
  SCHEMA=org.gnome.settings-daemon.plugins.media-keys
  BASE=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings
  # Drops one quoted entry from a GNOME list such as ['a', 'b'].
  without() { sed "s|, '$1'||; s|'$1', ||; s|\['$1'\]|[]|"; }
  for id in open 10m 30m 1h; do
    path="$BASE/sumtimer-$id/"
    list=$(gsettings get $SCHEMA custom-keybindings 2>/dev/null) || break
    gsettings set $SCHEMA custom-keybindings "$(printf '%s' "$list" | without "$path")"
    gsettings reset-recursively "$SCHEMA.custom-keybinding:$path"
  done
  if pinned=$(gsettings get org.gnome.shell favorite-apps 2>/dev/null); then
    gsettings set org.gnome.shell favorite-apps "$(printf '%s' "$pinned" | without sumtimer.desktop)"
  fi
fi
echo "SumTimer removed. Timers and settings remain in $DATA/sumtimer."
}

main "$@"
