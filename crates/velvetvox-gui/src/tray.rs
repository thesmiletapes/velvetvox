use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use velvetvox_core::state::{EngineStatus, SharedEngineState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Open,
    SyncStatus,
    Quit,
}

pub struct TrayController {
    icon: TrayIcon,
    last_status: EngineStatus,
    bypass_item: CheckMenuItem,
    mute_item: CheckMenuItem,
    actions: Arc<Mutex<VecDeque<TrayAction>>>,
}

#[cfg(windows)]
fn wake_hidden_hwnd(hwnd: Option<isize>, ctx: &egui::Context, show_window: bool) {
    if let Some(raw) = hwnd {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, PostMessageW, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow, WM_PAINT,
        };
        let h = HWND(raw as *mut core::ffi::c_void);
        unsafe {
            if show_window {
                let _ = ShowWindow(h, SW_SHOW);
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            let _ = PostMessageW(Some(h), WM_PAINT, WPARAM(0), LPARAM(0));
        }
    }
    ctx.request_repaint();
}

#[cfg(not(windows))]
fn wake_hidden_hwnd(_hwnd: Option<isize>, ctx: &egui::Context, _show_window: bool) {
    ctx.request_repaint();
}

impl TrayController {
    pub fn new(
        state: Arc<SharedEngineState>,
        ctx: egui::Context,
        hwnd: Option<isize>,
    ) -> Result<Self, String> {
        let initial_status = state.status();
        let open_item = MenuItem::new("Открыть VelvetVox", true, None);
        let bypass_item = CheckMenuItem::new(
            "Сравнить (До / После)",
            true,
            initial_status == EngineStatus::Bypass,
            None,
        );
        let mute_item = CheckMenuItem::new(
            "Заглушить",
            true,
            initial_status == EngineStatus::Muted,
            None,
        );
        let quit_item = MenuItem::new("Выход", true, None);

        let menu = Menu::new();
        let _ = menu.append(&open_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&bypass_item);
        let _ = menu.append(&mute_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let rgba = build_status_icon(initial_status);
        let tray_icon = Icon::from_rgba(rgba, 32, 32).map_err(|e| e.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!("VelvetVox - {}", initial_status.label_ru()))
            .with_icon(tray_icon)
            .build()
            .map_err(|e| e.to_string())?;

        let actions = Arc::new(Mutex::new(VecDeque::new()));
        let open_id = open_item.id().clone();
        let bypass_id = bypass_item.id().clone();
        let mute_id = mute_item.id().clone();
        let quit_id = quit_item.id().clone();

        let actions_tray = Arc::clone(&actions);
        let ctx_tray = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |ev| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                if let Ok(mut q) = actions_tray.lock() {
                    q.push_back(TrayAction::Open);
                }
                wake_hidden_hwnd(hwnd, &ctx_tray, true);
            }
        }));

        let actions_menu = Arc::clone(&actions);
        let ctx_menu = ctx;
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let (action, show_window) = if ev.id == open_id {
                (TrayAction::Open, true)
            } else if ev.id == bypass_id {
                let prev = state.bypass.load(Ordering::Relaxed);
                state.bypass.store(!prev, Ordering::Relaxed);
                (TrayAction::SyncStatus, false)
            } else if ev.id == mute_id {
                let prev = state.muted.load(Ordering::Relaxed);
                state.muted.store(!prev, Ordering::Relaxed);
                (TrayAction::SyncStatus, false)
            } else if ev.id == quit_id {
                (TrayAction::Quit, false)
            } else {
                return;
            };
            if let Ok(mut q) = actions_menu.lock() {
                q.push_back(action);
            }
            wake_hidden_hwnd(hwnd, &ctx_menu, show_window);
            if action == TrayAction::Quit {
                // Fallback exit if Windows suppresses WM_PAINT while the HWND is hidden
                thread::spawn(|| {
                    thread::sleep(Duration::from_millis(150));
                    std::process::exit(0);
                });
            }
        }));

        Ok(Self {
            icon,
            last_status: initial_status,
            bypass_item,
            mute_item,
            actions,
        })
    }

    pub fn sync_status(&mut self, status: EngineStatus, bypass: bool, muted: bool) {
        self.bypass_item.set_checked(bypass);
        self.mute_item.set_checked(muted);
        if status != self.last_status {
            self.last_status = status;
            if let Ok(ic) = Icon::from_rgba(build_status_icon(status), 32, 32) {
                let _ = self.icon.set_icon(Some(ic));
            }
            let _ = self
                .icon
                .set_tooltip(Some(format!("VelvetVox - {}", status.label_ru())));
        }
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let Ok(mut q) = self.actions.lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    }
}

/// Generates a crisp anti-aliased 32x32 Breeze Dark status dot icon.
pub fn build_status_icon(status: EngineStatus) -> Vec<u8> {
    let (r, g, b): (u8, u8, u8) = match status {
        EngineStatus::Active => (39, 174, 96),         // #27ae60
        EngineStatus::Bypass => (246, 116, 0),         // #f67400
        EngineStatus::Muted => (218, 68, 83),          // #da4453
        EngineStatus::Disconnected => (127, 140, 141), // #7f8c8d
    };
    let size = 32_usize;
    let mut px = vec![0_u8; size * size * 4];
    let center = 15.5_f32;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;

            // Outer dark Breeze ring (#232629) + colored core dot
            if dist <= 14.0 {
                let edge_alpha = (14.0 - dist).clamp(0.0, 1.0);
                if dist <= 9.0 {
                    let inner_blend = (9.0 - dist).clamp(0.0, 1.0);
                    px[idx] = (35.0 + (f32::from(r) - 35.0) * inner_blend) as u8;
                    px[idx + 1] = (38.0 + (f32::from(g) - 38.0) * inner_blend) as u8;
                    px[idx + 2] = (41.0 + (f32::from(b) - 41.0) * inner_blend) as u8;
                } else {
                    px[idx] = 35;
                    px[idx + 1] = 38;
                    px[idx + 2] = 41;
                }
                px[idx + 3] = (edge_alpha * 255.0) as u8;
            }
        }
    }
    px
}
