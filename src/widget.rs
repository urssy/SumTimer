//! The faces shown at rest: rings or a list on the desktop, and the minimised
//! strip of times. Each draws itself and returns the window size it wants.

use crate::app::{App, MARGIN, MINI_MARGIN};
use crate::glass::{self, Icon, bold};
use crate::theme::{self, RED};
use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use sumtimer::core::*;
use sumtimer::store;

const SMALL: f32 = 204.0;
const CELL: Vec2 = vec2(136.0, 128.0);
const PAD: f32 = 12.0;
/// Space under the timers for the preset buttons.
const BAR: f32 = 52.0;
const LIST_W: f32 = 260.0;
const LIST_ROW: f32 = 46.0;
const LIST_TOP: f32 = 30.0;
const MINI_W: f32 = 184.0;
const MINI_ROW: f32 = 24.0;

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Play,
    Pause,
}

/// "30 min" under a ring that has no name of its own.
fn title(t: &Timer) -> String {
    if t.named() { t.name.clone() } else { describe(t.duration).trim_end_matches(" timer").to_owned() }
}

/// Ring colour, mark and how much of the ring is left.
fn state_of(t: &Timer, now: u64) -> (Color32, Mark, f32) {
    let look = theme::get();
    match t.phase {
        Phase::Running { .. } => (look.accent, Mark::Pause, t.fraction_left(now)),
        Phase::Paused { .. } => (look.paused(), Mark::Play, t.fraction_left(now)),
        Phase::Ready => (look.accent, Mark::Play, 1.0),
        Phase::Ringing { .. } => (RED, Mark::None, 1.0),
    }
}

/// The ring with its time, with `under` beneath. Clicking it is up to the caller.
#[allow(clippy::too_many_arguments)]
fn dial(ui: &mut Ui, center: Pos2, radius: f32, left: f32, color: Color32, time: &str, under: &str, mark: Mark,
    id: &str) -> egui::Response {
    let look = theme::get();
    let area = Rect::from_center_size(center, Vec2::splat(radius * 2.0 + 10.0));
    let response = ui.interact(area, ui.scope_id().with(id), Sense::click());
    let width = if response.hovered() { 11.0 } else { 9.0 };
    let p = ui.painter();
    glass::ring(p, center, radius, width, left, color);
    let size = match time.len() {
        0..=5 => radius * 0.48,
        6..=7 => radius * 0.38,
        8..=9 => radius * 0.31,
        _ => radius * 0.25,
    };
    glass::digits(p, center - vec2(0.0, radius * 0.1), time, size, look.text());
    let line = center + vec2(0.0, radius * 0.36);
    let mark_width = if mark == Mark::None { 0.0 } else { 11.0 };
    let mut job = egui::text::LayoutJob::simple_singleline(under.into(), FontId::proportional(12.0), look.muted());
    job.wrap = egui::text::TextWrapping::truncate_at_width((radius * 1.3 - mark_width).max(12.0));
    let galley = p.layout_job(job);
    let x = line.x - (galley.size().x + mark_width) / 2.0;
    match mark {
        // A small triangle for "will start", two bars for "running".
        Mark::Play => {
            let tip = pos2(x + 6.0, line.y);
            let points = vec![tip + vec2(-6.0, -4.5), tip, tip + vec2(-6.0, 4.5)];
            p.add(egui::Shape::convex_polygon(points, look.accent, Stroke::NONE));
        }
        Mark::Pause => {
            for dx in [0.0, 4.4] {
                p.rect_filled(Rect::from_min_size(pos2(x + dx, line.y - 4.5), vec2(2.6, 9.0)), 1, look.accent);
            }
        }
        Mark::None => {}
    }
    p.galley(pos2(x + mark_width, line.y - galley.size().y / 2.0), galley, look.muted());
    glass::trace::add(id, center);
    response
}

impl App {
    /// Click on a timer: dismiss if ringing, else pause or start.
    fn toggle(&mut self, id: u64, now: u64) {
        let Some(t) = self.book.get_mut(id) else { return };
        match t.phase {
            Phase::Ringing { .. } => self.book.dismiss(id, now),
            Phase::Running { .. } => t.pause(now),
            _ => t.start(now),
        }
    }

