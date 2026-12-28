//! The taskbar (tray) icon. A click asks for a new named timer; its menu has
//! the quick timers. On desktops without a tray the app runs without one.

use std::sync::mpsc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    /// Open the panel with the name box ready.
    New,
    Start(u64),
    Minimise,
    Settings,
    Quit,
}

#[cfg(target_os = "windows")]
const SIZE: u32 = 44;

/// A timer ring with a hand, in the accent orange, as RGBA pixels.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let c = (size as f32 - 1.0) / 2.0;
    // Drawn on a 44 pixel grid, scaled to the size asked for.
    let unit = 44.0 / size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = ((x as f32 - c) * unit, (y as f32 - c) * unit);
            let r = dx.hypot(dy);
            let ring = 2.7 - (r - 17.0).abs();
            let hand = 2.6 - dx.abs().max((dy + 5.0).abs() - 6.0);
            let alpha = (ring.max(hand) / unit).clamp(0.0, 1.0);
            out.extend([242, 154, 46, (alpha * 255.0) as u8]);
        }
    }
    out
}

const MENU: [(&str, Option<Action>); 9] = [
    ("New timer…", Some(Action::New)),
    ("", None),
    ("10 minutes", Some(Action::Start(600_000))),
    ("30 minutes", Some(Action::Start(1_800_000))),
    ("1 hour", Some(Action::Start(3_600_000))),
    ("", None),
    ("Minimise or restore", Some(Action::Minimise)),
    ("Settings…", Some(Action::Settings)),
    ("Quit", Some(Action::Quit)),
];

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};

    struct Item {
        send: mpsc::Sender<Action>,
        wake: egui::Context,
    }

    impl Item {
        fn ask(&self, action: Action) {
            let _ = self.send.send(action);
            self.wake.request_repaint();
        }
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "sumtimer".into()
        }
        fn title(&self) -> String {
            "SumTimer".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            // The protocol wants alpha first.
            [22, 44, 88]
                .map(|size| {
                    let data = icon_rgba(size).as_chunks::<4>().0.iter().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
                    ksni::Icon { width: size as i32, height: size as i32, data }
                })
                .into()
        }
        fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
            self.ask(Action::New);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            MENU.iter()
                .map(|&(label, action)| match action {
                    Some(action) => ksni::menu::StandardItem {
                        label: label.into(),
                        activate: Box::new(move |item: &mut Item, _| item.ask(action)),
                        ..Default::default()
                    }
                    .into(),
                    None => ksni::MenuItem::Separator,
                })
                .collect()
        }
    }

    pub struct Tray(Handle<Item>);

    pub fn show(send: mpsc::Sender<Action>, wake: egui::Context) -> Option<Tray> {
        // At login the tray host may start after us: register when it appears.
        match (Item { send, wake }).assume_sni_available(true).spawn() {
            Ok(handle) => Some(Tray(handle)),
            Err(e) => {
                eprintln!("sumtimer: no tray icon: {e}");
                None
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            self.0.shutdown().wait();
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!("SumTimer runs on Linux and Windows.");

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::sync::Arc;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray(#[allow(dead_code)] TrayIcon);

    pub fn show(send: mpsc::Sender<Action>, wake: egui::Context) -> Option<Tray> {
        let menu = Menu::new();
        for (i, (label, action)) in MENU.iter().enumerate() {
            let added = match action {
                Some(_) => menu.append(&MenuItem::with_id(i.to_string(), label, true, None)),
                None => menu.append(&PredefinedMenuItem::separator()),
            };
            added.ok()?;
        }
        let (tx, ctx) = (send.clone(), wake.clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let index = e.id.0.parse::<usize>().ok();
            if let Some(action) = index.and_then(|i| MENU.get(i)?.1) {
                let _ = tx.send(action);
                ctx.request_repaint();
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let _ = send.send(Action::New);
                wake.request_repaint();
            }
        }));
        let icon = tray_icon::Icon::from_rgba(icon_rgba(SIZE), SIZE, SIZE).ok()?;
        TrayIconBuilder::new()
            .with_tooltip("SumTimer")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()
            .map(Tray)
    }
}

pub use imp::{Tray, show};
