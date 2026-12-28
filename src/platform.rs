//! The few things that differ between operating systems: the alarm sound, the
//! backdrop behind the glass, and window system setup.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};
use sumtimer::core::Sound;
use sumtimer::store;

/// Two seconds of the chosen sound, as a 16-bit mono WAV.
pub fn wav(sound: Sound, volume: u8) -> Vec<u8> {
    const RATE: u32 = 22_050;
    // (start, pitch, how fast it fades)
    let notes: &[(f32, f32, f32)] = match sound {
        Sound::Chime => &[(0.0, 880.0, 4.0), (0.22, 1108.7, 4.0), (0.44, 1318.5, 4.0)],
        // A struck bell: one strike with inharmonic overtones.
        Sound::Bell => &[(0.0, 660.0, 2.0), (0.0, 1821.6, 3.5), (0.0, 3564.0, 6.0)],
        Sound::Beep => &[(0.0, 1000.0, 0.0), (0.25, 1000.0, 0.0), (0.5, 1000.0, 0.0), (0.75, 1000.0, 0.0)],
    };
    let loudness = 0.45 * f32::from(volume.min(100)) / 100.0;
    let samples: Vec<i16> = (0..RATE * 2)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let v: f32 = notes
                .iter()
                .filter(|(start, ..)| t >= *start && (sound != Sound::Beep || t - start < 0.12))
                .map(|&(start, hz, fade)| {
                    let age: f32 = t - start;
                    let fade_out = if sound == Sound::Beep { ((0.12 - age) * 100.0).clamp(0.0, 1.0) } else { 1.0 };
                    let envelope = (age * 200.0).min(1.0) * fade_out * (-age * fade).exp();
                    envelope * (std::f32::consts::TAU * hz * age).sin()
                })
                .sum();
            ((v * loudness).clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
        })
        .collect();
    let data = samples.len() as u32 * 2;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // mono
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    samples.iter().for_each(|s| wav.extend(s.to_le_bytes()));
    wav
}

#[cfg(not(windows))]
fn player_command(player: &str, file: &Path) -> Command {
    let mut command = Command::new(player);
    command.arg(file);
    command
}

