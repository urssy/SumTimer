//! The window: its state, what it reacts to, and where it sits on screen. It
//! has three shapes: the widget, the panel it unfolds into, and the small strip
//! of times it minimises to. The alarm card is a second window.

use crate::glass::{self, Backdrop};
use crate::platform::{self, Alarm, Desktop};
use crate::theme::{self, Palette};
use crate::tray::{self, Action};
use eframe::egui;
use egui::{Key, Rect, Sense, Stroke, TextureHandle, Ui, Vec2, ViewportCommand, pos2, vec2};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sumtimer::core::*;
use sumtimer::store::{self, Command};

/// Room around the card for its shadow.
pub const MARGIN: f32 = 16.0;
pub const MINI_MARGIN: f32 = 10.0;
pub const PANEL_W: f32 = 360.0;
const RADIUS: u8 = 24;
/// How long a panel opened from outside waits for focus before folding.
const UNFOCUSED_PANEL_MS: u64 = 20_000;
/// How long after a drag begins a move to another monitor still counts as it.
const DRAG_MEMORY: Duration = Duration::from_secs(30);
/// The shortest gap between frames. Every mouse movement asks for a redraw and
/// vsync is off on Linux, so without this a moving mouse draws flat out.
const FRAME: Duration = Duration::from_millis(16);

/// The monitor holding `p`; without a list, a grid of equal ones.
pub fn screen_at(screens: &[Rect], p: egui::Pos2, size: Vec2) -> Rect {
    screens.iter().copied().find(|r| r.contains(p)).unwrap_or_else(|| {
        let origin = pos2((p.x / size.x).floor() * size.x, (p.y / size.y).floor() * size.y);
        Rect::from_min_size(origin, size)
    })
}

pub fn run(dir: PathBuf) -> eframe::Result {
    let book = store::load(&dir);
    let viewport = egui::ViewportBuilder::default()
        .with_title("SumTimer")
        .with_app_id("sumtimer")
        .with_inner_size(vec2(236.0, 236.0))
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        // Keeps it out of the dock, Alt+Tab and the overview on X11.
        .with_window_type(egui::X11WindowType::Utility)
        .with_taskbar(false);
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    platform::configure(&mut options);
    eframe::run_native("sumtimer", options, Box::new(|cc| Ok(Box::new(App::new(cc, dir, book)))))
}

