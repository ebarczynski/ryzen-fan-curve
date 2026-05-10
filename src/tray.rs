//! System tray icon and context menu.
//!
//! Creates a Windows system tray icon with a right-click context menu
//! for controlling the fan curve daemon.

use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};

pub struct TrayApp {
    #[allow(dead_code)]
    tray: TrayIcon,
    status_item: MenuItem,
    toggle_item: MenuItem,
    edit_config_item: MenuItem,
    reload_config_item: MenuItem,
    autostart_item: CheckMenuItem,
    quit_item: MenuItem,
}

impl TrayApp {
    pub fn new(autostart_enabled: bool) -> Result<Self, Box<dyn std::error::Error>> {
        let menu = Menu::new();

        // Menu items
        let status_item = MenuItem::new("Ryzen Tray: Initializing...", false, None);
        let toggle_item = MenuItem::new("⏸  Disable", true, None);
        let edit_config_item = MenuItem::new("📝 Edit Config", true, None);
        let reload_config_item = MenuItem::new("🔄 Reload Config", true, None);
        let autostart_item =
            CheckMenuItem::new("🚀 Auto-start on Login", true, autostart_enabled, None);
        let quit_item = MenuItem::new("❌ Quit", true, None);

        // Build menu
        menu.append(&status_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&toggle_item)?;
        menu.append(&edit_config_item)?;
        menu.append(&reload_config_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&autostart_item)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit_item)?;

        // Create tray icon
        let icon = create_icon();
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Ryzen Tray")
            .with_icon(icon)
            .build()?;

        Ok(Self {
            tray,
            status_item,
            toggle_item,
            edit_config_item,
            reload_config_item,
            autostart_item,
            quit_item,
        })
    }

    // --- Tooltip ---

    pub fn set_tooltip(&self, text: &str) {
        let _ = self.tray.set_tooltip(Some(text));
    }

    // --- Status item (first menu item, grayed out, shows info) ---

    pub fn update_status(&self, temp: f32, tdp: u32, enabled: bool) {
        let text = if temp > 0.0 {
            if enabled {
                format!("🌡 {:.1}°C | ⚡ {:.1}W", temp, tdp as f32 / 1000.0)
            } else {
                format!("⏸ PAUSED | 🌡 {:.1}°C", temp)
            }
        } else {
            "⏳ Waiting for sensor...".to_string()
        };
        self.status_item.set_text(&text);
    }

    // --- Toggle enable/disable ---

    pub fn set_toggle_enabled(&self, enabled: bool) {
        let label = if enabled {
            "⏸  Disable"
        } else {
            "▶  Enable"
        };
        self.toggle_item.set_text(label);
    }

    // --- Auto-start checkbox ---

    pub fn set_autostart_checked(&self, checked: bool) {
        self.autostart_item.set_checked(checked);
    }

    // --- Menu event ID matching ---

    pub fn is_quit(&self, id: &MenuId) -> bool {
        *id == *self.quit_item.id()
    }

    pub fn is_toggle(&self, id: &MenuId) -> bool {
        *id == *self.toggle_item.id()
    }

    pub fn is_edit_config(&self, id: &MenuId) -> bool {
        *id == *self.edit_config_item.id()
    }

    pub fn is_reload_config(&self, id: &MenuId) -> bool {
        *id == *self.reload_config_item.id()
    }

    pub fn is_autostart(&self, id: &MenuId) -> bool {
        *id == *self.autostart_item.id()
    }
}

/// Create a simple orange circle tray icon (thermal indicator).
fn create_icon() -> Icon {
    let size: u32 = 32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let center = (size / 2) as f32;
    let radius = center - 2.0;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist <= radius {
                // Orange gradient: bright center → darker edge
                let t = dist / radius;
                let r = ((1.0 - t * 0.2) * 255.0) as u8;
                let g = ((0.55 - t * 0.25) * 255.0) as u8;
                let b = (0.1 * 255.0) as u8;
                rgba.extend_from_slice(&[r, g, b, 255]);
            } else if dist <= radius + 1.5 {
                // Anti-aliased edge
                let alpha = (((radius + 1.5 - dist) / 1.5) * 255.0) as u8;
                rgba.extend_from_slice(&[230, 120, 25, alpha]);
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }

    Icon::from_rgba(rgba, size, size).expect("Failed to create tray icon")
}
