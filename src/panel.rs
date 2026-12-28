//! The panel: timers, stopwatch and settings.

use crate::app::{App, MARGIN, PANEL_W};
use crate::glass::{self, Icon, bold};
use crate::platform;
use crate::theme::{self, GREEN, RED, SWATCHES};
use eframe::egui;
use egui::{Align2, FontId, Key, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2};
use sumtimer::core::*;
use sumtimer::store;

const PAD: f32 = 16.0;
const MINUTE: u64 = 60_000;

fn separator(ui: &Ui, row: Rect) {
    ui.painter().hline(row.x_range(), row.top(), Stroke::new(1.0, theme::get().fill(24)));
}

/// A settings line: its name on the left, the control wherever the caller puts it.
fn line(ui: &mut Ui, name: &str) -> Rect {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().text(row.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), theme::get().text());
    row
}

/// How wide the controls on the right of a settings line are.
const CONTROL: f32 = 196.0;

/// "−  value  +" at the right of `row`. Returns -1, 0 or 1.
fn stepper(ui: &mut Ui, row: Rect, key: &str, value: &str, ends: (bool, bool)) -> i16 {
    let button = |x: f32| Rect::from_center_size(pos2(x, row.center().y), Vec2::splat(26.0));
    // `ends` says the value is already as low, or as high, as it goes.
    let mut step = |at_end: bool, x: f32, icon: Icon, name: String| {
        let area = button(x);
        let mut own = ui.new_child(UiBuilder::new().max_rect(area));
        if at_end {
            own.disable();
        }
        glass::icon(&mut own, area, icon, &name, None).clicked()
    };
    let less = step(ends.0, row.right() - 101.0, Icon::Minus, format!("{key}-"));
    let more = step(ends.1, row.right() - 13.0, Icon::Plus, format!("{key}+"));
    ui.painter().text(pos2(row.right() - 57.0, row.center().y), Align2::CENTER_CENTER, value, bold(12.5),
        theme::get().text());
    i16::from(more) - i16::from(less)
}

/// A segmented control at the right of `row`.
fn choice(ui: &mut Ui, row: Rect, labels: &[&str], chosen: usize) -> Option<usize> {
    let area = Rect::from_min_size(pos2(row.right() - CONTROL, row.center().y - 14.0), vec2(CONTROL, 28.0));
    glass::segmented(&mut ui.new_child(UiBuilder::new().max_rect(area)), CONTROL, labels, chosen)
}

