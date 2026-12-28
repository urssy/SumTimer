//! The widget's look: a frosted tile, rings, capsules,
//! switches and fonts.

use crate::theme;
use eframe::egui;
use egui::epaint::{RectShape, Shadow};
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2,
};
use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use sumtimer::core::DEFAULT_FONT;

static FONT_GEN: AtomicU64 = AtomicU64::new(0);
static CHOSEN_OK: AtomicBool = AtomicBool::new(true);

pub fn chosen_font_ok() -> bool {
    CHOSEN_OK.load(Ordering::Relaxed)
}

/// The heavier weight of the chosen font.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn system_fonts() -> &'static fontdb::Database {
    static DB: OnceLock<fontdb::Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    })
}

/// Fonts the settings page offers: the built-in one, then everything installed.
pub fn families() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = system_fonts()
            .faces()
            .filter_map(|f| Some(f.families.first()?.0.clone()))
            // Picture and symbol fonts cannot show names or times.
            .filter(|n| !["Emoji", "Symbol", "Dingbat"].iter().any(|bad| n.contains(bad)) && n != DEFAULT_FONT)
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
        names.insert(0, DEFAULT_FONT.into());
        names
    })
}

fn system_face(family: &str, weight: fontdb::Weight) -> Option<egui::FontData> {
    let query = fontdb::Query { families: &[fontdb::Family::Name(family)], weight, ..Default::default() };
    let db = system_fonts();
    let id = db.query(&query)?;
    let (bytes, index) = db.with_face_data(id, |data, index| (data.to_vec(), index))?;
    // egui stops the program on a font it cannot read, so check first.
    skrifa::FontRef::from_index(&bytes, index).ok()?;
    let mut data = egui::FontData::from_owned(bytes);
    data.index = index;
    // A variable font holds every weight in one file; static ones ignore this.
    data.tweak.coords.push(b"wght", f32::from(weight.0));
    Some(data)
}

/// Scripts Inter cannot draw, with the fonts systems commonly carry for them.
const SCRIPTS: [(u32, u32, &[&str]); 13] = [
    (0x0590, 0x05FF, &["Noto Sans Hebrew", "DejaVu Sans", "Segoe UI"]),
    (0x0600, 0x06FF, &["Noto Sans Arabic", "DejaVu Sans", "Segoe UI"]),
    (0x0900, 0x097F, &["Noto Sans Devanagari", "Nirmala UI", "Lohit Devanagari"]),
    (0x0980, 0x09FF, &["Noto Sans Bengali", "Nirmala UI"]),
    (0x0A00, 0x0A7F, &["Noto Sans Gurmukhi", "Nirmala UI"]),
    (0x0A80, 0x0AFF, &["Noto Sans Gujarati", "Nirmala UI"]),
    (0x0B80, 0x0BFF, &["Noto Sans Tamil", "Nirmala UI"]),
    (0x0C00, 0x0C7F, &["Noto Sans Telugu", "Nirmala UI"]),
    (0x0C80, 0x0CFF, &["Noto Sans Kannada", "Nirmala UI"]),
    (0x0D00, 0x0D7F, &["Noto Sans Malayalam", "Nirmala UI"]),
    (0x0E00, 0x0E7F, &["Noto Sans Thai", "Leelawadee UI"]),
    (0x3000, 0x9FFF, &["Noto Sans CJK SC", "Noto Sans CJK JP", "Noto Sans CJK TC", "Noto Sans JP", "Microsoft YaHei", "Yu Gothic", "WenQuanYi Zen Hei"]),
    (0xAC00, 0xD7AF, &["Noto Sans CJK KR", "Malgun Gothic"]),
];

/// Which of those scripts `text` uses, one bit each.
pub fn scripts(text: &str) -> u16 {
    text.chars().fold(0, |found, c| {
        let at = SCRIPTS.iter().position(|&(from, to, _)| (from..=to).contains(&u32::from(c)));
        found | at.map_or(0, |i| 1 << i)
    })
}