    /// Ringing first, then in the order they were made, so a ring never moves
    /// away from under the pointer when it is paused.
    pub fn ordered(&self) -> Vec<Timer> {
        let mut all = self.book.timers.clone();
        all.sort_by_key(|t| !t.ringing());
        all
    }

    pub fn widget(&mut self, ui: &mut Ui, card: Rect, pointer: Option<Pos2>, usable: Vec2) -> Vec2 {
        let small = vec2(SMALL, SMALL) + Vec2::splat(MARGIN * 2.0);
        // The alarm card is in front: nothing to read behind it.
        if self.book.ringing().next().is_some() {
            return self.widget_size(usable);
        }
        if self.book.stopwatch_tab {
            self.stopwatch_widget(ui, card);
            self.corner_marks(ui, card, pointer.is_some());
            return small;
        }
        let now = store::now_ms();
        // Work from copies: clicks below change or remove timers.
        let timers = self.ordered();
        let layout = self.book.settings.layout;
        if timers.is_empty() {
            let center = pos2(card.center().x, card.top() + 80.0);
            let ms = PRESETS[0].1;
            let accent = theme::get().accent;
            let time = format_countdown(ms);
            if dial(ui, center, 58.0, 1.0, accent, &time, "Start", Mark::Play, "ring:0").clicked() {
                self.start_timer(ms);
            }
        } else if timers.len() == 1 && layout != Layout::List {
            let center = pos2(card.center().x, card.top() + 80.0);
            self.cell(ui, &timers[0], 0, center, 58.0, pointer, now);
        } else {
            let (cols, rows, shown) = self.fit(usable, timers.len());
            // A list fills one column downwards before starting the next.
            let cell = |i: usize| {
                pos2(card.left() + LIST_W * (i / rows) as f32, card.top() + LIST_TOP + LIST_ROW * (i % rows) as f32)
            };
            for (i, t) in timers.iter().take(shown).enumerate() {
                if layout == Layout::List {
                    let row = Rect::from_min_size(cell(i) + vec2(PAD, 0.0), vec2(LIST_W - 2.0 * PAD, LIST_ROW));
                    self.list_row(ui, t, i, row, pointer, now);
                } else {
                    let left = card.center().x - CELL.x * cols as f32 / 2.0;
                    let center = pos2(
                        left + CELL.x * ((i % cols) as f32 + 0.5),
                        card.top() + PAD + CELL.y * (i / cols) as f32 + 62.0,
                    );
                    self.cell(ui, t, i, center, 52.0, pointer, now);
                }
            }
            if shown < timers.len() {
                let more = format!("+{}", timers.len() - shown);
                let spot = if layout == Layout::List {
                    Rect::from_center_size(cell(shown) + vec2(LIST_W, LIST_ROW) / 2.0, vec2(90.0, 30.0))
                } else {
                    let left = card.center().x - CELL.x * cols as f32 / 2.0;
                    let center = pos2(
                        left + CELL.x * ((shown % cols) as f32 + 0.5),
                        card.top() + PAD + CELL.y * (shown / cols) as f32 + 62.0,
                    );
                    Rect::from_center_size(center, vec2(90.0, 34.0))
                };
                glass::trace::add("more", spot.center());
                if glass::capsule(ui, spot, &more, None, 14.0).clicked() {
                    self.open_panel(&ui.ctx().clone());
                }
            }
        }
        self.presets(ui, card, &timers);
        self.corner_marks(ui, card, pointer.is_some());
        self.widget_size(usable)
    }

    /// Top-left controls: minimise on hover, and muted alarms (clicking turns
    /// sound on). Drawn last, so a ring's wider click area does not lie over them.
    fn corner_marks(&mut self, ui: &mut Ui, card: Rect, hovering: bool) {
        if hovering {
            let corner = Rect::from_min_size(card.min + vec2(8.0, 8.0), Vec2::splat(22.0));
            if glass::icon(ui, corner, Icon::Minimise, "minimise", None).clicked() {
                self.minimise(true);
            }
        }
        if self.book.muted {
            // Fixed position clear of both the minimise button and ring 0's arc,
            // and aligned vertically with minimise's center y (card.min.y + 19).
            let corner = Rect::from_min_size(card.min + vec2(32.0, 10.0), Vec2::splat(18.0));
            if glass::icon(ui, corner, Icon::Muted, "muted", None).clicked() {
                self.book.muted = false;
            }
        }
    }