/// The system's own PowerShell by its full path, so a program of the same name
/// lying next to SumTimer is never run. The file goes in through the
/// environment, so its name is never read as script.
#[cfg(windows)]
fn player_command(_: &str, file: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut command = Command::new(Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command
        .creation_flags(NO_WINDOW)
        .env("SUMTIMER_SOUND", file)
        .args(["-NoProfile", "-NonInteractive", "-Command", "(New-Object Media.SoundPlayer $env:SUMTIMER_SOUND).PlaySync()"]);
    command
}

/// Loops the chime through the system's own player while ringing.
pub struct Alarm {
    file: PathBuf,
    player: Option<Child>,
    /// Which of the system's players to use next; advanced when one fails.
    choice: usize,
    made: (Sound, u8),
    failed: Option<Instant>,
    /// Failures in a row during ringing.
    misses: u8,
    /// True after a manual Settings test failed (never blocks a real alarm).
    test_failed: bool,
    /// Play once even though nothing is ringing.
    preview: bool,
    was_ringing: bool,
}

impl Alarm {
    pub fn new(dir: &Path, sound: Sound, volume: u8) -> Self {
        let file = dir.join("chime.wav");
        let _ = std::fs::create_dir_all(dir);
        let mut alarm = Alarm {
            file,
            player: None,
            choice: 0,
            made: (sound, volume),
            failed: None,
            misses: 0,
            test_failed: false,
            preview: false,
            was_ringing: false,
        };
        alarm.write();
        alarm
    }

    fn write(&mut self) {
        let tmp = self.file.with_extension("tmp");
        let res = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&wav(self.made.0, self.made.1))?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &self.file)
        })();
        if let Err(e) = res {
            let _ = std::fs::remove_file(&tmp);
            eprintln!("sumtimer: cannot write {}: {e}", self.file.display());
        }
    }

    pub fn reset_error(&mut self) {
        self.test_failed = false;
        self.misses = 0;
        self.failed = None;
    }

    /// Every player has been tried and none could play.
    pub fn broken(&self) -> bool {
        self.misses >= 3 || self.test_failed
    }

    fn missed(&mut self) {
        self.choice += 1;
        if self.was_ringing {
            self.misses = self.misses.saturating_add(1);
        } else {
            self.test_failed = true;
        }
        self.failed = Some(Instant::now());
    }

    pub fn configure(&mut self, sound: Sound, volume: u8) {
        if self.made != (sound, volume) {
            self.made = (sound, volume);
            self.misses = 0;
            self.test_failed = false;
            self.failed = None;
            if volume == 0 {
                self.stop();
            }
            self.write();
        }
    }

    /// Plays the sound once, to try it out.
    pub fn test(&mut self) {
        self.stop();
        self.test_failed = false;
        self.failed = None;
        if self.made.1 == 0 {
            return;
        }
        self.player = self.spawn();
        if self.player.is_none() {
            self.test_failed = true;
            self.failed = Some(Instant::now());
        }
        self.preview = self.player.is_some();
    }

    fn spawn(&mut self) -> Option<Child> {
        let players: &[&str] = if cfg!(windows) { &["powershell"] } else { &["pw-play", "paplay", "aplay"] };
        let start = self.choice % players.len();
        for step in 0..players.len() {
            let idx = (start + step) % players.len();
            if let Ok(child) = player_command(players[idx], &self.file).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
                self.choice = idx;
                return Some(child);
            }
        }
        None
    }

    fn stop(&mut self) {
        if let Some(mut p) = self.player.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        self.preview = false;
    }

    /// Call regularly. Starts the sound again each time it finishes.
    pub fn set(&mut self, ringing: bool) {
        let status = self.player.as_mut().map(|p| p.try_wait());
        // Started but could not play (no sound server, say): try another, and
        // not at once, or a broken setup spins.
        match &status {
            Some(Ok(Some(status))) => {
                if status.success() {
                    self.misses = 0;
                    self.test_failed = false;
                } else {
                    self.missed();
                }
                self.player = None;
                self.preview = false;
            }
            Some(Err(_)) => {
                self.missed();
                self.player = None;
                self.preview = false;
            }
            _ => {}
        }
        if ringing {
            if !self.was_ringing {
                self.misses = 0;
                self.test_failed = false;
                self.failed = None;
            }
            let resting = self.failed.is_some_and(|at| at.elapsed() < Duration::from_secs(1));
            if self.preview {
                self.stop();
            }
            if self.player.is_none() && !resting && self.misses < 3 && self.made.1 > 0 {
                self.player = self.spawn();
                if self.player.is_none() {
                    // spawn() already tried every available player.
                    self.misses = 3;
                    self.failed = Some(Instant::now());
                }
            }
        } else {
            if !self.preview {
                self.stop();
            }
            if self.was_ringing {
                self.misses = 0;
                self.failed = None;
            }
        }
        self.was_ringing = ringing;
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        self.stop();
    }
}

fn gsettings(schema: &str, key: &str) -> Option<String> {
    let out = Command::new("gsettings").args(["get", schema, key]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().trim_matches('\'').to_owned();
    (!text.is_empty()).then_some(text)
}

/// Time since the computer started, sleep included. Setting the clock does not
/// change it.
pub fn since_boot_ms() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let text = std::fs::read_to_string("/proc/uptime").ok()?;
        Some((text.split(' ').next()?.parse::<f64>().ok()? * 1000.0) as u64)
    } else {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        Some(START.get_or_init(Instant::now).elapsed().as_millis() as u64)
    }
}

/// What changed about the desktop behind the widget.
pub enum Desktop {
    Dark(bool),
    /// Blurred, or None when the picture cannot be read.
    Wallpaper(Option<egui::ColorImage>),
    /// The part of the screens not taken by bars and docks, in pixels:
    /// left, top, width, height.
    WorkArea([f32; 4]),
}

/// Maps GNOME's `color-scheme` value to dark/light. GNOME uses `'default'` for
/// its standard Light theme; only `None` (tool missing/failed) defaults to Dark.
fn scheme_is_dark(scheme: Option<&str>) -> bool {
    match scheme {
        Some("prefer-dark") => true,
        Some("prefer-light" | "default") => false,
        Some(s) => s.contains("dark"),
        None => true,
    }
}