/// Inter is built in. A chosen system font goes in front of it, and Inter fills
/// any missing letters. The toolkit's own fonts are left out, so emoji and
/// other symbols are borrowed from a common system font.
pub fn install_fonts(ctx: &egui::Context, family: &str, wanted: u16) {
    let mut fonts = egui::FontDefinitions::empty();
    let medium = egui::FontData::from_static(include_bytes!("../assets/Inter-Medium.ttf"));
    let semibold = egui::FontData::from_static(include_bytes!("../assets/Inter-SemiBold.ttf"));
    fonts.font_data.insert("medium".into(), medium.into());
    fonts.font_data.insert("semibold".into(), semibold.into());
    let mut regular = vec!["medium".to_owned()];
    let mut heavy = vec!["semibold".to_owned()];
    let symbols = ["DejaVu Sans", "Segoe UI Symbol"];
    if let Some(data) = symbols.iter().find_map(|name| system_face(name, fontdb::Weight::NORMAL)) {
        fonts.font_data.insert("symbols".into(), data.into());
        regular.push("symbols".into());
        heavy.push("symbols".into());
    }
    for (i, (_, _, names)) in SCRIPTS.iter().enumerate() {
        if wanted & (1 << i) == 0 {
            continue;
        }
        if let Some(data) = names.iter().find_map(|name| system_face(name, fontdb::Weight::NORMAL)) {
            let key = format!("script-{i}");
            fonts.font_data.insert(key.clone(), data.into());
            regular.push(key.clone());
            heavy.push(key);
        }
    }
    let mut chosen_loaded = true;
    if family != DEFAULT_FONT {
        chosen_loaded = false;
        for (list, weight, key) in [
            (&mut regular, fontdb::Weight::MEDIUM, "chosen"),
            (&mut heavy, fontdb::Weight::SEMIBOLD, "chosen-bold"),
        ] {
            if let Some(data) = system_face(family, weight) {
                fonts.font_data.insert(key.into(), data.into());
                list.insert(0, key.into());
                chosen_loaded = true;
            }
        }
    }
    CHOSEN_OK.store(chosen_loaded, Ordering::Relaxed);
    FONT_GEN.fetch_add(1, Ordering::Relaxed);
    fonts.families.insert(FontFamily::Monospace, regular.clone());
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("semibold".into()), heavy);
    ctx.set_fonts(fonts);
}

/// With `SUMTIMER_TRACE=<file>`, the screen tests learn where controls are.
pub mod trace {
    use std::sync::Mutex;
    static LINES: Mutex<Vec<(String, f32, f32)>> = Mutex::new(Vec::new());

    fn file() -> Option<std::ffi::OsString> {
        std::env::var_os("SUMTIMER_TRACE")
    }
    pub fn add(label: &str, at: egui::Pos2) {
        if file().is_some() && let Ok(mut lines) = LINES.lock() {
            lines.push((label.into(), at.x, at.y));
        }
    }
    /// Writes what was added since the last call, in screen pixels relative to
    /// the window, as `<file>.<window>`.
    pub fn flush(window: &str, pixels_per_point: f32) {
        let Some(path) = file() else { return };
        let Ok(mut lines) = LINES.lock() else { return };
        let text: Vec<String> = lines
            .drain(..)
            .map(|(label, x, y)| format!("{label}\t{}\t{}", x * pixels_per_point, y * pixels_per_point))
            .collect();
        let mut path = path;
        path.push(format!(".{window}"));
        let _ = std::fs::write(path, text.join("\n"));
    }
}

/// Where the window sits on its monitor, to line the wallpaper up with it.
pub struct Backdrop<'a> {
    pub texture: Option<&'a TextureHandle>,
    pub window: Pos2,
    pub monitor: Vec2,
    /// The OS already blurs behind the window; only add a light tint.
    pub native: bool,
}

