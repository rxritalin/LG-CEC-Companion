use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub struct TrayIds {
    pub open_id: tray_icon::menu::MenuId,
    pub wake_id: tray_icon::menu::MenuId,
    pub sleep_id: tray_icon::menu::MenuId,
    pub pause_id: tray_icon::menu::MenuId,
    pub refresh_id: tray_icon::menu::MenuId,
    pub exit_id: tray_icon::menu::MenuId,
}

pub struct TrayHandle {
    _tray: TrayIcon,
    pub ids: TrayIds,
    pub pause_item: MenuItem,
}

fn create_monitor_icon() -> Icon {
    let w = 32u32;
    let h = 32u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];

    let mut set_px = |x: u32, y: u32, r: u8, g: u8, b: u8, a: u8| {
        if x < w && y < h {
            let idx = ((y * w + x) * 4) as usize;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = a;
        }
    };

    // Bezel
    for y in 4..23 {
        for x in 2..30 {
            let is_border = y == 4 || y == 22 || x == 2 || x == 29;
            if is_border {
                set_px(x, y, 160, 175, 195, 255);
            } else {
                // Screen glow (green/teal OLED look)
                set_px(x, y, 45, 175, 115, 255);
            }
        }
    }
    // Stand neck & base
    for y in 23..27 {
        for x in 14..18 {
            set_px(x, y, 160, 175, 195, 255);
        }
    }
    for y in 27..29 {
        for x in 9..23 {
            set_px(x, y, 160, 175, 195, 255);
        }
    }

    Icon::from_rgba(rgba, w, h).expect("valid icon RGBA")
}

pub fn create_tray() -> Result<TrayHandle, String> {
    let menu = Menu::new();
    let open_item = MenuItem::new("Open Settings & Logs", true, None);
    let wake_item = MenuItem::new("Wake TV Now", true, None);
    let sleep_item = MenuItem::new("Sleep TV Now (Standby)", true, None);
    let pause_item = MenuItem::new("Pause Automation", true, None);
    let refresh_item = MenuItem::new("Refresh TV Status", true, None);
    let exit_item = MenuItem::new("Exit", true, None);

    let ids = TrayIds {
        open_id: open_item.id().clone(),
        wake_id: wake_item.id().clone(),
        sleep_id: sleep_item.id().clone(),
        pause_id: pause_item.id().clone(),
        refresh_id: refresh_item.id().clone(),
        exit_id: exit_item.id().clone(),
    };

    let _ = menu.append(&open_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&wake_item);
    let _ = menu.append(&sleep_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause_item);
    let _ = menu.append(&refresh_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&exit_item);

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("LG-CEC-Companion (SLWF-08)")
        .with_icon(create_monitor_icon())
        .build()
        .map_err(|e| format!("Failed to create tray icon: {e}"))?;

    Ok(TrayHandle {
        _tray: tray,
        ids,
        pause_item,
    })
}

pub fn poll_menu_event() -> Option<MenuEvent> {
    MenuEvent::receiver().try_recv().ok()
}
