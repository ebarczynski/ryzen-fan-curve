//! Background monitor thread — polls temperature, applies fan curve.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::power::PowerManager;
use crate::temp;
use crate::ui;
use crate::AppState;

/// Too many consecutive errors → auto-disable to prevent runaway.
const MAX_CONSECUTIVE_ERRORS: u32 = 10;

pub fn monitor_loop(state: Arc<Mutex<AppState>>) {
    // Wrap everything in catch_unwind so a panic here doesn't kill the process
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        monitor_loop_inner(state)
    }));

    match result {
        Ok(()) => log::info!("Monitor loop exited cleanly"),
        Err(e) => {
            let msg = if let Some(s) = e.downcast_ref::<&str>() {
                s.to_string()
            } else if let Some(s) = e.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_string()
            };
            log::error!("Monitor loop panicked: {msg}");
        }
    }
}

fn monitor_loop_inner(state: Arc<Mutex<AppState>>) {
    // Initialize temperature reader (ADL → fallback to load proxy)
    let mut temp_reader = temp::create_reader();

    // Store backend name for UI display
    let backend = temp_reader.name().to_string();
    state.lock().unwrap().backend_name = backend.clone();

    let mut power = match PowerManager::new() {
        Ok(p) => p,
        Err(e) => {
            log::error!("Failed to init power manager: {e}");
            return;
        }
    };

    // Temperature smoothing buffer
    let smoothing_size = state.lock().unwrap().config.temp_smoothing.max(1);
    let mut temp_history: VecDeque<f32> = VecDeque::with_capacity(smoothing_size);

    log::info!(
        "Monitor loop started — backend: {}, smoothing: {} samples",
        backend,
        smoothing_size,
    );

    loop {
        let poll_secs = state.lock().unwrap().config.poll_interval_secs;
        std::thread::sleep(std::time::Duration::from_secs(poll_secs));

        let enabled = state.lock().unwrap().enabled;

        if !enabled {
            // When disabled, restore full speed
            if power.current_throttle() != 100 {
                if let Err(e) = power.set_max_processor_percent(100) {
                    log::error!("Failed to restore 100%: {e}");
                }
            }
            let mut s = state.lock().unwrap();
            s.cpu_temp = 0.0;
            s.throttle_percent = 100;
            s.error_count = 0;
            temp_history.clear();
            continue;
        }

        // 1. Read temperature
        let reading = match temp_reader.read_temp() {
            Some(r) => r,
            None => {
                log::warn!("Temperature reading failed — skipping cycle");
                let mut s = state.lock().unwrap();
                s.error_count += 1;
                if s.error_count >= MAX_CONSECUTIVE_ERRORS {
                    s.enabled = false;
                    log::error!(
                        "{} consecutive errors — auto-disabled",
                        MAX_CONSECUTIVE_ERRORS
                    );
                }
                continue;
            }
        };

        let raw_temp = reading.temp_c;

        // 2. Smooth temperature (moving average to prevent brief spikes)
        temp_history.push_back(raw_temp);
        while temp_history.len() > smoothing_size {
            temp_history.pop_front();
        }
        let smoothed_temp: f32 =
            temp_history.iter().sum::<f32>() / temp_history.len() as f32;

        // 3. Look up target throttle from curve
        let (target_throttle, hysteresis) = {
            let s = state.lock().unwrap();
            let target = s.config.get_throttle_for_temp(smoothed_temp);
            (target, s.config.hysteresis_percent)
        };

        // 4. Apply hysteresis — skip if change is too small
        let current = power.current_throttle();
        let diff = (target_throttle as i16 - current as i16).unsigned_abs() as u8;
        let applied_throttle = if diff >= hysteresis {
            match power.set_max_processor_percent(target_throttle) {
                Ok(()) => target_throttle,
                Err(e) => {
                    log::error!("Throttle failed: {e}");
                    let mut s = state.lock().unwrap();
                    s.cpu_temp = smoothed_temp;
                    s.error_count += 1;
                    if s.error_count >= MAX_CONSECUTIVE_ERRORS {
                        s.enabled = false;
                        log::error!(
                            "{} consecutive errors — auto-disabled",
                            MAX_CONSECUTIVE_ERRORS
                        );
                    }
                    // Record even on failure
                    ui::record_reading(&state, smoothed_temp, current);
                    continue;
                }
            }
        } else {
            current // no change
        };

        // 5. Update shared state
        {
            let mut s = state.lock().unwrap();
            s.cpu_temp = smoothed_temp;
            s.throttle_percent = applied_throttle;
            s.error_count = 0;
        }

        // 6. Record for UI history chart
        ui::record_reading(&state, smoothed_temp, applied_throttle);

        log::debug!(
            "Temp: {:.1}°C (raw: {:.1}°C) | Throttle: {}% → {}% (diff={}, hyst={}) [{}]",
            smoothed_temp,
            raw_temp,
            current,
            applied_throttle,
            diff,
            hysteresis,
            reading.source,
        );
    }
}