    /// Columns, rows and timers shown in the space `usable` offers.
    fn fit(&self, usable: Vec2, n: usize) -> (usize, usize, usize) {
        let room = usable - Vec2::splat(2.0 * MARGIN);
        let layout = self.book.settings.layout;
        let max_cols = match layout {
            Layout::List => room.x / LIST_W,
            _ => (room.x - 2.0 * PAD) / CELL.x,
        }
        .max(1.0) as usize;
        let max_rows = match layout {
            Layout::List => (room.y - BAR - LIST_TOP) / LIST_ROW,
            _ => (room.y - BAR - PAD) / CELL.y,
        };
        arrange(layout, n, max_cols, max_rows.max(1.0) as usize)
    }

    fn widget_size(&self, usable: Vec2) -> Vec2 {
        let n = self.book.timers.len();
        let layout = self.book.settings.layout;
        let card = if self.book.stopwatch_tab || n == 0 || (n == 1 && layout != Layout::List) {
            vec2(SMALL, SMALL)
        } else if layout == Layout::List {
            let (cols, rows, _) = self.fit(usable, n);
            vec2(LIST_W * cols as f32, LIST_TOP + LIST_ROW * rows as f32 + BAR)
        } else {
            let (cols, rows, _) = self.fit(usable, n);
            vec2((CELL.x * cols as f32 + 2.0 * PAD).max(SMALL), PAD + CELL.y * rows as f32 + BAR)
        };
        card + Vec2::splat(MARGIN * 2.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn cell(&mut self, ui: &mut Ui, t: &Timer, slot: usize, center: Pos2, radius: f32, pointer: Option<Pos2>, now: u64) {
        let (color, mark, left) = state_of(t, now);
        let time = format_countdown(t.remaining(now));
        let clicked = dial(ui, center, radius, left, color, &time, &title(t), mark, &format!("ring:{slot}")).clicked();
        let over = pointer.is_some_and(|p| Rect::from_center_size(center, Vec2::splat(radius * 2.0 + 24.0)).contains(p));
        let badge = Rect::from_center_size(center + vec2(radius * 0.93, -radius * 0.93), Vec2::splat(22.0));
        let solid = Some(theme::get().raised());
        if over && glass::icon(ui, badge, Icon::Close, &format!("delete:{slot}"), solid).clicked() {
            self.book.remove(t.id);
        } else if clicked {
            self.toggle(t.id, now);
        }
    }

    fn list_row(&mut self, ui: &mut Ui, t: &Timer, slot: usize, row: Rect, pointer: Option<Pos2>, now: u64) {
        let look = theme::get();
        let id = format!("ring:{slot}");
        let response = ui.interact(row, ui.scope_id().with(&id), Sense::click());
        let over = pointer.is_some_and(|p| row.contains(p));
        if over {
            ui.painter().rect_filled(row, 12, look.fill(14));
        }
        let (color, _, left) = state_of(t, now);
        let p = ui.painter();
        let ring = pos2(row.left() + 18.0, row.center().y);
        glass::ring(p, ring, 13.0, 4.0, left, color);
        glass::trace::add(&id, ring);
        let under = match t.phase {
            Phase::Paused { .. } => format!("Paused · {}", title(t)),
            Phase::Ready => format!("Ready · {}", title(t)),
            _ => title(t),
        };
        let time = format_countdown(t.remaining(now));
        let dsize = match time.len() { 0..=5 => 19.0, 6..=7 => 16.0, _ => 14.0 };
        let wide = glass::digits_width(p, &time, dsize);
        let start = row.right() - if over { 30.0 } else { 6.0 } - wide;
        let from = row.left() + 40.0;
        let name_room = start - 8.0 - from;
        if name_room >= 12.0 {
            glass::label(p, pos2(from, row.center().y), Align2::LEFT_CENTER, name_room, &under,
                FontId::proportional(13.0), look.muted());
        }
        glass::digits(p, pos2(start + wide / 2.0, row.center().y), &time, dsize, look.text());
        let cross = Rect::from_center_size(pos2(row.right() - 13.0, row.center().y), Vec2::splat(20.0));
        if over && glass::icon(ui, cross, Icon::Close, &format!("delete:{slot}"), None).clicked() {
            self.book.remove(t.id);
        } else if response.clicked() {
            self.toggle(t.id, now);
        }
    }

    /// 10m, 30m, 1h and one round button, centred along the bottom.
    fn presets(&mut self, ui: &mut Ui, card: Rect, timers: &[Timer]) {
        let gap = 6.0;
        let width = ((card.width() - 32.0 - 30.0 - 3.0 * gap) / 3.0).min(92.0);
        let mut x = card.center().x - (3.0 * width + 3.0 * gap + 30.0) / 2.0;
        let y = card.bottom() - 44.0;
        for (label, ms) in PRESETS {
            let rect = Rect::from_min_size(pos2(x, y), vec2(width, 30.0));
            // Only the idle ring has a "selected" length: the one it would start.
            let selected = timers.is_empty() && ms == PRESETS[0].1;
            if glass::capsule(ui, rect, label, selected.then_some(theme::get().accent), 12.0).clicked() {
                self.start_timer(ms);
            }
            x += width + gap;
        }
        let round = Rect::from_min_size(pos2(x, y), Vec2::splat(30.0));
        // With a single paused timer the round button resets it.
        let paused = match timers {
            [t] if matches!(t.phase, Phase::Paused { .. }) => Some(t.id),
            _ => None,
        };
        if let Some(id) = paused {
            if glass::icon(ui, round, Icon::Reset, "reset", None).clicked() {
                self.book.get_mut(id).into_iter().for_each(Timer::reset);
            }
        } else if glass::icon(ui, round, Icon::Plus, "add", None).clicked() {
            self.open_new(&ui.ctx().clone());
        }
    }

    fn stopwatch_widget(&mut self, ui: &mut Ui, card: Rect) {
        let look = theme::get();
        let now = store::now_ms();
        let sw = &self.book.stopwatch;
        let elapsed = sw.elapsed(now);
        let idle = !sw.running() && elapsed == 0 && sw.laps.is_empty();
        let center = pos2(card.center().x, card.top() + 70.0);
        // The ring fills once a minute.
        let left = if idle || (elapsed > 0 && elapsed % 60_000 == 0) {
            1.0
        } else {
            (elapsed % 60_000) as f32 / 60_000.0
        };
        let (under, mark) = if sw.running() {
            ("Stop", Mark::Pause)
        } else if idle {
            ("Start", Mark::Play)
        } else {
            ("Resume", Mark::Play)
        };
        let color = if sw.running() || idle { look.accent } else { look.paused() };
        let time = format_stopwatch(elapsed);
        let last = sw.laps.last().map(|&lap| format!("Lap {}  {}", sw.laps.len(), format_stopwatch(lap)));
        if dial(ui, center, 52.0, left, color, &time, under, mark, "ring:0").clicked() {
            self.book.stopwatch.toggle(now);
        }
        if let Some(last) = last {
            glass::label(ui.painter(), pos2(card.center().x, card.top() + 142.0), Align2::CENTER_CENTER,
                card.width() - 24.0, &last, FontId::proportional(11.5), look.muted());
        }
        let y = card.bottom() - 44.0;
        let half = vec2(80.0, 30.0);
        let lap = Rect::from_min_size(pos2(card.center().x - 83.0, y), half);
        let other = lap.translate(vec2(86.0, 0.0));
        let sw = &mut self.book.stopwatch;
        ui.add_enabled_ui(!idle, |ui| {
            let label = if sw.running() || idle { "Lap" } else { "Reset" };
            if glass::capsule(ui, lap, label, None, 12.5).clicked() {
                sw.lap_or_reset(now);
            }
        });
        // Timers keep running behind the stopwatch: say so, and go back to them.
        match self.book.timers.len() {
            0 => {
                if glass::capsule(ui, other, "Timers", None, 12.5).clicked() {
                    self.book.stopwatch_tab = false;
                }
            }
            n => {
                let label = if n == 1 { "1 timer".into() } else { format!("{n} timers") };
                if glass::capsule(ui, other, &label, None, 12.5).clicked() {
                    self.book.stopwatch_tab = false;
                }
            }
        }
    }

    /// The minimised strip: one line per timer, soonest first.
    pub fn mini(&mut self, ui: &mut Ui, card: Rect, usable: Vec2) -> Vec2 {
        if self.book.ringing().next().is_some() {
            return vec2(MINI_W, 16.0 + MINI_ROW) + Vec2::splat(MINI_MARGIN * 2.0);
        }
        let look = theme::get();
        let now = store::now_ms();
        let mut rows: Vec<(f32, Color32, String, String, bool)> = Vec::new();
        let mut timers = self.book.timers.clone();
        timers.sort_by_key(|t| (!t.ringing(), t.remaining(now)));
        let sw = &self.book.stopwatch;
        let sw_row = (sw.running() || sw.elapsed(now) > 0 || !sw.laps.is_empty()).then(|| {
            let elapsed = sw.elapsed(now);
            let left = if elapsed > 0 && elapsed % 60_000 == 0 {
                1.0
            } else {
                (elapsed % 60_000) as f32 / 60_000.0
            };
            let color = if sw.running() { look.accent } else { look.paused() };
            (left, color, format_stopwatch(elapsed), "Stopwatch".into(), sw.running())
        });
        for t in timers.iter().filter(|t| t.ringing()) {
            let (color, _, left) = state_of(t, now);
            rows.push((left, color, format_countdown(t.remaining(now)), title(t), true));
        }
        if let Some(row) = sw_row {
            rows.push(row);
        }
        for t in timers.iter().filter(|t| !t.ringing()) {
            let (color, _, left) = state_of(t, now);
            let live = matches!(t.phase, Phase::Running { .. });
            rows.push((left, color, format_countdown(t.remaining(now)), title(t), live));
        }
        let reserve = usize::from(self.book.muted);
        let fits = (((usable.y * 0.5 - 16.0) / MINI_ROW).max(1.0) as usize).saturating_sub(reserve).max(1);
        let shown = if rows.len() > fits { fits.saturating_sub(1) } else { rows.len() };
        let p = ui.painter();
        let row_at = |i: usize| card.top() + 8.0 + MINI_ROW * (i as f32 + 0.5);
        for (i, (left, color, time, name, live)) in rows.iter().take(shown).enumerate() {
            let y = row_at(i);
            glass::ring(p, pos2(card.left() + 18.0, y), 6.0, 2.5, *left, *color);
            let wide = glass::digits_width(p, time, 13.0);
            let ink = if *live { look.text() } else { look.muted() };
            glass::digits(p, pos2(card.left() + 32.0 + wide / 2.0, y), time, 13.0, ink);
            let name_room = card.right() - 12.0 - (card.left() + 32.0 + wide + 8.0);
            if name_room >= 12.0 {
                glass::label(p, pos2(card.right() - 12.0, y), Align2::RIGHT_CENTER, name_room, name,
                    FontId::proportional(11.0), look.muted());
            }
        }
        if shown < rows.len() {
            let text = format!("+{} more", rows.len() - shown);
            p.text(pos2(card.center().x, row_at(shown)), Align2::CENTER_CENTER, text, bold(11.0), look.muted());
        }
        if rows.is_empty() {
            let y = if self.book.muted { row_at(0) } else { card.center().y };
            p.text(pos2(card.center().x, y), Align2::CENTER_CENTER, "SumTimer", bold(12.0), look.muted());
        }
        glass::trace::add("mini", card.center());
        let mut lines = (shown + usize::from(shown < rows.len())).max(1);
        if self.book.muted {
            let y = row_at(lines);
            glass::trace::add("muted", pos2(card.center().x, y));
            let rect = Rect::from_center_size(pos2(card.center().x, y), vec2(80.0, MINI_ROW));
            let resp = ui.interact(rect, ui.scope_id().with("mini_unmute"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Unmute"));
            let ink = if resp.hovered() { look.text() } else { look.red_text() };
            ui.painter().text(pos2(card.center().x, y), Align2::CENTER_CENTER, "Sound off", bold(11.0), ink);
            if resp.clicked() {
                self.book.muted = false;
            }
            lines += 1;
        }
        let width = if rows.is_empty() { 110.0 } else { MINI_W };
        vec2(width, 16.0 + MINI_ROW * lines as f32) + Vec2::splat(MINI_MARGIN * 2.0)
    }
}