pub fn panel(painter: &Painter, rect: Rect, radius: u8, backdrop: &Backdrop) {
    let look = theme::get();
    let r = CornerRadius::same(radius);
    match backdrop.texture {
        Some(texture) if !backdrop.native => {
            // Same "zoom" fit the desktop uses for the wallpaper.
            let image = texture.resolution_vec2();
            let monitor = backdrop.monitor;
            if image.x <= 0.0 || image.y <= 0.0 || monitor.x <= 0.0 || monitor.y <= 0.0 {
                painter.rect_filled(rect, r, look.glass(242));
            } else {
                let scale = (monitor.x / image.x).max(monitor.y / image.y);
                let offset = (image * scale - monitor) / 2.0;
                let at = |p: Pos2| {
                    let x = (backdrop.window.x + p.x).clamp(0.0, monitor.x);
                    let y = (backdrop.window.y + p.y).clamp(0.0, monitor.y);
                    pos2((x + offset.x) / (image.x * scale), (y + offset.y) / (image.y * scale))
                };
                let uv = Rect::from_min_max(at(rect.min), at(rect.max));
                let shade = Color32::from_white_alpha((255.0 * look.solid) as u8);
                painter.add(RectShape::filled(rect, r, shade).with_texture(texture.id(), uv));
                painter.rect_filled(rect, r, look.glass(if look.dark { 214 } else { 200 }));
            }
        }
        _ => {
            painter.rect_filled(rect, r, look.glass(if backdrop.native { 150 } else { 242 }));
        }
    }
    // The thin lit rim.
    painter.rect_stroke(rect, r, Stroke::new(1.0, look.fill(40)), StrokeKind::Inside);
}

pub fn shadow(painter: &Painter, rect: Rect, radius: u8) {
    let solid = theme::get().solid;
    let alpha = (90.0 * solid * solid) as u8;
    let shadow = Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(alpha) };
    painter.add(shadow.as_shape(rect, CornerRadius::same(radius)));
}

/// A progress ring: `left` of it (0..=1) is still to go, clockwise from the top.
/// Track and arc are drawn as paths so they share one centre line.
pub fn ring(painter: &Painter, center: Pos2, radius: f32, width: f32, left: f32, color: Color32) {
    let circle = |fraction: f32, steps: u16| -> Vec<Pos2> {
        (0..=steps)
            .map(|i| {
                let turn = fraction * f32::from(i) / f32::from(steps);
                let a = std::f32::consts::TAU * turn - std::f32::consts::FRAC_PI_2;
                center + radius * vec2(a.cos(), a.sin())
            })
            .collect()
    };
    let closed = |color: Color32| {
        let mut points = circle(1.0, 120);
        points.pop();
        painter.add(egui::Shape::closed_line(points, Stroke::new(width, color)));
    };
    if left >= 0.999 {
        return closed(color);
    }
    closed(theme::get().fill(32));
    let steps = (left * 120.0).ceil() as u16;
    if steps == 0 {
        return;
    }
    let points = circle(left, steps);
    for end in [points[0], points[points.len() - 1]] {
        painter.circle_filled(end, width / 2.0, color);
    }
    painter.add(egui::Shape::line(points, Stroke::new(width, color)));
}

fn button_fill(response: &Response, color: Option<Color32>) -> Color32 {
    let enabled = response.enabled();
    let lift = if !enabled {
        0
    } else if response.is_pointer_button_down_on() {
        40
    } else if response.hovered() || response.has_focus() {
        18
    } else {
        0
    };
    match color {
        Some(c) if c == Color32::WHITE && lift > 0 => c.lerp_to_gamma(Color32::from_gray(208), f32::from(lift) / 180.0),
        Some(c) => c.lerp_to_gamma(Color32::WHITE, f32::from(lift) / 255.0),
        None => theme::get().fill(if enabled { 24 + lift } else { 12 }),
    }
}

fn describe(ui: &Ui, response: &Response, name: &str) {
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
}

fn at(ui: &mut Ui, rect: Rect, name: &str) -> Response {
    let id = ui.scope_id().with((name, rect.min.x as i32, rect.min.y as i32));
    ui.interact(rect, id, Sense::click())
}

/// A flat capsule button in `rect`. `color` of None is the quiet grey fill.
pub fn capsule(ui: &mut Ui, rect: Rect, label_text: &str, color: Option<Color32>, font: f32) -> Response {
    let look = theme::get();
    let response = at(ui, rect, label_text);
    let r = CornerRadius::same((rect.height() / 2.0).min(127.0) as u8);
    ui.painter().rect_filled(rect, r, button_fill(&response, color));
    let text = if !ui.is_enabled() {
        look.fill(130)
    } else if let Some(fill) = color {
        theme::on(fill)
    } else {
        look.text()
    };
    label(ui.painter(), rect.center(), Align2::CENTER_CENTER, (rect.width() - 8.0).max(8.0), label_text, bold(font), text);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, r, Stroke::new(1.5, look.text()), StrokeKind::Inside);
    }
    trace::add(label_text, rect.center());
    describe(ui, &response, label_text);
    response
}