/// Reads the desktop's theme once at startup so Light mode does not flash Dark.
/// Defaults to Dark when unavailable, matching Windows.
pub fn initial_dark() -> bool {
    if cfg!(target_os = "linux") {
        scheme_is_dark(gsettings("org.gnome.desktop.interface", "color-scheme").as_deref())
    } else {
        true
    }
}

/// Follows the desktop's light or dark style, wallpaper and free area on a
/// thread, so none of it ever stalls the window. Only Linux needs it: elsewhere
/// the OS blurs for us and reports its own theme.
pub fn watch_desktop(wake: egui::Context) -> mpsc::Receiver<Desktop> {
    let (tx, rx) = mpsc::channel();
    if cfg!(target_os = "linux") {
        std::thread::spawn(move || {
            let (mut dark, mut shown, mut area) = (None, None::<(String, Option<SystemTime>)>, None);
            // GNOME keeps its settings in one file, so `gsettings` need only
            // run when that changes (or, to be safe, once a minute).
            let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
            let settings = store::xdg("XDG_CONFIG_HOME", ".config").map(|d| d.join("dconf/user"));
            let (mut seen, mut wallpaper) = (None, None::<String>);
            let mut x11 = WorkAreaReader::new();
            for round in (0..15u8).cycle() {
                let send = |what| {
                    let _ = tx.send(what);
                    wake.request_repaint();
                };
                let stamp = settings.as_deref().and_then(modified);
                if (stamp.is_some() && stamp != seen) || round == 0 {
                    seen = stamp;
                    let now_dark = scheme_is_dark(gsettings("org.gnome.desktop.interface", "color-scheme").as_deref());
                    if dark != Some(now_dark) {
                        dark = Some(now_dark);
                        send(Desktop::Dark(now_dark));
                    }
                    wallpaper = wallpaper_path(now_dark);
                }
                match &wallpaper {
                    Some(path) => {
                        let now_shown = Some((path.clone(), modified(Path::new(path))));
                        if shown != now_shown {
                            shown = now_shown;
                            // Plain glass is better than the previous picture.
                            send(Desktop::Wallpaper(blurred_wallpaper(path)));
                        }
                    }
                    None if shown.is_some() => {
                        shown = None;
                        send(Desktop::Wallpaper(None));
                    }
                    None => {}
                }
                let now_area = x11.read();
                if area != now_area {
                    area = now_area;
                    if let Some(a) = now_area {
                        send(Desktop::WorkArea(a));
                    }
                }
                std::thread::sleep(Duration::from_secs(4));
            }
        });
    }
    rx
}

/// The desktop wallpaper's file, if this system can tell.
fn wallpaper_path(dark: bool) -> Option<String> {
    let key = if dark { "picture-uri-dark" } else { "picture-uri" };
    let uri = gsettings("org.gnome.desktop.background", key)?;
    let path = percent_decode(uri.strip_prefix("file://").unwrap_or(&uri));
    // A slideshow or time-of-day set: take its first picture.
    if path.ends_with(".xml") {
        let text = std::fs::read_to_string(path).ok()?;
        let from = text.find("<file>")? + "<file>".len();
        let end = text[from..].find("</file>")?;
        let raw = text[from..from + end].trim();
        return Some(raw.replace("&apos;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
    }
    Some(path)
}

/// The wallpaper, blurred. GNOME gives apps no way to blur what is behind
/// them, so on Linux the glass is frosted with this instead.
fn blurred_wallpaper(path: &str) -> Option<egui::ColorImage> {
    let small = image::open(path).ok()?.thumbnail(960, 960).blur(3.0).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw()))
}

struct WorkAreaReader {
    #[cfg(target_os = "linux")]
    conn: Option<(x11rb::rust_connection::RustConnection, u32, u32)>,
}

