use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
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

const ICON_32_RGBA: &[u8] = include_bytes!("../assets/icon_32.rgba");

fn create_monitor_icon() -> Icon {
    Icon::from_rgba(ICON_32_RGBA.to_vec(), 32, 32).expect("valid icon RGBA")
}

pub fn create_egui_icon() -> eframe::egui::IconData {
    eframe::egui::IconData {
        rgba: ICON_32_RGBA.to_vec(),
        width: 32,
        height: 32,
    }
}

pub fn create_tray() -> Result<TrayHandle, String> {
    #[cfg(target_os = "linux")]
    {
        gtk::init().map_err(|e| format!("GTK init failed: {e}"))?;
    }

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
