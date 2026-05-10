//! Ryzen Tray — Windows system tray TDP fan curve controller.
//!
//! Monitors CPU temperature via ryzenadj and adjusts TDP limits
//! according to a configurable fan curve. Runs as a system tray app.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod autostart;
mod config;
mod monitor;
mod ryzenadj;
mod tray;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tray_icon::menu::MenuEvent;

use config::Config;

/// Shared application state between main thread and monitor thread.
pub struct AppState {
    pub config: Config,
    pub enabled: bool,
    pub current_temp: f32,
    pub current_tdp: u32,
    pub last_applied_tdp: u32,
    pub last_change_temp: f32,
}

fn main() {
    // Initialize logger.
    // On Windows with windows_subsystem = "windows", stderr goes nowhere visible,
    // but env_logger will write to the Windows debug output (via OutputDebugString)
    // or to a file if configured.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_secs()
        .init();

    log::info!("=== Ryzen Tray v{} starting ===", env!("CARGO_PKG_VERSION"));

    // ── Load configuration ──────────────────────────────────────────
    let config_path = config::find_config_path();
    let config = match Config::load(&config_path) {
        Ok(c) => {
            log::info!("Config loaded: {}", config_path.display());
            c
        }
        Err(e) => {
            log::warn!("Config load failed ({}) — using defaults", e);
            let c = Config::default();
            if let Err(e) = c.save(&config_path) {
                log::warn!("Could not save default config: {}", e);
            } else {
                log::info!("Default config saved to: {}", config_path.display());
            }
            c
        }
    };

    // ── Verify ryzenadj is available ────────────────────────────────
    let ryzenadj = ryzenadj::find_ryzenadj(&config);
    if ryzenadj.exists() {
        log::info!("RyzenAdj found: {}", ryzenadj.display());
    } else {
        log::error!(
            "RyzenAdj NOT found at {} — temp readings will fail. \
             Place ryzenadj.exe next to this app or set ryzenadj_path in config.",
            ryzenadj.display()
        );
    }

    // ── Shared state ────────────────────────────────────────────────
    let state = Arc::new(Mutex::new(AppState {
        config: config.clone(),
        enabled: true,
        current_temp: 0.0,
        current_tdp: 0,
        last_applied_tdp: 0,
        last_change_temp: 0.0,
    }));
    let running = Arc::new(AtomicBool::new(true));

    // ── Check auto-start status ─────────────────────────────────────
    let autostart_enabled = autostart::is_enabled();
    log::info!(
        "Auto-start: {}",
        if autostart_enabled { "enabled" } else { "disabled" }
    );

    // ── Create system tray ──────────────────────────────────────────
    let tray = match tray::TrayApp::new(autostart_enabled) {
        Ok(t) => {
            log::info!("Tray icon created");
            t
        }
        Err(e) => {
            log::error!("Failed to create tray icon: {}", e);
            log::error!("This application requires a graphical session (desktop).");
            std::process::exit(1);
        }
    };

    // ── Spawn monitor thread ────────────────────────────────────────
    {
        let state = Arc::clone(&state);
        let running = Arc::clone(&running);
        std::thread::Builder::new()
            .name("monitor".into())
            .spawn(move || monitor::run(&state, &running))
            .expect("Failed to spawn monitor thread");
    }

    log::info!("Ryzen Tray is running");

    // ── Main event loop ─────────────────────────────────────────────
    let menu_rx = MenuEvent::receiver();
    let mut last_status_text = String::new();

    while running.load(Ordering::SeqCst) {
        // Process tray menu events
        if let Ok(event) = menu_rx.try_recv() {
            let id = event.id();

            if tray.is_quit(&id) {
                log::info!("Quit requested via tray menu");
                running.store(false, Ordering::SeqCst);
                break;
            }

            if tray.is_toggle(&id) {
                let mut s = state.lock().unwrap();
                s.enabled = !s.enabled;
                let enabled = s.enabled;
                drop(s);

                tray.set_toggle_enabled(enabled);
                log::info!("Monitor {}", if enabled { "enabled" } else { "disabled" });
            }

            if tray.is_edit_config(&id) {
                log::info!("Opening config file: {}", config_path.display());
                open_file_in_editor(&config_path);
            }

            if tray.is_reload_config(&id) {
                match Config::load(&config_path) {
                    Ok(new_config) => {
                        let mut s = state.lock().unwrap();
                        s.config = new_config;
                        log::info!("Config reloaded from {}", config_path.display());
                    }
                    Err(e) => {
                        log::error!("Failed to reload config: {}", e);
                    }
                }
            }

            if tray.is_autostart(&id) {
                let new_state = !autostart::is_enabled();
                match autostart::set_enabled(new_state) {
                    Ok(()) => {
                        tray.set_autostart_checked(new_state);
                    }
                    Err(e) => {
                        log::error!("Failed to set auto-start: {}", e);
                    }
                }
            }
        }

        // Update status menu item and tooltip
        {
            let s = state.lock().unwrap();
            let status = format!(
                "{:.1}°C | {:.1}W",
                s.current_temp,
                s.current_tdp as f32 / 1000.0
            );

            if status != last_status_text {
                tray.update_status(s.current_temp, s.current_tdp, s.enabled);

                let tooltip = if s.current_temp > 0.0 {
                    if s.enabled {
                        format!("Ryzen Tray: {:.1}°C / {:.1}W", s.current_temp, s.current_tdp as f32 / 1000.0)
                    } else {
                        format!("Ryzen Tray: PAUSED ({:.1}°C)", s.current_temp)
                    }
                } else {
                    "Ryzen Tray: Starting...".to_string()
                };
                tray.set_tooltip(&tooltip);
                last_status_text = status;
            }
        }

        // Poll at 10 Hz — responsive enough for menu clicks, light on CPU
        std::thread::sleep(Duration::from_millis(100));
    }

    log::info!("=== Ryzen Tray shutting down ===");
}

/// Open a file with the system's default application (Notepad, etc.).
#[cfg(target_os = "windows")]
fn open_file_in_editor(path: &std::path::Path) {
    match std::process::Command::new("cmd.exe")
        .args(["/C", "start", "", &path.to_string_lossy()])
        .spawn()
    {
        Ok(_) => log::info!("Opened config in default editor"),
        Err(e) => log::error!("Failed to open config: {}", e),
    }
}

#[cfg(not(target_os = "windows"))]
fn open_file_in_editor(path: &std::path::Path) {
    log::warn!("Opening files not supported on this platform");
}
