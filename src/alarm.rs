//! The full-screen "Time's up" card, and the dimming of other monitors.

use crate::app::{App, screen_at};
use crate::glass::{self, Backdrop, bold};
use crate::theme;
use eframe::egui;
use std::time::Instant;
use egui::{Color32, Key, Rect, UiBuilder, ViewportCommand, ViewportId, vec2};
use sumtimer::core::*;
use sumtimer::store;

const SNOOZE_MS: u64 = 300_000;
const WIDTH: f32 = 420.0;
const SIDE: f32 = 24.0;

fn window(title: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id("sumtimer")
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
}

impl App {
    pub fn alarm_card(&mut self, ctx: &egui::Context) {
        let now = store::now_ms();
        let ringing: Vec<(u64, String, String, u64, bool)> = self
            .book
            .ringing()
            .map(|t| {
                let late = match t.phase {
                    Phase::Ringing { since } => now.saturating_sub(since) / 60_000,
                    _ => 0,
                };
                // A name cleared in the panel still needs something to show.
                let name = if t.name.trim().is_empty() { describe(t.duration) } else { t.name.clone() };
                let age = match late {
                    0 => String::new(),
                    1..60 => format!("{late} min ago"),
                    _ => format!("{} h ago", late / 60),
                };
                (t.id, name, age, t.duration, t.repeat)
            })
            .collect();
        if ringing.is_empty() {
            self.ringing_since = None;
            self.ringing_ids.clear();
            return;
        }
        let ids: Vec<u64> = ringing.iter().map(|(id, ..)| *id).collect();
        let appeared = self.ringing_since.is_none();
        // A new alarm moves the buttons, so they wait again.
        if appeared || ids.iter().any(|id| !self.ringing_ids.contains(id)) {
            self.ringing_since = Some(Instant::now());
        }
        self.ringing_ids = ids;
        // A key or click already on its way must not dismiss what just appeared.
        let held = self.ringing_since.map_or(0, |since| since.elapsed().as_millis());
        let (ready, armed) = (held > 600, held > 1200);
        // The alarm is never see-through.
        theme::set(theme::Palette { solid: 1.0, ..theme::get() });
        let here = ctx.input(|i| i.viewport().outer_rect).map(|r| screen_at(&self.screens, r.center(), self.monitor));
        // A window is put on a monitor by its number: asking for a position is
        // not enough, the window manager picks its own.
        let mine = here
            .and_then(|h| self.screens.iter().position(|s| *s == h))
            .or_else(|| (!self.screens.is_empty()).then_some(self.primary.min(self.screens.len() - 1)));
        let mut dismiss_all = false;
        let mute_pressed = |ui: &egui::Ui| {
            ui.input(|i| {
                i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::M, pressed: true, repeat: false, .. }))
            })
        };
        for i in 0..self.screens.len() {
            if mine.is_some_and(|m| m != i) {
                let builder = window("Time's up (other screen)").with_fullscreen(true).with_monitor(i);
                ctx.show_viewport_immediate(ViewportId::from_hash_of(("dim", i)), builder, |ui, _| {
                    ui.painter().rect_filled(ui.max_rect(), 0, Color32::from_black_alpha(150));
                    if armed && ui.input(|inp| inp.key_pressed(Key::Escape)) {
                        dismiss_all = true;
                    }
                    if mute_pressed(ui) {
                        self.book.muted = !self.book.muted;
                    }
                    if ui.input(|inp| inp.viewport().close_requested()) {
                        if armed {
                            dismiss_all = true;
                        } else {
                            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
                        }
                    }
                });
            }
        }
        let mut builder = window("Time's up").with_fullscreen(true);
        if let Some(i) = mine {
            builder = builder.with_monitor(i);
        }
        ctx.show_viewport_immediate(ViewportId::from_hash_of("alarm"), builder, |ui, _| {
            // Keyboard focus, so Esc works without clicking first (throttled while waiting).
            let need_focus = appeared
                || (!armed
                    && !ui.input(|i| i.focused)
                    && self.last_focus.is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(250)));
            if need_focus {
                self.last_focus = Some(Instant::now());
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            }
            let look = theme::get();
            let screen = ui.max_rect();
            ui.painter().rect_filled(screen, 0, Color32::from_black_alpha(150));
            let height = self.alarm_height.min(screen.height() - 32.0);
            let card = Rect::from_center_size(screen.center(), vec2(WIDTH, height));
            glass::shadow(ui.painter(), card, 32);
            let backdrop = Backdrop {
                texture: self.wallpaper.as_ref(),
                window: egui::Pos2::ZERO,
                monitor: screen.size(),
                native: false,
            };
            glass::panel(ui.painter(), card, 32, &backdrop);
            let inner = Rect::from_min_size(card.min + vec2(SIDE, SIDE), vec2(WIDTH - 2.0 * SIDE, 4000.0));
            let used = ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("Time's up").font(bold(30.0)));
                    let silent = if self.book.muted || self.book.settings.volume == 0 {
                        Some("Sound is off")
                    } else {
                        self.alarm.broken().then_some("No sound: no audio player could play")
                    };
                    if let Some(why) = silent {
                        ui.label(egui::RichText::new(why).font(bold(13.0)).color(theme::get().red_text()));
                    }
                });
                // Room for the title, "Dismiss all" and the margins.
                let list = (screen.height() - 170.0).max(120.0);
                egui::ScrollArea::vertical().max_height(list).auto_shrink([false, true]).show(ui, |ui| {
                    for (id, name, age, duration, repeat) in &ringing {
                        ui.add_space(4.0);
                        ui.vertical_centered(|ui| {
                            let shown = if *repeat { format!("{name} · repeats") } else { name.clone() };
                            let text = egui::RichText::new(shown).size(19.0).color(look.muted());
                            ui.add(egui::Label::new(text).truncate());
                            if !age.is_empty() {
                                ui.label(egui::RichText::new(age).size(12.0).color(look.muted()));
                            }
                        });
                        ui.horizontal(|ui| {
                            let size = vec2((ui.available_width() - 16.0) / 3.0, 40.0);
                            if glass::pill(ui, "Dismiss", size, Some(look.accent), 14.0).clicked() && ready {
                                self.book.dismiss(*id, now);
                            }
                            if glass::pill(ui, "+5 min", size, None, 14.0).clicked() && ready {
                                self.book.get_mut(*id).into_iter().for_each(|t| t.add(SNOOZE_MS, now));
                            }
                            // A repeating timer starts over on Dismiss, so it
                            // needs a way to end here.
                            if *repeat {
                                if glass::pill(ui, "Stop repeating", size, None, 12.5).clicked() && ready {
                                    self.book.get_mut(*id).into_iter().for_each(|t| t.repeat = false);
                                    self.book.dismiss(*id, now);
                                }
                            } else {
                                let again = format!("Repeat {}", format_countdown(*duration));
                                if glass::pill(ui, &again, size, None, 12.5).clicked() && ready {
                                    self.book.get_mut(*id).into_iter().for_each(|t| t.restart(now));
                                }
                            }
                        });
                    }
                });
                // One timer needs no "Dismiss all" under it.
                let all = (ringing.len() > 1).then(|| {
                    ui.add_space(6.0);
                    glass::pill(ui, "Dismiss all   (Esc)", vec2(ui.available_width(), 32.0), None, 12.5)
                });
                let escape = armed && ui.input(|i| i.key_pressed(Key::Escape));
                if mute_pressed(ui) {
                    self.book.muted = !self.book.muted;
                }
                if all.is_some_and(|r| r.clicked() && ready) || escape || dismiss_all {
                    for (id, ..) in &ringing {
                        self.book.dismiss(*id, now);
                    }
                }
            });
            // The card is drawn before its content, so it takes the new height
            // on the next frame.
            let wanted = used.response.rect.height() + 2.0 * SIDE;
            if (wanted - self.alarm_height).abs() > 0.5 {
                self.alarm_height = wanted;
                ui.ctx().request_repaint();
            }
            glass::trace::add("card:min", card.min);
            glass::trace::add("card:max", card.max);
            glass::trace::flush("alarm", ui.ctx().pixels_per_point());
            // Closing the card counts as dismissing it.
            if ui.input(|i| i.viewport().close_requested()) {
                if armed {
                    for (id, ..) in &ringing {
                        self.book.dismiss(*id, now);
                    }
                } else {
                    ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
                }
            }
        });
    }
}
