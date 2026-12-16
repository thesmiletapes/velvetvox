use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use velvetvox_core::state::EngineStatus;

pub enum TrayAction {
    Open,
    ToggleBypass,
    ToggleMute,
    Quit,
}

pub struct TrayController {
    icon: TrayIcon,
    last_status: EngineStatus,
    open_id: MenuId,
    bypass_item: CheckMenuItem,
    mute_item: CheckMenuItem,
    quit_id: MenuId,
}

impl TrayController {
    pub fn new(initial_status: EngineStatus) -> Result<Self, String> {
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

        Ok(Self {
            icon,
            last_status: initial_status,
            open_id: open_item.id().clone(),
            bypass_item,
            mute_item,
            quit_id: quit_item.id().clone(),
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
        let mut actions = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                actions.push(TrayAction::Open);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.open_id {
                actions.push(TrayAction::Open);
            } else if ev.id == *self.bypass_item.id() {
                actions.push(TrayAction::ToggleBypass);
            } else if ev.id == *self.mute_item.id() {
                actions.push(TrayAction::ToggleMute);
            } else if ev.id == self.quit_id {
                actions.push(TrayAction::Quit);
            }
        }
        actions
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
