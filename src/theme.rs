//! Colours. The current palette is set once per frame and read by the drawing
//! code, which all runs on the one UI thread.

use egui::Color32;
use std::cell::Cell;

/// Accent choices: orange first.
pub const SWATCHES: [(&str, Color32); 8] = [
    ("Orange", Color32::from_rgb(242, 154, 46)),
    ("Blue", Color32::from_rgb(10, 122, 245)),
    ("Green", Color32::from_rgb(86, 148, 110)),
    ("Pink", Color32::from_rgb(236, 64, 112)),
    ("Purple", Color32::from_rgb(160, 90, 220)),
    ("Red", Color32::from_rgb(192, 96, 90)),
    ("Yellow", Color32::from_rgb(214, 162, 0)),
    ("Grey", Color32::from_rgb(130, 130, 138)),
];

/// Start and stop colours are muted, so they do not glare on the dark glass.
pub const GREEN: Color32 = Color32::from_rgb(78, 136, 102);
pub const RED: Color32 = Color32::from_rgb(178, 88, 84);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub dark: bool,
    pub accent: Color32,
    /// 0..=1: how solid the glass is.
    pub solid: f32,
}

thread_local! {
    static CURRENT: Cell<Palette> = const {
        Cell::new(Palette { dark: true, accent: SWATCHES[0].1, solid: 1.0 })
    };
}

pub fn set(p: Palette) {
    CURRENT.set(p);
}

pub fn get() -> Palette {
    CURRENT.get()
}

/// Lettering on a filled button: dark on the light colours, white on the rest.
pub fn on(fill: Color32) -> Color32 {
    let linear = |v: u8| (f32::from(v) / 255.0).powf(2.2);
    let light = 0.2126 * linear(fill.r()) + 0.7152 * linear(fill.g()) + 0.0722 * linear(fill.b());
    if light > 0.3 { Color32::from_rgb(30, 26, 20) } else { Color32::WHITE }
}

/// The accent for a swatch. Grey is lighter or darker than the grey of a paused
/// ring, so the two cannot be mistaken.
pub fn accent(index: u8, dark: bool) -> Color32 {
    let (name, color) = SWATCHES[usize::from(index) % SWATCHES.len()];
    match (name, dark) {
        ("Grey", true) => Color32::from_rgb(196, 200, 212),
        ("Grey", false) => Color32::from_rgb(92, 96, 110),
        ("Yellow", false) => Color32::from_rgb(168, 122, 0),
        _ => color,
    }
}

impl Palette {
    /// Red and green as small lettering, which needs more contrast than a fill.
    pub fn red_text(&self) -> Color32 {
        if self.dark { Color32::from_rgb(222, 146, 140) } else { Color32::from_rgb(158, 66, 62) }
    }
    pub fn green_text(&self) -> Color32 {
        if self.dark { Color32::from_rgb(134, 192, 160) } else { Color32::from_rgb(50, 106, 76) }
    }
    /// Short messages: the accent on dark glass, plain text on light.
    pub fn notice(&self) -> Color32 {
        if self.dark { self.accent } else { self.text() }
    }
    pub fn text(&self) -> Color32 {
        if self.dark { Color32::from_rgb(244, 244, 244) } else { Color32::from_rgb(30, 30, 34) }
    }
    /// Secondary text.
    pub fn muted(&self) -> Color32 {
        if self.dark { Color32::from_rgb(170, 170, 176) } else { Color32::from_rgb(92, 92, 98) }
    }
    /// Translucent fill over the glass: buttons, tracks and separators.
    pub fn fill(&self, alpha: u8) -> Color32 {
        if self.dark {
            Color32::from_white_alpha(alpha)
        } else {
            Color32::from_black_alpha((f32::from(alpha) * 0.7) as u8)
        }
    }
    pub fn glass(&self, alpha: u8) -> Color32 {
        let (r, g, b) = if self.dark { (34, 34, 37) } else { (244, 244, 247) };
        Color32::from_rgba_unmultiplied(r, g, b, (f32::from(alpha) * self.solid) as u8)
    }
    /// A paused ring: opaque, so its round ends do not double up.
    pub fn paused(&self) -> Color32 {
        if self.dark { Color32::from_rgb(128, 128, 134) } else { Color32::from_rgb(150, 150, 156) }
    }
    /// The raised part of a segmented control.
    pub fn raised(&self) -> Color32 {
        if self.dark { Color32::from_rgb(99, 99, 104) } else { Color32::WHITE }
    }
}