pub struct App {
    pub dir: PathBuf,
    pub book: Book,
    saved: Book,
    pub alarm: Alarm,
    pub wallpaper: Option<TextureHandle>,
    desktop: mpsc::Receiver<Desktop>,
    system_dark: bool,
    /// Screen area free of bars and docks, in pixels.
    work: Option<[f32; 4]>,
    /// Every monitor, in points.
    pub screens: Vec<Rect>,
    pub primary: usize,
    pub monitor: Vec2,
    native_glass: bool,
    tray: Option<tray::Tray>,
    pub tray_failed: bool,
    tray_send: mpsc::Sender<Action>,
    tray_actions: mpsc::Receiver<Action>,
    font_applied: String,
    look_applied: Option<Palette>,
    pub name: String,
    pub duration: String,
    pub bad_duration: bool,
    pub focus_name: bool,
    /// The panel shows the settings page.
    pub settings_open: bool,
    pub fonts_open: bool,
    pub font_filter: String,
    pub confirm_quit: bool,
    pub quitting: bool,
    /// When the alarm card last changed. Not the wall clock: setting that back
    /// must not freeze the buttons.
    pub ringing_since: Option<Instant>,
    /// Measured height of the alarm card.
    pub alarm_height: f32,
    /// Heights in the open panel per tab: around the scrolling part, and of it.
    pub panel_chrome: [f32; 3],
    pub list_used: f32,
    pub login_error: Option<String>,
    pub save_error: Option<String>,
    save_retry_at: Option<Instant>,
    /// Window id, for the widget hints.
    xid: Option<u32>,
    hints_due: Option<Instant>,
    /// The panel is open instead of the widget.
    pub expanded: bool,
    expanded_since: Instant,
    had_focus: bool,
    pub hidden: bool,
    top_applied: Option<bool>,
    pub login: Option<bool>,
    /// Size, position and pixel scale last asked of the window system.
    applied: Option<(Vec2, egui::Pos2, f32, f32)>,
    /// Until then the window is still settling, so its position is not saved.
    settle_until: Instant,
    /// When the user began a drag whose new place is not yet saved. The window
    /// system takes over from there and may never report the button coming up,
    /// so this simply expires.
    dragged: Option<Instant>,
    drawn_at: Instant,
    /// The pointer is still on the size buttons just used, now and last frame.
    pub hold_zoom: bool,
    pub hold_zoom_was: bool,
    /// Other scripts whose fonts are loaded.
    scripts: u16,
    /// Time since boot and wall clock at the last frame, to notice the latter
    /// being set.
    clock: Option<(u64, u64)>,
    last_wall: u64,
    clock_checked: Option<Instant>,
    /// Something is counting, so the heartbeat thread must keep waking us.
    busy: Arc<AtomicBool>,
    /// Set by the heartbeat thread when a `.cmd` file appears in `inbox/`.
    inbox_ready: Arc<AtomicBool>,
    /// Alarms on the card, so a new one can hold the buttons again.
    pub ringing_ids: Vec<u64>,
    ringing_seen_at: Option<Instant>,
    pub last_focus: Option<Instant>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, dir: PathBuf, book: Book) -> Self {
        let scripts = book.timers.iter().fold(0, |found, t| found | glass::scripts(&t.name));
        glass::install_fonts(&cc.egui_ctx, &book.settings.font, scripts);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // Wake the app even when its window is hidden: at once for a request from
        // outside, else once a second, so deadlines are noticed.
        let (ctx, inbox) = (cc.egui_ctx.clone(), dir.join("inbox"));
        let busy = Arc::new(AtomicBool::new(true));
        let counting = busy.clone();
        let inbox_ready = Arc::new(AtomicBool::new(true));
        let flag = inbox_ready.clone();
        std::thread::spawn(move || {
            for beat in (1..=5u8).cycle() {
                std::thread::sleep(Duration::from_millis(200));
                let asked = std::fs::read_dir(&inbox).is_ok_and(|d| {
                    d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "cmd"))
                });
                if asked {
                    flag.store(true, Ordering::Release);
                }
                if asked || beat == 5 && counting.load(Ordering::Relaxed) {
                    ctx.request_repaint();
                }
            }
        });
        let (tray_send, tray_actions) = mpsc::channel();
        App {
            alarm: Alarm::new(&dir, book.settings.sound, book.settings.volume),
            native_glass: platform::apply_native_glass(cc),
            desktop: platform::watch_desktop(cc.egui_ctx.clone()),
            saved: book.clone(),
            font_applied: book.settings.font.clone(),
            book,
            dir,
            wallpaper: None,
            system_dark: platform::initial_dark(),
            work: None,
            primary: 0,
            screens: Vec::new(),
            monitor: vec2(1920.0, 1080.0),
            tray: None,
            tray_failed: false,
            tray_send,
            tray_actions,
            look_applied: None,
            name: String::new(),
            duration: String::new(),
            bad_duration: false,
            focus_name: false,
            settings_open: false,
            fonts_open: false,
            font_filter: String::new(),
            confirm_quit: false,
            quitting: false,
            ringing_since: None,
            alarm_height: 200.0,
            panel_chrome: [240.0, 190.0, 110.0],
            list_used: 0.0,
            login_error: None,
            save_error: None,
            save_retry_at: None,
            xid: platform::x11_window(cc),
            hints_due: Some(Instant::now() + Duration::from_millis(500)),
            expanded: false,
            expanded_since: Instant::now(),
            had_focus: false,
            hidden: false,
            top_applied: None,
            login: platform::starts_at_login(),
            applied: None,
            settle_until: Instant::now() + Duration::from_millis(700),
            dragged: None,
            drawn_at: Instant::now(),
            hold_zoom: false,
            hold_zoom_was: false,
            scripts,
            clock: None,
            last_wall: store::now_ms(),
            clock_checked: None,
            busy,
            inbox_ready,
            ringing_ids: Vec::new(),
            ringing_seen_at: None,
            last_focus: None,
        }
    }

    /// The part of `screen` not covered by bars or docks.
    pub fn usable(&self, screen: Rect, pixels_per_point: f32) -> Rect {
        let Some([x, y, w, h]) = self.work else {
            // Windows reports no work area here: keep clear of the taskbar in native pixels.
            let bar = if cfg!(target_os = "linux") { 0.0 } else { 48.0 / (f32::from(self.book.settings.scale) / 100.0) };
            return Rect::from_min_max(screen.min, screen.max - vec2(0.0, bar));
        };
        let area = Rect::from_min_size(pos2(x, y) / pixels_per_point, vec2(w, h) / pixels_per_point);
        let both = screen.intersect(area);
        if both.is_positive() { both } else { screen }
    }

    pub fn minimised(&self) -> bool {
        self.book.mini && !self.expanded
    }

    pub fn open_panel(&mut self, ctx: &egui::Context) {
        if self.book.ringing().next().is_some() {
            return;
        }
        self.expanded = true;
        self.expanded_since = Instant::now();
        self.had_focus = false;
        if self.hidden {
            self.unhide(ctx);
        }
        self.top_applied = Some(true);
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// The panel with the name box ready for a new timer.
    pub fn open_new(&mut self, ctx: &egui::Context) {
        if self.book.ringing().next().is_some() {
            return;
        }
        self.settings_open = false;
        self.book.stopwatch_tab = false;
        self.focus_name = true;
        self.open_panel(ctx);
    }

    pub fn minimise(&mut self, on: bool) {
        self.book.mini = on;
        self.expanded = false;
    }

    fn unhide(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        // The window manager places a re-shown window itself: put it back.
        self.applied = None;
        self.hints_due = Some(Instant::now() + Duration::from_millis(300));
    }

    pub fn hide(&mut self, ctx: &egui::Context) {
        self.expanded = false;
        self.hidden = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    /// Quits, asking first while timers would be silenced by it.
    pub fn ask_quit(&mut self, ctx: &egui::Context) {
        if self.book.ringing().next().is_some() {
            // Keep the alarm visible/active instead of silently exiting or hiding confirm_quit behind it.
            return;
        }
        if self.book.any_running() {
            self.open_panel(ctx);
            self.confirm_quit = true;
        } else {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    pub fn start_timer(&mut self, ms: u64) {
        if self.book.add(&self.name, ms, store::now_ms()).is_some() {
            self.name.clear();
            self.duration.clear();
            self.bad_duration = false;
            self.book.stopwatch_tab = false;
        }
    }

    pub fn add_from_fields(&mut self) {
        match parse_duration(&self.duration) {
            Some(ms) => self.start_timer(ms),
            None => self.bad_duration = true,
        }
    }

    fn save_if_changed(&mut self) {
        if self.book != self.saved {
            if self.save_retry_at.is_some_and(|at| Instant::now() < at) {
                return;
            }
            match store::save(&self.dir, &self.book) {
                Ok(()) => {
                    self.saved = self.book.clone();
                    self.save_error = None;
                    self.save_retry_at = None;
                }
                Err(e) => {
                    let msg = e.to_string();
                    if self.save_error.as_deref() != Some(msg.as_str()) {
                        eprintln!("sumtimer: could not save: {msg}");
                        self.save_error = Some(msg);
                    }
                    self.save_retry_at = Some(Instant::now() + Duration::from_secs(2));
                }
            }
        } else {
            self.save_error = None;
            self.save_retry_at = None;
        }
    }

    pub fn change_scale(&mut self, steps: i16) {
        let s = &mut self.book.settings;
        s.scale = s.scale.saturating_add_signed(steps * 25);
        s.clamp();
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // While an alarm is ringing, keep keys strictly on the alarm card.
        if self.book.ringing().next().is_some() {
            return;
        }
        // A held key must act once: auto-repeat would stack up timers.
        let pressed = |key, command: bool| {
            ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, modifiers, .. }
                        if *k == key && modifiers.command == command && !modifiers.alt && (command || !modifiers.shift))
                })
            })
        };
        if pressed(Key::Plus, true) || pressed(Key::Equals, true) {
            self.change_scale(1);
        }
        if pressed(Key::Minus, true) {
            self.change_scale(-1);
        }
        if ctx.text_edit_focused() {
            return;
        }
        let pressed = |key| pressed(key, false);
        if pressed(Key::Escape) {
            if self.fonts_open {
                self.fonts_open = false;
            } else {
                self.expanded = false;
            }
        }
        let now = store::now_ms();
        for (key, (_, ms)) in [Key::Num1, Key::Num2, Key::Num3].into_iter().zip(PRESETS) {
            if pressed(key) {
                self.settings_open = false;
                self.start_timer(ms);
            }
        }
        if pressed(Key::T) {
            (self.book.stopwatch_tab, self.settings_open) = (false, false);
        }
        if pressed(Key::W) {
            (self.book.stopwatch_tab, self.settings_open) = (true, false);
        }
        if pressed(Key::M) {
            self.book.muted = !self.book.muted;
        }
        if pressed(Key::H) {
            let mini = self.book.mini;
            self.minimise(!mini);
        }
        if pressed(Key::N) {
            self.open_new(ctx);
        }
        if self.book.stopwatch_tab && !self.settings_open && !self.minimised() {
            let sw = &mut self.book.stopwatch;
            // Space on a focused button already presses that button.
            let free = ctx.memory(|m| m.focused().is_none());
            if pressed(Key::S) || (free && pressed(Key::Space)) {
                sw.toggle(now);
            }
            if (pressed(Key::L) && sw.running()) || (pressed(Key::R) && !sw.running()) {
                sw.lap_or_reset(now);
            }
        }
    }

    fn outside_requests(&mut self, ctx: &egui::Context) {
        let now = store::now_ms();
        let cmds = if self.inbox_ready.swap(false, Ordering::AcqRel) {
            store::receive(&self.dir)
        } else {
            Vec::new()
        };
        for command in cmds {
            match command {
                Command::Start { name, ms } => {
                    self.book.add(&name, ms, now);
                    self.book.stopwatch_tab = false;
                    // Whoever just asked for a timer wants to see it.
                    if self.hidden {
                        self.unhide(ctx);
                    }
                }
                // Brought up on purpose (app icon or shortcut).
                Command::Show => self.open_new(ctx),
            }
        }
        while let Ok(action) = self.tray_actions.try_recv() {
            match action {
                Action::New => self.open_new(ctx),
                Action::Start(ms) => {
                    self.book.add("", ms, now);
                    self.book.stopwatch_tab = false;
                    if self.hidden {
                        self.unhide(ctx);
                    }
                }
                // A hidden widget comes back as it was.
                Action::Minimise if self.hidden => self.unhide(ctx),
                Action::Minimise => {
                    let mini = self.book.mini;
                    self.minimise(!mini);
                }
                Action::Settings => {
                    self.settings_open = true;
                    self.login = platform::starts_at_login();
                    self.open_panel(ctx);
                }
                Action::Quit => self.ask_quit(ctx),
            }
        }
    }

    /// Brings fonts, size, colours, sound and tray in line with the settings.
    fn apply_settings(&mut self, ctx: &egui::Context) {
        let s = self.book.settings.clone();
        // Fonts for other scripts stay once loaded.
        let names = self
            .book
            .timers
            .iter()
            .map(|t| t.name.as_str())
            .chain([self.name.as_str(), self.font_filter.as_str(), s.font.as_str()]);
        let scripts = names.fold(self.scripts, |found, name| found | glass::scripts(name));
        if self.font_applied != s.font || scripts != self.scripts {
            glass::install_fonts(ctx, &s.font, scripts);
            self.font_applied = s.font.clone();
            self.scripts = scripts;
        }
        let zoom = f32::from(s.scale) / 100.0;
        if !self.hold_zoom && (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
        }
        let system_dark = if cfg!(target_os = "linux") {
            self.system_dark
        } else {
            ctx.input(|i| i.raw.system_theme) != Some(egui::Theme::Light)
        };
        let dark = match s.theme {
            ThemeChoice::Auto => system_dark,
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
        };
        let look = Palette {
            dark,
            accent: theme::accent(s.accent, dark),
            solid: 1.0 - f32::from(s.transparency) / 100.0,
        };
        theme::set(look);
        if self.look_applied != Some(look) {
            self.look_applied = Some(look);
            let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
            ctx.set_theme(theme);
            ctx.all_styles_mut(|style| {
                style.visuals.override_text_color = Some(look.text());
                style.visuals.text_edit_bg_color = Some(look.fill(18));
                style.visuals.selection.stroke = Stroke::new(1.0, look.accent);
                style.visuals.selection.bg_fill = look.accent.gamma_multiply(0.4);
                style.spacing.item_spacing = vec2(8.0, 8.0);
            });
        }
        self.alarm.configure(s.sound, s.volume);
        if !s.tray {
            self.tray = None;
            self.tray_failed = false;
        } else if self.tray.is_none() && !self.tray_failed {
            self.tray = tray::show(self.tray_send.clone(), ctx.clone());
            // No tray on this desktop: do not retry on every frame.
            self.tray_failed = self.tray.is_none();
        }
    }

    /// Sizes and positions the window. The widget keeps its nearest screen
    /// corner fixed, so it grows inwards; the minimised strip hugs the bottom
    /// right.
    fn place(&mut self, ctx: &egui::Context, size: Vec2, outer: Option<Rect>) {
        if self.screens.is_empty() {
            return;
        }
        let ppp = ctx.pixels_per_point();
        // The monitor's own scale; `ppp` also includes the Size setting.
        let native = ctx.native_pixels_per_point().unwrap_or(1.0);
        let monitor = self.monitor;
        let screen_of = |p: egui::Pos2| screen_at(&self.screens, p, monitor);
        if self.book.anchor.is_none() {
            // A new widget goes to the top right of the primary monitor.
            let area = self.usable(self.screens[self.primary], ppp);
            let (x, y) = ((area.right() - 4.0) * ppp, (area.top() + 8.0) * ppp);
            self.book.anchor = Some(Anchor { x, y, right: true, bottom: false });
        }
        let Some(anchor) = self.book.anchor else { return };
        let point = pos2(anchor.x, anchor.y) / ppp;
        // Nudged inwards, so an anchor on a screen edge picks the right monitor.
        let inward = vec2(if anchor.right { -2.0 } else { 2.0 }, if anchor.bottom { -2.0 } else { 2.0 });
        // A monitor that has since been unplugged leaves the anchor nowhere.
        let near = point + inward;
        let screen = if self.screens.iter().any(|s| s.contains(near)) { screen_of(near) } else { self.screens[self.primary] };
        let area = self.usable(screen, ppp);
        let to = if self.minimised() {
            area.max - size
        } else {
            let to = point - vec2(if anchor.right { size.x } else { 0.0 }, if anchor.bottom { size.y } else { 0.0 });
            pos2(
                to.x.clamp(area.left(), (area.right() - size.x).max(area.left())),
                to.y.clamp(area.top(), (area.bottom() - size.y).max(area.top())),
            )
        };
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        let dpi_changed = self.applied.is_some_and(|(.., n)| (n - native).abs() > 0.001);
        let save_anchor = |this: &mut Self, outer: Rect| {
            let screen = screen_at(&this.screens, outer.center(), monitor);
            let right = outer.center().x > screen.center().x;
            let bottom = outer.center().y > screen.center().y;
            this.book.anchor = Some(Anchor {
                x: ppp * if right { outer.right() } else { outer.left() },
                y: ppp * if bottom { outer.bottom() } else { outer.top() },
                right,
                bottom,
            });
            this.applied = Some((size, outer.min, ppp, native));
            this.dragged = None;
        };
        // A drag that lands on a monitor with a different DPI must keep the new
        // monitor's position rather than snapping back to the old anchor.
        if self.dragged.is_some_and(|at| at.elapsed() < DRAG_MEMORY) && !pointer_down && dpi_changed && !self.expanded && !self.book.mini
            && let Some(outer) = outer
            && (outer.min - to).length() > 1.5
            && ((outer.size() - size).length() < 2.0 || screen_of(outer.center()) != screen_of(near))
        {
            save_anchor(self, outer);
            return;
        }
        let changed = self.applied.is_none_or(|(s, t, p, _)| {
            (s - size).length() > 0.5 || (t - to).length() > 0.5 || (!pointer_down && (p - ppp).abs() > 0.001)
        });
        if changed && !(pointer_down && !self.expanded && !self.book.mini && dpi_changed) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(to));
            self.applied = Some((size, to, ppp, native));
            self.settle_until = Instant::now() + Duration::from_millis(700);
            return;
        }
        // At rest: remember where the user dragged the widget.
        let Some(outer) = outer else { return };
        let moved = !self.expanded && !self.book.mini && (outer.min - to).length() > 1.5 && (outer.size() - size).length() < 2.0;
        let now_i = Instant::now();
        if moved && now_i <= self.settle_until {
            ctx.request_repaint_after(self.settle_until - now_i + Duration::from_millis(20));
        }
        if moved && now_i > self.settle_until && !pointer_down {
            save_anchor(self, outer);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Runs even while the window is hidden or minimised.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(wait) = FRAME.checked_sub(self.drawn_at.elapsed()) {
            std::thread::sleep(wait);
        }
        self.drawn_at = Instant::now();
        let now = store::now_ms();
        let wall_jumped = now.abs_diff(self.last_wall) > 1500;
        let timer_due = self.book.timers.iter().any(|t| matches!(t.phase, Phase::Running { deadline } if now >= deadline));
        self.last_wall = now;
        if wall_jumped || timer_due || self.clock_checked.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            self.clock_checked = Some(Instant::now());
            if let Some(boot) = platform::since_boot_ms() {
                match self.clock {
                    Some((then_boot, then)) => {
                        let moved = now as i64 - (then + boot.saturating_sub(then_boot)) as i64;
                        if moved.abs() > 2000 {
                            self.book.clock_moved(moved);
                            self.clock = Some((boot, now));
                        }
                    }
                    None => self.clock = Some((boot, now)),
                }
            }
        }
        self.outside_requests(ctx);
        while let Ok(change) = self.desktop.try_recv() {
            match change {
                Desktop::Dark(dark) => self.system_dark = dark,
                Desktop::Wallpaper(image) => {
                    self.wallpaper =
                        image.map(|image| ctx.load_texture("wallpaper", image, egui::TextureOptions::LINEAR));
                }
                Desktop::WorkArea(area) => self.work = Some(area),
            }
        }
        self.apply_settings(ctx);
        let ringing = self.book.tick(now) || self.book.ringing().next().is_some();
        if ringing {
            // The alarm card needs its parent window on screen to work fully.
            if self.hidden {
                self.unhide(ctx);
            }
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            }
        }
        // Window managers ignore these until the window is mapped.
        if self.hints_due.is_some_and(|due| Instant::now() >= due) {
            self.hints_due = None;
            self.top_applied = None;
            platform::make_widget(self.xid);
        }
        // The widget lives on the desktop. The panel floats while in use, and
        // the minimised times stay readable above other windows.
        let top = self.book.pinned || self.expanded || self.book.mini;
        if self.hints_due.is_none() && self.top_applied != Some(top) {
            self.top_applied = Some(top);
            let level = if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::AlwaysOnBottom };
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        }
        // The alarm card is drawn by `ui`, which is skipped for a hidden window.
        if self.book.ringing().next().is_some() {
            if self.ringing_seen_at.is_none() {
                self.ringing_seen_at = Some(Instant::now());
            }
            if self.ringing_since.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            }
            // The covered widget drives the alarm card: brisk while it appears,
            // then slowly. A click or key redraws at once either way.
            let fresh = self.ringing_since.or(self.ringing_seen_at).is_none_or(|since| since.elapsed() < Duration::from_secs(2));
            ctx.request_repaint_after(Duration::from_millis(if fresh { 33 } else { 250 }));
        } else {
            self.ringing_seen_at = None;
        }
        self.alarm.set(!self.book.muted && self.book.ringing().next().is_some());
        let busy = self.book.any_running() || self.expanded || self.hints_due.is_some()
            || self.save_retry_at.is_some();
        self.busy.store(busy, Ordering::Relaxed);
        // Alt+F4 puts the widget away; only Quit ends it while timers run or ring.
        if ctx.input(|i| i.viewport().close_requested())
            && (self.book.any_running() || self.book.ringing().next().is_some())
            && !self.quitting
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide(ctx);
        }
        self.save_if_changed();
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        if let Some(window) = frame.winit_window() {
            let primary = window.primary_monitor();
            let monitors: Vec<_> = window.available_monitors().collect();
            self.primary = monitors.iter().position(|m| Some(m) == primary.as_ref()).unwrap_or(0);
            self.screens = monitors
                .into_iter()
                .map(|m| {
                    let (p, s) = (m.position(), m.size());
                    Rect::from_min_size(pos2(p.x as f32, p.y as f32) / ppp, vec2(s.width as f32, s.height as f32) / ppp)
                })
                .collect();
        }
        self.hold_zoom_was = std::mem::take(&mut self.hold_zoom);
        self.keys(&ctx);
        glass::trace::add(if crate::theme::get().dark { "theme:dark" } else { "theme:light" }, egui::Pos2::ZERO);

        let outer = ctx.input(|i| i.viewport().outer_rect);
        self.monitor = ctx.input(|i| i.viewport().monitor_size).unwrap_or(self.monitor);
        let screen = outer.map_or_else(
            || Rect::from_min_size(egui::Pos2::ZERO, self.monitor),
            |r| screen_at(&self.screens, r.center(), self.monitor),
        );
        // Losing focus folds the panel away, once it has had focus; one that
        // never got focus folds after a while.
        match ctx.input(|i| i.viewport().focused) {
            Some(true) => self.had_focus = true,
            // An alarm takes the focus, and must not cost a half-typed timer.
            Some(false) if self.had_focus && self.book.ringing().next().is_none() => self.expanded = false,
            _ => {}
        }
        // The alarm has the focus. Once it is gone the panel gets the same time
        // to get it back as when it first opened.
        if self.book.ringing().next().is_some() {
            self.had_focus = false;
            self.expanded_since = Instant::now();
        }
        if self.expanded && !self.had_focus && self.expanded_since.elapsed().as_millis() as u64 > UNFOCUSED_PANEL_MS {
            self.expanded = false;
        }
        if !self.expanded {
            self.had_focus = false;
            self.focus_name = false;
            self.confirm_quit = false;
            self.settings_open = false;
            self.fonts_open = false;
            // A half-typed name must not attach itself to the next preset.
            self.name.clear();
            self.duration.clear();
            self.bad_duration = false;
            for t in &mut self.book.timers {
                if t.name.trim().is_empty() {
                    t.name = describe(t.duration);
                }
            }
        }

        // Over other apps the glass must stay solid enough to read (except while
        // previewing transparency in Settings).
        if !(self.expanded && self.settings_open) && (self.expanded || self.book.mini || self.book.pinned) {
            let look = theme::get();
            theme::set(Palette { solid: look.solid.max(0.75), ..look });
        }
        let margin = if self.minimised() { MINI_MARGIN } else { MARGIN };
        let radius = if self.minimised() { 16 } else { RADIUS };
        let usable = self.usable(screen, ppp).size();
        let card = ui.max_rect().shrink(margin);
        // Registered first, so buttons on top of it take their own clicks.
        let background = ui.interact(card, ui.scope_id().with("background"), Sense::click_and_drag());
        if background.drag_started() && !self.minimised() && !self.expanded {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            self.dragged = Some(Instant::now());
        }
        glass::shadow(ui.painter(), card, radius);
        let backdrop = Backdrop {
            texture: self.wallpaper.as_ref(),
            window: outer.map_or(pos2(0.0, 0.0), |r| (r.min - screen.min).to_pos2()),
            monitor: screen.size(),
            native: self.native_glass,
        };
        glass::panel(ui.painter(), card, radius, &backdrop);

        let was_mode = (self.expanded, self.book.mini);
        let size = if self.expanded {
            glass::trace::add("panel", card.center());
            self.panel(ui, card, usable)
        } else if self.book.mini {
            let size = self.mini(ui, card, usable);
            if background.clicked() {
                self.minimise(false);
            }
            size
        } else {
            let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| card.contains(*p));
            let size = self.widget(ui, card, pointer, usable);
            if background.clicked() {
                self.open_panel(&ctx);
            }
            size
        };
        if (self.expanded, self.book.mini) == was_mode {
            self.place(&ctx, size, outer);
        } else {
            ctx.request_repaint();
        }
        glass::trace::flush("main", ppp);
        self.alarm_card(&ctx);
        self.save_if_changed();
        self.schedule_repaint(&ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.alarm.set(false);
        self.tray = None;
        self.save_retry_at = None;
        self.save_if_changed();
    }
}

impl App {
    /// Draws again when the next shown second changes, so counting is even.
    fn schedule_repaint(&self, ctx: &egui::Context) {
        if self.hidden {
            return;
        }
        let now = store::now_ms();
        let next = self
            .book
            .timers
            .iter()
            .filter_map(|t| match t.phase {
                Phase::Running { deadline } => Some(deadline.saturating_sub(now) % 1000 + 5),
                _ => None,
            })
            .min();
        if let Some(ms) = next {
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
        let sw_visible = (self.expanded && self.book.stopwatch_tab && !self.settings_open)
            || (!self.expanded && (self.book.stopwatch_tab || self.book.mini));
        if self.book.stopwatch.running() && sw_visible {
            let step = if self.expanded { 33 } else { 100 };
            ctx.request_repaint_after(Duration::from_millis(step));
        }
    }
}