/// A capsule placed by the layout instead of at a fixed spot.
pub fn pill(ui: &mut Ui, label: &str, size: Vec2, color: Option<Color32>, font: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    capsule(ui, rect, label, color, font)
}

/// A segmented control: one track, with the chosen part raised inside it.
/// Returns the part clicked.
pub fn segmented(ui: &mut Ui, width: f32, labels: &[&str], chosen: usize) -> Option<usize> {
    let look = theme::get();
    let (track, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    ui.painter().rect_filled(track, 14, look.fill(18));
    let part = (track.width() - 4.0) / labels.len() as f32;
    let mut clicked = None;
    for (i, text) in labels.iter().enumerate() {
        let min = track.min + vec2(2.0 + part * i as f32, 2.0);
        let rect = Rect::from_min_size(min, vec2(part, track.height() - 4.0));
        let response = at(ui, rect, text);
        if i == chosen {
            ui.painter().rect_filled(rect, 12, look.raised());
        } else if response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 12, look.fill(32));
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 12, look.fill(18));
        }
        if response.has_focus() {
            ui.painter().rect_stroke(rect, 12, Stroke::new(1.5, look.accent), StrokeKind::Inside);
        }
        let color = if i == chosen { look.text() } else { look.muted() };
        label(ui.painter(), rect.center(), Align2::CENTER_CENTER, (rect.width() - 6.0).max(8.0), text, bold(12.0), color);
        trace::add(text, rect.center());
        describe(ui, &response, text);
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// An on/off switch, right-aligned in `row`. Returns true when flipped.
pub fn switch(ui: &mut Ui, row: Rect, name: &str, on: bool) -> bool {
    let look = theme::get();
    let rect = Rect::from_min_size(pos2(row.right() - 38.0, row.center().y - 11.0), vec2(38.0, 22.0));
    let response = at(ui, rect, name);
    let fill = if on {
        look.accent
    } else if look.dark {
        look.fill(if response.hovered() || response.has_focus() { 68 } else { 50 })
    } else {
        look.fill(if response.hovered() || response.has_focus() { 82 } else { 64 })
    };
    ui.painter().rect_filled(rect, 11, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 11, Stroke::new(1.5, look.text()), StrokeKind::Inside);
    }
    let x = if on { rect.right() - 11.0 } else { rect.left() + 11.0 };
    let knob = if on { theme::on(fill) } else { Color32::WHITE };
    ui.painter().circle_filled(pos2(x, rect.center().y), 9.0, knob);
    trace::add(name, rect.center());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name));
    response.clicked()
}

#[derive(Clone, Copy)]
pub enum Icon {
    Close,
    Plus,
    Minus,
    Reset,
    Repeat,
    /// Shrink into the corner.
    Minimise,
    /// A speaker, crossed out.
    Muted,
}

