//! Application entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod cpu_load;
mod monitor;
mod power;
mod temp;
mod tray;
mod ui;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// Shared application state (accessed by monitor + tray + UI).
pub struct AppState {
    pub config: config::Config,
    pub enabled: bool,
    pub cpu_temp: f32,
    pub throttle_percent: u8,
    pub error_count: u32,
    pub backend_name: String,
    pub settings_open: AtomicBool,
    pub temp_history: std::collections::VecDeque<ui::TempRecord>,
    pub start_time: std::time::Instant,
}

fn main() {
    // ── Set up file logging FIRST (before anything else can crash) ──
    init_logging();

    log::info!("=== Ryzen Fan Curve v0.4.0 starting ===");

    // Install panic hook that logs to file so we can see crash details
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let msg = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic".to_string()
        };
        let location = panic_info
            .location()
            .map(|l| format!(" at {}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        log::error!("PANIC: {msg}{location}");
        // Also call default hook to print to stderr if available
        default_hook(panic_info);
    }));

    // ── Load config ──
    let exe_dir = std::env::current_exe()
        .unwrap_or_default()
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();

    let config_path = exe_dir.join("fan-curve.toml");
    let config = config::Config::load(&config_path).unwrap_or_else(|e| {
        log::warn!("Config load failed ({e}) — using defaults");
        let mut c = config::Config::default();
        c.config_path = config_path.to_string_lossy().to_string();
        c
    });

    log::info!("Config loaded from: {}", config.config_path);

    let state = Arc::new(Mutex::new(AppState {
        config,
        enabled: true,
        cpu_temp: 0.0,
        throttle_percent: 100,
        error_count: 0,
        backend_name: "Unknown".into(),
        settings_open: AtomicBool::new(false),
        temp_history: std::collections::VecDeque::new(),
        start_time: std::time::Instant::now(),
    }));

    // ── Start background monitor thread ──
    let monitor_state = state.clone();
    std::thread::Builder::new()
        .name("monitor".into())
        .spawn(move || {
            monitor::monitor_loop(monitor_state);
        })
        .expect("Failed to spawn monitor thread");

    log::info!("Monitor thread spawned — entering tray loop");

    // ── Run tray UI (blocks until Quit) ──
    tray::run_tray(state);

    log::info!("=== Ryzen Fan Curve shutting down ===");
}

/// Initialize logging to a file next to the executable.
/// Falls back to stderr if file creation fails.
fn init_logging() {
    use std::io::Write;

    let exe_dir = std::env::current_exe()
        .unwrap_or_default()
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();

    let log_path = exe_dir.join("ryzen-fan-curve.log");

    match std::fs::File::create(&log_path) {
        Ok(file) => {
            let file = std::sync::Mutex::new(file);
            env_logger::Builder::from_env(
                env_logger::Env::default().default_filter_or("info"),
            )
            .format(move |buf, record| {
                let mut file = file.lock().unwrap();
                let line = format!(
                    "[{}] [{}] {}\n",
                    buf.timestamp(),
                    record.level(),
                    record.args()
                );
                // Write to both file and stderr (stderr goes nowhere on windows_subsystem=windows,
                // but is useful when running from console)
                let _ = file.write_all(line.as_bytes());
                let _ = file.flush();
                writeln!(buf, "[{}] [{}] {}", buf.timestamp(), record.level(), record.args())
            })
            .init();
        }
        Err(e) => {
            // Fallback to stderr-only logging
            eprintln!("Cannot create log file: {e} — using stderr");
            env_logger::Builder::from_env(
                env_logger::Env::default().default_filter_or("info"),
            )
            .init();
        }
    }
}
