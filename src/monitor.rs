//! Background temperature monitoring and fan curve control.
//!
//! Runs in a dedicated thread, polling CPU temperature and applying
//! TDP limits based on the configured fan curve with hysteresis.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use crate::AppState;

/// Maximum consecutive read errors before auto-disabling the monitor.
const MAX_CONSECUTIVE_ERRORS: u32 = 10;

/// Run the monitoring loop. Blocks until `running` is set to false.
pub fn run(state: &Mutex<AppState>, running: &AtomicBool) {
    let mut consecutive_errors = 0u32;

    log::info!("Monitor thread started");

    while running.load(Ordering::SeqCst) {
        // Snapshot config and enabled state under a brief lock
        let (enabled, config, last_applied, last_change_temp) = {
            let s = state.lock().unwrap();
            (
                s.enabled,
                s.config.clone(),
                s.last_applied_tdp,
                s.last_change_temp,
            )
        };

        let ryzenadj = crate::ryzenadj::find_ryzenadj(&config);

        // Read temperature (always, even when disabled, for display)
        match crate::ryzenadj::get_temperature(&ryzenadj) {
            Ok(temp) => {
                consecutive_errors = 0;

                if enabled {
                    let target_tdp = config.tdp_for_temp(temp);

                    // Hysteresis: only change TDP if:
                    // - We haven't applied yet (first run), OR
                    // - Target TDP differs from last applied AND
                    //   temperature has moved >= hysteresis degrees since last change
                    let should_apply = if last_applied == 0 {
                        true // First run
                    } else if target_tdp != last_applied {
                        (temp - last_change_temp).abs() >= config.hysteresis
                    } else {
                        false
                    };

                    if should_apply {
                        match crate::ryzenadj::set_tdp(&ryzenadj, target_tdp) {
                            Ok(()) => {
                                log::info!(
                                    "TDP → {}mW at {:.1}°C (was {}mW)",
                                    target_tdp,
                                    temp,
                                    last_applied
                                );
                                let mut s = state.lock().unwrap();
                                s.current_temp = temp;
                                s.current_tdp = target_tdp;
                                s.last_applied_tdp = target_tdp;
                                s.last_change_temp = temp;
                            }
                            Err(e) => {
                                log::error!("Failed to set TDP: {}", e);
                                // Still update temperature for display
                                let mut s = state.lock().unwrap();
                                s.current_temp = temp;
                            }
                        }
                    } else {
                        // TDP unchanged, just update temp display
                        let mut s = state.lock().unwrap();
                        s.current_temp = temp;
                    }
                } else {
                    // Disabled: just update temp for display
                    let mut s = state.lock().unwrap();
                    s.current_temp = temp;
                }
            }
            Err(e) => {
                consecutive_errors += 1;
                log::warn!(
                    "Temperature read failed ({}/{}): {}",
                    consecutive_errors,
                    MAX_CONSECUTIVE_ERRORS,
                    e
                );

                if consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                    log::error!("Too many consecutive errors — auto-disabling monitor");
                    let mut s = state.lock().unwrap();
                    s.enabled = false;
                    consecutive_errors = 0;
                }
            }
        }

        // Sleep for the configured polling interval
        let interval = {
            let s = state.lock().unwrap();
            s.config.poll_interval_secs
        };
        std::thread::sleep(Duration::from_secs(interval));
    }

    log::info!("Monitor thread stopped");
}