/// A round button with a drawn icon, so no symbol font is needed. `color` fills
/// it, for switched-on toggles and for buttons that sit on top of a ring.
pub fn icon(ui: &mut Ui, rect: Rect, icon: Icon, name: &str, color: Option<Color32>) -> Response {
    let look = theme::get();
    let response = at(ui, rect, name);
    let c = rect.center();
    let u = rect.width() * 0.17;
    trace::add(name, c);
    describe(ui, &response, name);
    let p = ui.painter();
    p.circle_filled(c, rect.width() / 2.0, button_fill(&response, color));
    let ink = if !ui.is_enabled() {
        look.fill(110)
    } else if let Some(fill) = color {
        theme::on(fill)
    } else {
        look.text()
    };
    let pen = Stroke::new(1.6, ink);
    let line = |a: Vec2, b: Vec2| {
        p.line_segment([c + a * u, c + b * u], pen);
    };
    let arc = |from: f32, sweep: f32| {
        let points = (0..=20u8)
            .map(|i| {
                let a = from + sweep * f32::from(i) / 20.0;
                c + vec2(a.cos(), a.sin()) * u * 1.35
            })
            .collect();
        p.add(egui::Shape::line(points, pen));
    };
    // An arrow head at `angle` on the arc, pointing against its direction.
    let head = |angle: f32| {
        let tip = c + vec2(angle.cos(), angle.sin()) * u * 1.35;
        let along = vec2(angle.sin(), -angle.cos()) * u * 0.8;
        let across = vec2(angle.cos(), angle.sin()) * u * 0.7;
        p.line_segment([tip, tip - along + across], pen);
        p.line_segment([tip, tip - along - across], pen);
    };
    match icon {
        Icon::Close => {
            line(vec2(-0.9, -0.9), vec2(0.9, 0.9));
            line(vec2(-0.9, 0.9), vec2(0.9, -0.9));
        }
        Icon::Plus => {
            line(vec2(-1.2, 0.0), vec2(1.2, 0.0));
            line(vec2(0.0, -1.2), vec2(0.0, 1.2));
        }
        Icon::Minus => line(vec2(-1.2, 0.0), vec2(1.2, 0.0)),
        Icon::Reset => {
            arc(-1.2, 4.9);
            head(-1.2);
        }
        Icon::Repeat => {
            arc(-2.7, 2.5);
            head(-2.7);
            arc(0.44, 2.5);
            head(0.44);
        }
        Icon::Muted => {
            let body = [(-1.4, -0.5), (-0.7, -0.5), (0.1, -1.2), (0.1, 1.2), (-0.7, 0.5), (-1.4, 0.5), (-1.4, -0.5)];
            for pair in body.windows(2) {
                line(vec2(pair[0].0, pair[0].1), vec2(pair[1].0, pair[1].1));
            }
            line(vec2(0.65, -0.55), vec2(1.55, 0.55));
            line(vec2(0.65, 0.55), vec2(1.55, -0.55));
        }
        Icon::Minimise => {
            line(vec2(-1.0, -1.0), vec2(1.0, 1.0));
            line(vec2(1.0, -0.2), vec2(1.0, 1.0));
            line(vec2(-0.2, 1.0), vec2(1.0, 1.0));
        }
    }
    response
}

/// Width of the equal cells `digits` puts its characters in (cached per font & size).
fn digit_cell(painter: &Painter, font: &FontId) -> f32 {
    type CellCache = Vec<((u64, u32, u32), f32)>;
    thread_local! {
        static CACHE: RefCell<CellCache> = const { RefCell::new(Vec::new()) };
    }
    let key = (FONT_GEN.load(Ordering::Relaxed), font.size.to_bits(), painter.pixels_per_point().to_bits());
    if let Some((_, w)) = CACHE.with(|c| c.borrow().iter().find(|e| e.0 == key).copied()) {
        return w;
    }
    let measure = |c: char| painter.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE).size().x;
    // Slightly tighter than the widest digit, so the time reads as one number.
    let w = ('0'..='9').map(measure).fold(0.0, f32::max) * 0.93;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|e| e.0.0 == key.0);
        c.push((key, w));
    });
    w
}

/// How wide `digits` draws `text`.
pub fn digits_width(painter: &Painter, text: &str, size: f32) -> f32 {
    let cell = digit_cell(painter, &bold(size));
    text.chars().map(|c| if c.is_ascii_digit() { cell } else { cell * 0.44 }).sum()
}

/// Digits in equal cells, so a running time does not jitter.
pub fn digits(painter: &Painter, center: Pos2, text: &str, size: f32, color: Color32) {
    trace::add(&format!("digits:{text}"), center);
    let font = bold(size);
    let cell = digit_cell(painter, &font);
    let width = |c: char| if c.is_ascii_digit() { cell } else { cell * 0.44 };
    let mut x = center.x - text.chars().map(width).sum::<f32>() / 2.0;
    for c in text.chars() {
        painter.text(pos2(x + width(c) / 2.0, center.y), Align2::CENTER_CENTER, c, font.clone(), color);
        x += width(c);
    }
}

/// One line of text, cut off with "…" past `max` wide, placed by `align`.
pub fn label(painter: &Painter, at: Pos2, align: Align2, max: f32, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max);
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(at, galley.size());
    painter.galley(rect.min, galley, color);
}