impl WorkAreaReader {
    fn new() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            conn: None,
        }
    }

    fn read(&mut self) -> Option<[f32; 4]> {
        #[cfg(target_os = "linux")]
        {
            use x11rb::connection::Connection;
            use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
            if self.conn.is_none() {
                let (conn, screen) = x11rb::connect(None).ok()?;
                let root = conn.setup().roots[screen].root;
                let atom = conn.intern_atom(false, b"_NET_WORKAREA").ok()?.reply().ok()?.atom;
                self.conn = Some((conn, root, atom));
            }
            let (conn, root, atom) = self.conn.as_ref()?;
            let Some(reply) = conn.get_property(false, *root, *atom, AtomEnum::CARDINAL, 0, 4).ok().and_then(|c| c.reply().ok()) else {
                self.conn = None;
                return None;
            };
            let v: Vec<f32> = reply.value32()?.map(|v| v as f32).collect();
            return v.try_into().ok();
        }
        #[allow(unreachable_code)]
        None
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// On Linux, prefer X11 (XWayland): Wayland does not let a window position
/// itself or stay on top.
pub fn configure(options: &mut eframe::NativeOptions) {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        }));
        // Under another window a vsynced frame can block for a whole second,
        // which would stall the alarm card that the same thread draws.
        options.glow_options.vsync = false;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = options;
}

/// Widget manners on X11: every workspace, and never in the dock or Alt+Tab.
/// Call once the window is on screen, and again after showing it.
pub fn make_widget(window: Option<u32>) {
    #[cfg(target_os = "linux")]
    if let Some(window) = window
        && let Err(e) = x11_widget(window)
    {
        eprintln!("sumtimer: could not set widget window hints: {e}");
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

#[cfg(target_os = "linux")]
fn x11_widget(window: u32) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };
    let send = |kind: u32, data: [u32; 5]| {
        let event = ClientMessageEvent::new(32, window, kind, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        conn.send_event(false, root, mask, event).map(|_| ())
    };
    let state = atom("_NET_WM_STATE")?;
    const ADD: u32 = 1;
    send(state, [ADD, atom("_NET_WM_STATE_SKIP_TASKBAR")?, atom("_NET_WM_STATE_SKIP_PAGER")?, 1, 0])?;
    send(state, [ADD, atom("_NET_WM_STATE_STICKY")?, 0, 1, 0])?;
    send(atom("_NET_WM_DESKTOP")?, [u32::MAX, 1, 0, 0, 0])?;
    conn.flush()?;
    Ok(())
}

pub fn x11_window(cc: &eframe::CreationContext<'_>) -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        return match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(h) => Some(h.window as u32),
            RawWindowHandle::Xcb(h) => Some(h.window.get()),
            _ => None,
        };
    }
    #[allow(unreachable_code)]
    {
        let _ = cc;
        None
    }
}

fn autostart_file() -> Option<PathBuf> {
    cfg!(target_os = "linux").then(|| store::xdg("XDG_CONFIG_HOME", ".config").map(|d| d.join("autostart/sumtimer.desktop")))?
}

/// None where this app cannot manage login items.
pub fn starts_at_login() -> Option<bool> {
    Some(autostart_file()?.exists())
}

pub fn set_start_at_login(on: bool) -> std::io::Result<()> {
    let Some(file) = autostart_file() else { return Ok(()) };
    if !on {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            done => done,
        };
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let exe = std::env::current_exe()?;
    // Characters that would change the meaning of the entry's command line.
    let shown = exe.to_string_lossy();
    if shown.chars().any(|c| c.is_control() || "\"`$\\%".contains(c)) {
        return Err(std::io::Error::other("the program's path has characters a login entry cannot hold"));
    }
    let tmp = file.with_extension("tmp");
    let contents = format!(
        "[Desktop Entry]\nType=Application\nName=SumTimer\nExec=\"{}\"\nIcon=sumtimer\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    let write_res = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &file)
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

/// Native blur behind the window where the OS offers it.
pub fn apply_native_glass(cc: &eframe::CreationContext<'_>) -> bool {
    #[cfg(target_os = "windows")]
    {
        return window_vibrancy::apply_acrylic(cc, Some((20, 22, 32, 90))).is_ok();
    }
    #[allow(unreachable_code)]
    {
        let _ = cc;
        false
    }
}
