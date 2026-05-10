//! Entry point — load config, spawn monitor, run tray event loop.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod autostart;
mod config;
mod cpu_load;
mod monitor;
mod power;
mod temp;
mod tray;
mod ui;

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use config::Config;
use ui::TempRecord;

pub struct AppState {
    pub enabled: bool,
    pub cpu_temp: f32,
    pub throttle_percent: u8,
    pub config: Config,
    pub error_count: u32,
    pub temp_history: VecDeque<TempRecord>,
    pub start_time: std::time::Instant,
    pub backend_name: String,
    pub settings_open: AtomicBool,
}

fn main() {
    env_logger::init();

    // Config lives next to the executable
    let exe_dir = std::env::current_exe()
        .unwrap_or_default()
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();

    let config_path = exe_dir.join("fan-curve.toml");

    let config = if config_path.exists() {
        Config::load(&config_path).unwrap_or_else(|e| {
            log::error!("Failed to load config: {e} — using defaults");
            Config::default()
        })
    } else {
        Config::save_default(&config_path).unwrap_or_else(|e| {
            log::error!("Failed to save default config: {e}");
            Config::default()
        })
    };

    log::info!("Config loaded from {}", config_path.display());
    log::info!(
        "Mode: {:?}, Curve: {} points, poll={}s, hyst={}%, smoothing={}",
        config.control_mode,
        config.curve.len(),
        config.poll_interval_secs,
        config.hysteresis_percent,
        config.temp_smoothing,
    );

    let state = Arc::new(Mutex::new(AppState {
        enabled: true,
        cpu_temp: 0.0,
        throttle_percent: 100,
        config,
        error_count: 0,
        temp_history: VecDeque::new(),
        start_time: std::time::Instant::now(),
        backend_name: String::new(),
        settings_open: AtomicBool::new(false),
    }));

    // Spawn background monitor thread
    let monitor_state = state.clone();
    std::thread::spawn(move || {
        monitor::monitor_loop(monitor_state);
    });

    // Run tray event loop (blocks until Quit)
    tray::run_tray(state);
}
