//! The system-tray icon and its right-click menu (Open, Restart, Quit). Windows only; elsewhere
//! `Tray::new` reports that it is unavailable and the tray options simply do nothing.

#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
#![cfg_attr(not(windows), allow(dead_code))]

/// What was chosen from the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Open,
    Restart,
    Quit,
}

/// The tray icon: the MixerCraft logo at 32 x 32.
pub fn icon_rgba() -> (Vec<u8>, u32, u32) {
    crate::appicon::rgba(32)
}

/// The Windows tray icon.
#[cfg(windows)]
mod imp {
    use super::{Event, icon_rgba};
    use eframe::egui;
    use std::sync::mpsc::{self, Receiver};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    pub struct Tray {
        _icon: TrayIcon,
        rx: Receiver<Event>,
    }

    impl Tray {
        pub fn new(ctx: &egui::Context) -> Result<Self, String> {
            let open = MenuItem::new("Open MixerCraft", true, None);
            let restart = MenuItem::new("Restart", true, None);
            let quit = MenuItem::new("Quit", true, None);
            let menu = Menu::new();
            menu.append(&open).map_err(|e| e.to_string())?;
            menu.append(&PredefinedMenuItem::separator())
                .map_err(|e| e.to_string())?;
            menu.append(&restart).map_err(|e| e.to_string())?;
            menu.append(&quit).map_err(|e| e.to_string())?;

            let (tx, rx) = mpsc::channel();
            let (open_id, restart_id, quit_id) =
                (open.id().clone(), restart.id().clone(), quit.id().clone());
            let (tx_menu, ctx_menu) = (tx.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let ev = if e.id == open_id {
                    Event::Open
                } else if e.id == restart_id {
                    Event::Restart
                } else if e.id == quit_id {
                    Event::Quit
                } else {
                    return;
                };
                let _ = tx_menu.send(ev);
                ctx_menu.request_repaint();
            })));
            let ctx_icon = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                let open = matches!(
                    e,
                    TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } | TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                );
                if open {
                    let _ = tx.send(Event::Open);
                    ctx_icon.request_repaint();
                }
            }));

            let (rgba, w, h) = icon_rgba();
            let icon = Icon::from_rgba(rgba, w, h).map_err(|e| e.to_string())?;
            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("MixerCraft")
                .with_icon(icon)
                .build()
                .map_err(|e| e.to_string())?;
            Ok(Self { _icon: tray, rx })
        }

        pub fn poll(&self) -> Vec<Event> {
            self.rx.try_iter().collect()
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            MenuEvent::set_event_handler(None);
            TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
        }
    }
}

/// Other platforms have no tray icon.
#[cfg(not(windows))]
mod imp {
    use super::Event;
    use eframe::egui;

    pub struct Tray;

    impl Tray {
        pub fn new(_ctx: &egui::Context) -> Result<Self, String> {
            // The tests stand in for a tray so the window logic around it can be checked.
            if cfg!(test) {
                Ok(Self)
            } else {
                Err("the system tray is only available on Windows".into())
            }
        }
        pub fn poll(&self) -> Vec<Event> {
            Vec::new()
        }
    }
}

pub use imp::Tray;

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_a_real_picture() {
        let (rgba, w, h) = super::icon_rgba();
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(rgba.chunks_exact(4).any(|p| p[3] == 255));
        assert_eq!(rgba[3], 0, "corners are transparent");
    }
}
