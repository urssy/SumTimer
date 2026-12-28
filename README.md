# SumTimer

A timer widget for your desktop: several named timers, a stopwatch, and a
full-screen card when time is up. For Linux and Windows, written in Rust.

<p align="center"><img src="docs/timer.png" alt="The SumTimer widget" width="400"></p>

It sits on the desktop behind your windows and comes forward only when you use
it or a timer rings.

## What it does

- **As many timers as your screen holds**, each with its own name. Beyond that a
  `+N` tile counts the rest.
- **Quick starts**: 10 minutes, 30 minutes, 1 hour.
- **Alarm**: a card over everything, even a full-screen app, with sound.
  Dismiss, add 5 minutes, or run it again. Timers can repeat by themselves, and
  the card can stop one that does.
- **Stopwatch** with laps you can copy.
- **Minimise** to a small strip of countdowns at the bottom right.
- **Taskbar icon**: click it and choose *New timer* to name one.
- **Settings**: light, dark or follow the system; eight colours; size from 75%
  to 175%; grid, row or list layout; transparency; any installed font; alarm
  sound and volume; keep on top; start at login (Linux).

## Install

### Linux

```sh
curl -fsSL --proto '=https' --tlsv1.2 https://raw.githubusercontent.com/urssy/SumTimer/main/packaging/install.sh | sh
```

This installs for your user only. It also starts SumTimer at login, pins it to
the dock and adds keyboard shortcuts on GNOME; skip any of these with
`--no-autostart`, `--no-pin` or `--no-shortcuts`:

```sh
curl -fsSL --proto '=https' --tlsv1.2 https://raw.githubusercontent.com/urssy/SumTimer/main/packaging/install.sh | sh -s -- --no-shortcuts
```

The ready-made builds are for 64-bit PCs (x86_64) running Ubuntu 22.04 or newer,
or another Linux with glibc 2.35 or newer; elsewhere, build from source. The
program needs the usual desktop libraries: `libxkbcommon-x11`, `libxcursor`,
`libxrandr`, `libxi` and `libGL`. A desktop system normally has them already.
The taskbar icon shows on GNOME only with an AppIndicator extension, which
Ubuntu has switched on by default.

Debian and Ubuntu users can instead take the `.deb` from the
[latest release](https://github.com/urssy/SumTimer/releases/latest).

### Windows

Download `sumtimer-windows-x86_64.zip` from the
[latest release](https://github.com/urssy/SumTimer/releases/latest), unzip it and
run `sumtimer.exe`. The program is not code-signed, so Windows may warn first.

### From source

```sh
git clone https://github.com/urssy/SumTimer.git
cd SumTimer
./packaging/install.sh
```

Needs [Rust](https://rustup.rs) 1.95 or newer.

### Remove

```sh
curl -fsSL --proto '=https' --tlsv1.2 https://raw.githubusercontent.com/urssy/SumTimer/main/packaging/uninstall.sh | sh
```

If you installed the `.deb`, use `sudo apt remove sumtimer` instead. On Windows,
delete the folder you unzipped. Your timers and settings are kept.

## Use

| To | Do this |
|---|---|
| Start a quick timer | Click `10m`, `30m` or `1h` |
| Pause or resume | Click the ring |
| Delete | Point at a ring and click its `×` |
| Name a timer | Click the app icon, `+` or the widget, or choose *New timer* from the taskbar icon. Type a name and a time (`25`, `90s`, `10 min`, `1h30`, `5:00`; a bare number is minutes), press Enter |
| Add a minute, repeat, rename | Open the panel (click the widget) |
| Minimise | Point at the widget and click the arrow at its top left. Click the strip to bring it back |
| Move | Drag the widget |
| Settings | Panel, then **Settings** |

With the widget focused: `1` `2` `3` quick timers, `N` new named timer,
`H` minimise, `M` mute, `T` timers, `W` stopwatch, `S` `L` `R` (or `Space`)
start, lap and reset, `Ctrl` `+`/`-` size, `Esc` close the panel.

GNOME shortcuts added by the installer: `Super+Alt+T` new timer,
`Super+Alt+1` `2` `3` for 10 minutes, 30 minutes and 1 hour.

From a terminal (on Windows these work, but print nothing):

```sh
sumtimer start 25m tea          # opens the widget first if it is not running
sumtimer list
```

## Good to know

- Alarms ring only while SumTimer is running. A timer that ran out while it was
  closed rings as soon as it opens.
- GNOME does not let apps blur the windows behind them, so the frosted
  glass is a blurred copy of your wallpaper. On Linux it uses X11 (XWayland
  under Wayland), which lets the widget keep its place.
- Developed and tested on Ubuntu with GNOME. The Windows program is compiled and
  passes the rule tests in CI, but its window has not been tried by hand. Please
  open an issue if something is off.
- SumTimer never connects to the network and collects nothing. Your timers stay
  in a file in your own user folder.

## Development

```sh
cargo test                        # timer rules
cargo build --release             # needed by the screen test
tests/screen/run.sh /tmp/out      # clicks through the real app in a private,
                                  # invisible GNOME session (Linux, GNOME 45+)
```

## Licence

MIT, see [LICENSE](LICENSE). The bundled [Inter](https://github.com/rsms/inter)
font is under the SIL Open Font License ([assets/LICENSE.txt](assets/LICENSE.txt)).
The licences of everything built into the program are collected in
[THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).