impl App {
    /// Draws the open panel and returns the window size it needs.
    pub fn panel(&mut self, ui: &mut Ui, card: Rect, usable: Vec2) -> Vec2 {
        let content = Rect::from_min_size(card.min + Vec2::splat(PAD), vec2(card.width() - 2.0 * PAD, 4000.0));
        let chosen = if self.settings_open { 2 } else { usize::from(self.book.stopwatch_tab) };
        let initial_tab = chosen;
        let room = usable.y - 2.0 * (MARGIN + PAD);
        // What the scrolling part may take: the rest, as measured last frame
        // for this tab, is the tabs, fields and buttons around it.
        let list_room = (room - self.panel_chrome[chosen]).max(54.0);
        self.list_used = 0.0;
        let used = ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            // A scroll bar takes its own strip, so it never lies over a control.
            // Faintly visible at rest, so a cut-off list does not look complete.
            ui.spacing_mut().scroll.floating_allocated_width = 10.0;
            ui.spacing_mut().scroll.dormant_handle_opacity = 0.35;
            let tabs = ["Timers", "Stopwatch", "Settings"];
            if let Some(i) = glass::segmented(ui, ui.available_width(), &tabs, chosen) {
                self.settings_open = i == 2;
                if self.settings_open {
                    self.login = platform::starts_at_login();
                }
                if i < 2 {
                    self.book.stopwatch_tab = i == 1;
                }
            }
            if self.settings_open {
                let shown = egui::ScrollArea::vertical()
                    .id_salt("settings")
                    .max_height(list_room)
                    .min_scrolled_height(0.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.settings(ui));
                self.list_used = shown.inner_rect.height();
            } else if self.book.stopwatch_tab {
                self.stopwatch_page(ui, list_room.min(340.0));
            } else {
                self.timers_page(ui, list_room.min(430.0));
            }
            self.footer(ui);
        });
        let active_tab = if self.settings_open { 2 } else { usize::from(self.book.stopwatch_tab) };
        let chrome = used.response.rect.height() - self.list_used;
        if active_tab == initial_tab && (chrome - self.panel_chrome[active_tab]).abs() > 0.5 {
            self.panel_chrome[active_tab] = chrome;
            ui.ctx().request_repaint();
        } else if active_tab != initial_tab {
            ui.ctx().request_repaint();
        }
        vec2(PANEL_W, (used.response.rect.height() + 2.0 * (PAD + MARGIN)).ceil())
    }

    fn timers_page(&mut self, ui: &mut Ui, max_list: f32) {
        let look = theme::get();
        let now = store::now_ms();
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let third = vec2((width - 16.0) / 3.0, 32.0);
            for (label, ms) in PRESETS {
                if glass::pill(ui, label, third, None, 13.0).clicked() {
                    self.start_timer(ms);
                }
            }
        });
        ui.horizontal(|ui| {
            let name = ui.add(egui::TextEdit::singleline(&mut self.name)
                .hint_text("Timer name")
                .char_limit(MAX_NAME)
                .margin(vec2(10.0, 7.0))
                .desired_width(width - 188.0));
            let time = ui.add(egui::TextEdit::singleline(&mut self.duration)
                .hint_text("Time")
                .margin(vec2(10.0, 7.0))
                .desired_width(66.0));
            glass::trace::add("field:name", name.rect.center());
            glass::trace::add("field:time", time.rect.center());
            if std::mem::take(&mut self.focus_name) {
                name.request_focus();
            }
            if time.changed() {
                self.bad_duration = false;
            }
            let entered = (name.lost_focus() || time.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            let start = glass::pill(ui, "Start", vec2(ui.available_width(), 30.0), Some(look.accent), 13.0);
            if start.clicked() || entered {
                self.add_from_fields();
                // Enter drops the focus; without it the next word typed would
                // be read as shortcuts.
                if entered {
                    if self.bad_duration { time.request_focus() } else { name.request_focus() }
                }
            }
        });
        if self.bad_duration {
            glass::trace::add("error", egui::Pos2::ZERO);
            ui.colored_label(look.notice(), "Time: 25, 90s, 1h30m or 5:00");
        }
        if self.book.timers.is_empty() {
            return;
        }
        let mut remove = None;
        let mut dismiss = None;
        let shown = egui::ScrollArea::vertical()
            .id_salt("timers")
            .max_height(max_list)
            .min_scrolled_height(0.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
            for t in &mut self.book.timers {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
                separator(ui, row);
                let dial = pos2(row.left() + 20.0, row.center().y);
                let (color, left) = match t.phase {
                    Phase::Ringing { .. } => (RED, 1.0),
                    Phase::Paused { .. } => (look.paused(), t.fraction_left(now)),
                    _ => (look.accent, t.fraction_left(now)),
                };
                glass::ring(ui.painter(), dial, 15.0, 4.0, left, color);

                let wide_name = matches!(t.phase, Phase::Ready | Phase::Ringing { .. });
                let name_w = row.width() - if wide_name { 186.0 } else { 222.0 };
                let name = Rect::from_min_size(row.min + vec2(46.0, 7.0), vec2(name_w, 17.0));
                // A child ui, so placing the field does not move the next row.
                let mut field = ui.new_child(UiBuilder::new().max_rect(name));
                let rename = field.add(egui::TextEdit::singleline(&mut t.name)
                    // Tied to the timer, so focus does not move to another row
                    // when one above it goes.
                    .id(egui::Id::unique(("rename", t.id)))
                    .char_limit(MAX_NAME)
                    .frame(egui::Frame::NONE)
                    .text_color(look.muted())
                    .margin(Vec2::ZERO)
                    .desired_width(name.width())
                    .font(FontId::proportional(12.0)));
                glass::trace::add("field:rename", rename.rect.left_center() + vec2(30.0, 0.0));
                let text = format_countdown(t.remaining(now));
                // Hours make the time wider than the room beside the buttons.
                let size = match text.len() {
                    0..=5 => 19.0,
                    6..=7 => 16.0,
                    _ => 14.0,
                };
                let wide = glass::digits_width(ui.painter(), &text, size);
                glass::digits(ui.painter(), row.min + vec2(46.0 + wide / 2.0, 37.0), &text, size, look.text());

                // Buttons, from the right: delete, main action, repeat, extra.
                let round = |right: f32| {
                    Rect::from_min_size(pos2(row.right() - right, row.center().y - 13.0), Vec2::splat(26.0))
                };
                let del = glass::icon(ui, round(28.0), Icon::Close, "✖", None);
                del.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Delete"));
                if del.clicked() {
                    remove = Some(t.id);
                }
                let button = Rect::from_min_size(pos2(row.right() - 100.0, row.center().y - 13.0), vec2(66.0, 26.0));
                let (label, color) = match t.phase {
                    Phase::Running { .. } => ("Pause", None),
                    Phase::Paused { .. } => ("Resume", Some(GREEN)),
                    Phase::Ready => ("Start", Some(GREEN)),
                    Phase::Ringing { .. } => ("Dismiss", Some(RED)),
                };
                if glass::capsule(ui, button, label, color, 12.0).clicked() {
                    match t.phase {
                        Phase::Running { .. } => t.pause(now),
                        Phase::Ringing { .. } => dismiss = Some(t.id),
                        _ => t.start(now),
                    }
                }
                let again = t.repeat.then_some(look.accent);
                if glass::icon(ui, round(132.0), Icon::Repeat, "repeat", again).clicked() {
                    t.repeat = !t.repeat;
                }
                match t.phase {
                    Phase::Paused { .. } => {
                        let rst = glass::icon(ui, round(164.0), Icon::Reset, "↺", None);
                        rst.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Reset"));
                        if rst.clicked() {
                            t.reset();
                        }
                    }
                    Phase::Running { .. } => {
                        let more = Rect::from_min_size(pos2(row.right() - 172.0, row.center().y - 13.0), vec2(34.0, 26.0));
                        if glass::capsule(ui, more, "+1m", None, 11.0).clicked() {
                            t.add(MINUTE, now);
                        }
                    }
                    _ => {}
                }
            }
        });
        self.list_used = shown.inner_rect.height();
        if let Some(id) = remove {
            self.book.remove(id);
        }
        if let Some(id) = dismiss {
            self.book.dismiss(id, now);
        }
    }

    fn stopwatch_page(&mut self, ui: &mut Ui, max_list: f32) {
        let look = theme::get();
        let now = store::now_ms();
        let sw = &mut self.book.stopwatch;
        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, 76.0), Sense::hover());
        let text = format_stopwatch(sw.elapsed(now));
        let size = if text.len() > 8 { 44.0 } else { 52.0 };
        glass::digits(ui.painter(), area.center(), &text, size, look.text());
        ui.horizontal(|ui| {
            let half = vec2((width - 8.0) / 2.0, 36.0);
            let idle = !sw.running() && sw.elapsed(now) == 0 && sw.laps.is_empty();
            let label = if sw.running() || idle { "Lap" } else { "Reset" };
            ui.add_enabled_ui(!idle, |ui| {
                if glass::pill(ui, label, half, None, 13.5).clicked() {
                    sw.lap_or_reset(now);
                }
            });
            let (label, color) = if sw.running() {
                ("Stop", RED)
            } else if idle {
                ("Start", GREEN)
            } else {
                ("Resume", GREEN)
            };
            if glass::pill(ui, label, half, Some(color), 13.5).clicked() {
                sw.toggle(now);
            }
        });
        if sw.laps.is_empty() {
            return;
        }
        let extremes = sw.extremes();
        let shown = egui::ScrollArea::vertical()
            .id_salt("laps")
            .max_height(max_list)
            .min_scrolled_height(0.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
            // The lap under way on top, then the finished ones, newest first.
            let under_way = Some(sw.current_lap(now)).filter(|&lap| lap > 0);
            let laps = sw.laps.iter().copied().chain(under_way).collect::<Vec<_>>();
            let mut running = 0u64;
            let totals: Vec<u64> = laps.iter().map(|&lap| { running = running.saturating_add(lap); running }).collect();
            for (i, (&lap, &total)) in laps.iter().zip(&totals).enumerate().rev() {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let color = match extremes {
                    Some((fast, _)) if fast == i => look.green_text(),
                    Some((_, slow)) if slow == i => look.red_text(),
                    _ => look.text(),
                };
                separator(ui, row);
                let p = ui.painter();
                let font = FontId::proportional(13.0);
                p.text(row.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, format!("Lap {}", i + 1),
                    font, color);
                let lap_text = format_stopwatch(lap);
                let lap_w = glass::digits_width(p, &lap_text, 12.0);
                glass::digits(p, row.right_center() - vec2(10.0 + lap_w / 2.0, 0.0), &lap_text, 12.0, color);
                let total_text = format_stopwatch(total);
                glass::digits(p, row.center(), &total_text, 12.0, look.muted());
            }
        });
        self.list_used = shown.inner_rect.height();
        if glass::pill(ui, "Copy laps", vec2(width, 28.0), None, 12.5).clicked() {
            ui.ctx().copy_text(self.book.stopwatch.laps_text(now));
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let look = theme::get();
        let row = line(ui, "Theme");
        let themes = [ThemeChoice::Auto, ThemeChoice::Light, ThemeChoice::Dark];
        let chosen = themes.iter().position(|&t| t == self.book.settings.theme).unwrap_or(0);
        if let Some(i) = choice(ui, row, &["Auto", "Light", "Dark"], chosen) {
            self.book.settings.theme = themes[i];
        }

        let row = line(ui, "Colour");
        for (i, (name, _)) in SWATCHES.iter().enumerate() {
            let step = (CONTROL - 24.0) / (SWATCHES.len() - 1) as f32;
            let center = pos2(row.right() - CONTROL + 12.0 + step * i as f32, row.center().y);
            let spot = Rect::from_center_size(center, Vec2::splat(24.0));
            let response = ui.interact(spot, ui.scope_id().with(name), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
            glass::trace::add(&format!("swatch:{name}"), center);
            ui.painter().circle_filled(center, 9.0, theme::accent(i as u8, look.dark));
            if usize::from(self.book.settings.accent) == i {
                ui.painter().circle_stroke(center, 12.0, Stroke::new(2.0, look.text()));
            } else if response.hovered() || response.has_focus() {
                ui.painter().circle_stroke(center, 11.5, Stroke::new(1.5, look.muted()));
            }
            if response.clicked() {
                self.book.settings.accent = i as u8;
            }
        }

        let row = line(ui, "Size");
        let scale = self.book.settings.scale;
        let steps = stepper(ui, row, "size", &format!("{scale}%"), (scale <= SCALE_RANGE.0, scale >= SCALE_RANGE.1));
        if steps != 0 {
            self.change_scale(steps);
        }
        // Resizing now would slide the buttons out from under the pointer, and
        // the next click would land on something else.
        let pointing = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| row.contains(p));
        if pointing && (steps != 0 || self.hold_zoom_was) {
            self.hold_zoom = true;
        }
        if self.hold_zoom && (ui.ctx().zoom_factor() - f32::from(scale) / 100.0).abs() > 0.001 {
            ui.colored_label(look.muted(), "Move pointer off row to apply size");
        }

        let row = line(ui, "Layout");
        let layouts = [Layout::Grid, Layout::Row, Layout::List];
        let chosen = layouts.iter().position(|&l| l == self.book.settings.layout).unwrap_or(0);
        if let Some(i) = choice(ui, row, &["Grid", "Row", "List"], chosen) {
            self.book.settings.layout = layouts[i];
        }

        let row = line(ui, "Transparency");
        let clear = self.book.settings.transparency;
        let steps = stepper(ui, row, "clear", &format!("{clear}%"), (clear == 0, clear >= MAX_TRANSPARENCY));
        if steps != 0 {
            let s = &mut self.book.settings;
            s.transparency = s.transparency.saturating_add_signed(steps as i8 * 10);
            s.clamp();
        }
        if clear > 25 {
            ui.colored_label(look.muted(), "Capped at 25% over other apps (panel, strip, or on top)");
        }

        let row = line(ui, "Font");
        let button = Rect::from_min_size(pos2(row.right() - CONTROL, row.center().y - 14.0), vec2(CONTROL, 28.0));
        let chosen_font = self.book.settings.font.clone();
        glass::trace::add("font", button.center());
        let font_btn = glass::capsule(ui, button, "", None, 12.0);
        font_btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &chosen_font));
        if font_btn.clicked() {
            self.fonts_open = !self.fonts_open;
            self.font_filter.clear();
        }
        glass::label(ui.painter(), button.center(), Align2::CENTER_CENTER, button.width() - 16.0,
            &chosen_font, bold(12.0), look.text());
        if self.fonts_open {
            self.font_list(ui);
        }
        if !glass::chosen_font_ok() {
            ui.colored_label(look.muted(), "Font could not be loaded; using Inter");
        }

        let row = line(ui, "Alarm sound");
        let sounds = [Sound::Chime, Sound::Bell, Sound::Beep];
        let chosen = sounds.iter().position(|&s| s == self.book.settings.sound).unwrap_or(0);
        if let Some(i) = choice(ui, row, &["Chime", "Bell", "Beep"], chosen) {
            self.book.settings.sound = sounds[i];
            self.alarm.configure(sounds[i], self.book.settings.volume);
            self.alarm.test();
        }

        let row = line(ui, "Volume");
        let volume = self.book.settings.volume;
        let test = Rect::from_min_size(pos2(row.right() - CONTROL, row.center().y - 13.0), vec2(64.0, 26.0));
        ui.add_enabled_ui(volume > 0, |ui| {
            if glass::capsule(ui, test, "Test", None, 12.0).clicked() {
                self.alarm.test();
            }
        });
        let steps = stepper(ui, row, "vol", &format!("{volume}%"), (volume == 0, volume >= 100));
        if steps != 0 {
            let s = &mut self.book.settings;
            s.volume = s.volume.saturating_add_signed(steps as i8 * 10).min(100);
        }
        if self.alarm.broken() {
            ui.colored_label(look.red_text(), "No sound: no audio player could play");
        } else if volume == 0 {
            ui.colored_label(look.muted(), "Volume is 0%");
        }

        let row = line(ui, "Mute alarms");
        separator(ui, row);
        if glass::switch(ui, row, "Mute", self.book.muted) {
            self.book.muted = !self.book.muted;
        }
        let row = line(ui, "Keep on top");
        if glass::switch(ui, row, "On top", self.book.pinned) {
            self.book.pinned = !self.book.pinned;
        }
        if let Some(on) = self.login {
            let row = line(ui, "Start at login");
            if glass::switch(ui, row, "At login", on) {
                match platform::set_start_at_login(!on) {
                    Ok(()) => {
                        self.login = Some(!on);
                        self.login_error = None;
                    }
                    Err(e) => {
                        eprintln!("sumtimer: login setting: {e}");
                        self.login_error = Some(e.to_string());
                    }
                }
            }
            if let Some(err) = &self.login_error {
                ui.colored_label(look.red_text(), err);
            }
        }
        let row = line(ui, "Taskbar icon");
        if glass::switch(ui, row, "Tray icon", self.book.settings.tray) {
            self.book.settings.tray = !self.book.settings.tray;
        }
        if self.tray_failed && self.book.settings.tray {
            ui.colored_label(look.muted(), "No taskbar tray found on this desktop");
        }
        ui.add_space(4.0);
        if glass::pill(ui, "Reset to defaults", vec2(ui.available_width(), 28.0), None, 12.5).clicked() {
            self.book.settings = Settings::default();
            self.book.muted = false;
            self.book.pinned = false;
            self.fonts_open = false;
            self.font_filter.clear();
            self.login_error = None;
            self.alarm.reset_error();
        }
    }

    fn font_list(&mut self, ui: &mut Ui) {
        let look = theme::get();
        let search = ui.add(egui::TextEdit::singleline(&mut self.font_filter)
            .hint_text("Search fonts")
            .margin(vec2(10.0, 6.0))
            .desired_width(f32::INFINITY));
        glass::trace::add("field:font", search.rect.center());
        let wanted = self.font_filter.to_lowercase();
        let names: Vec<&String> = glass::families().iter().filter(|n| n.to_lowercase().contains(&wanted)).collect();
        if names.is_empty() {
            ui.colored_label(look.muted(), "No matching fonts");
            return;
        }
        egui::ScrollArea::vertical().id_salt("fonts").max_height(132.0).auto_shrink([false, true]).show_rows(
            ui,
            22.0,
            names.len(),
            |ui, range| {
                for name in &names[range] {
                    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                    let current = **name == self.book.settings.font;
                    if current || response.hovered() {
                        ui.painter().rect_filled(row, 6, if current { look.accent } else { look.fill(20) });
                    }
                    let color = if current { theme::on(look.accent) } else { look.text() };
                    glass::label(ui.painter(), row.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER,
                        row.width() - 16.0, name, FontId::proportional(12.5), color);
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, *name));
                    glass::trace::add(&format!("font:{name}"), row.center());
                    if response.clicked() {
                        self.book.settings.font = (*name).clone();
                    }
                }
            },
        );
    }

    fn footer(&mut self, ui: &mut Ui) {
        if let Some(err) = &self.save_error {
            ui.colored_label(theme::get().red_text(), format!("Could not save: {err}"));
        }
        ui.add_space(2.0);
        let ctx = ui.ctx().clone();
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let half = vec2((width - 8.0) / 2.0, 28.0);
            let label = if self.book.mini { "Restore widget" } else { "Minimise" };
            if glass::pill(ui, label, half, None, 12.0).clicked() {
                let mini = self.book.mini;
                self.minimise(!mini);
            }
            if glass::pill(ui, "Quit", half, None, 12.0).clicked() {
                self.ask_quit(&ctx);
            }
        });
        if self.confirm_quit {
            let note = if self.book.settings.tray {
                "Alarms stop if you quit."
            } else {
                "Alarms stop if you quit. (Taskbar icon is off: run sumtimer to reopen after Hide.)"
            };
            ui.colored_label(theme::get().notice(), note);
            ui.horizontal(|ui| {
                let size = vec2((width - 16.0) / 3.0, 28.0);
                if glass::pill(ui, "Hide", size, Some(GREEN), 12.0).clicked() {
                    self.hide(&ctx);
                }
                if glass::pill(ui, "Quit anyway", size, Some(RED), 12.0).clicked() {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                if glass::pill(ui, "Cancel", size, None, 12.0).clicked() {
                    self.confirm_quit = false;
                }
            });
        }
    }
}
