//! System tray UI with context menu.

use std::sync::{Arc, Mutex};

use tray_icon::{
    menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    TrayIconBuilder,
};

use crate::AppState;

pub fn run_tray(state: Arc<Mutex<AppState>>) {
    let menu = Menu::new();

    let status_item = MenuItem::new("Temp: --°C | Throttle: --%", false, None);
    let toggle_item = MenuItem::new("Disable", true, None);
    let sep1 = PredefinedMenuItem::separator();
    let edit_config_item = MenuItem::new("Edit Config", true, None);
    let settings_item = MenuItem::new("⚙ Settings", true, None);
    let reload_item = MenuItem::new("Reload Config", true, None);
    let sep2 = PredefinedMenuItem::separator();

    let autostart_enabled = crate::autostart::is_enabled();
    let autostart_item = CheckMenuItem::new("Auto-start", true, autostart_enabled, None);

    let sep3 = PredefinedMenuItem::separator();
    let quit_item = MenuItem::new("Quit", true, None);

    let _ = menu.append_items(&[
        &status_item,
        &toggle_item,
        &sep1,
        &edit_config_item,
        &settings_item,
        &reload_item,
        &sep2,
        &autostart_item,
        &sep3,
        &quit_item,
    ]);

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu) as Box<dyn ContextMenu>)
        .with_tooltip("Ryzen Fan Curve")
        .with_icon(create_icon())
        .build()
        .expect("Failed to create tray icon");

    let menu_channel = MenuEvent::receiver();

    loop {
        // ── Update status display ──
        {
            let s = state.lock().unwrap();
            let label = if s.enabled {
                if s.cpu_temp > 0.0 {
                    format!(
                        "{:.0}°C | CPU {}%",
                        s.cpu_temp,
                        s.throttle_percent
                    )
                } else {
                    format!("CPU {}%", s.throttle_percent)
                }
            } else {
                "⛔ Disabled".to_string()
            };
            let _ = status_item.set_text(&label);

            let tooltip = if s.enabled {
                if s.cpu_temp > 0.0 {
                    format!(
                        "Ryzen Fan Curve — {:.0}°C, Throttle: {}%",
                        s.cpu_temp, s.throttle_percent
                    )
                } else {
                    format!("Ryzen Fan Curve — Throttle: {}%", s.throttle_percent)
                }
            } else {
                "Ryzen Fan Curve — Disabled".to_string()
            };
            let _ = tray.set_tooltip(Some(&tooltip));
        }

        // ── Process menu events (1s timeout for status refresh) ──
        match menu_channel.recv_timeout(std::time::Duration::from_secs(1)) {
            Ok(event) if event.id == toggle_item.id() => {
                let mut s = state.lock().unwrap();
                s.enabled = !s.enabled;
                let now_enabled = s.enabled;
                drop(s); // release lock before UI update

                let _ = toggle_item.set_text(if now_enabled { "Disable" } else { "Enable" });
                log::info!(
                    "Monitor {}",
                    if now_enabled { "enabled" } else { "disabled" }
                );
            }

            Ok(event) if event.id == reload_item.id() => {
                let mut s = state.lock().unwrap();
                let config_path = s.config.config_path.clone();
                match crate::config::Config::load(std::path::Path::new(&config_path)) {
                    Ok(new_config) => {
                        s.config = new_config;
                        log::info!("Config reloaded from {}", config_path);
                    }
                    Err(e) => {
                        log::error!("Failed to reload config: {e}");
                    }
                }
            }

            Ok(event) if event.id == edit_config_item.id() => {
                let config_path = state.lock().unwrap().config.config_path.clone();
                std::thread::spawn(move || {
                    let _ = std::process::Command::new("notepad")
                        .arg(&config_path)
                        .spawn();
                });
            }

            Ok(event) if event.id == settings_item.id() => {
                crate::ui::open_settings(state.clone());
            }

            Ok(event) if event.id == autostart_item.id() => {
                let want = autostart_item.is_checked();
                if let Err(e) = crate::autostart::set_enabled(want) {
                    log::error!("Auto-start toggle failed: {e}");
                    let _ = autostart_item.set_checked(!want);
                }
            }

            Ok(event) if event.id == quit_item.id() => {
                log::info!("Quit requested — restoring power settings");
                break;
            }

            _ => {} // timeout or unknown event
        }
    }
}

/// Create a simple 16×16 temperature indicator tray icon.
/// Blue (cool) → Yellow (warm) → Red (hot) based on color.
fn create_icon() -> tray_icon::Icon {
    let size: u32 = 16;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let center = (size as f32) / 2.0;
    let radius = center - 2.0;

    // Thermometer-inspired: green-blue circle
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist <= radius {
                // Thermometer blue
                rgba.extend_from_slice(&[40, 160, 220, 255]);
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 0]); // transparent
            }
        }
    }

    tray_icon::Icon::from_rgba(rgba, size, size).expect("Failed to create icon")
}
