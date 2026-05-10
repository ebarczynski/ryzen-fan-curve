//! Background monitor thread — polls CPU load, applies fan curve.

use std::sync::{Arc, Mutex};

use crate::cpu_load::CpuLoadMonitor;
use crate::power::PowerManager;
use crate::AppState;

/// Too many consecutive errors → auto-disable to prevent runaway powercfg spawns.
const MAX_CONSECUTIVE_ERRORS: u32 = 10;

pub fn monitor_loop(state: Arc<Mutex<AppState>>) {
    let ema_alpha = state.lock().unwrap().config.ema_alpha;

    let mut cpu_monitor = match CpuLoadMonitor::new(ema_alpha) {
        Ok(m) => m,
        Err(e) => {
            log::error!("Failed to init CPU load monitor: {e}");
            return;
        }
    };

    let mut power = match PowerManager::new() {
        Ok(p) => p,
        Err(e) => {
            log::error!("Failed to init power manager: {e}");
            return;
        }
    };

    log::info!("Monitor loop started");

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
            s.cpu_load = 0.0;
            s.throttle_percent = 100;
            s.error_count = 0;
            continue;
        }

        // 1. Read CPU load (smoothed with EMA)
        let load = cpu_monitor.read_load();

        // 2. Look up target throttle from curve
        let (target_throttle, hysteresis) = {
            let s = state.lock().unwrap();
            let target = s.config.get_throttle_for_load(load);
            (target, s.config.hysteresis_percent)
        };

        // 3. Apply hysteresis — skip if change is too small
        let current = power.current_throttle();
        let diff = (target_throttle as i16 - current as i16).unsigned_abs() as u8;

        if diff >= hysteresis {
            match power.set_max_processor_percent(target_throttle) {
                Ok(()) => {
                    let mut s = state.lock().unwrap();
                    s.cpu_load = load;
                    s.throttle_percent = target_throttle;
                    s.error_count = 0;
                }
                Err(e) => {
                    log::error!("Throttle failed: {e}");
                    let mut s = state.lock().unwrap();
                    s.cpu_load = load;
                    s.error_count += 1;
                    if s.error_count >= MAX_CONSECUTIVE_ERRORS {
                        s.enabled = false;
                        log::error!("{} consecutive errors — auto-disabled", MAX_CONSECUTIVE_ERRORS);
                    }
                }
            }
        } else {
            // No throttle change, just update load reading
            let mut s = state.lock().unwrap();
            s.cpu_load = load;
            s.error_count = 0;
        }

        log::debug!(
            "Load: {:.1}% | Throttle: {}% → {}% (diff={}, hyst={})",
            load, current, target_throttle, diff, hysteresis,
        );
    }
}
