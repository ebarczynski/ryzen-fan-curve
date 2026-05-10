//! CPU load-based temperature proxy (fallback when ADL unavailable).
//!
//! Estimates temperature from CPU utilization via GetSystemTimes().
//! On fixed hardware (Ryzen 4700U), CPU load correlates well with temperature.

use crate::cpu_load::CpuLoadMonitor;
use crate::temp::TempReading;
use crate::temp::TempReader;

/// Estimate temperature from CPU load using a simple linear model.
/// On Ryzen 4700U idle ≈ 45°C, full load ≈ 85°C.
/// This is a rough approximation — use ADL when available.
const IDLE_TEMP: f32 = 45.0;
const FULL_LOAD_TEMP: f32 = 85.0;

pub struct LoadProxyReader {
    cpu_monitor: CpuLoadMonitor,
}

impl LoadProxyReader {
    pub fn new(ema_alpha: f32) -> Result<Self, String> {
        Ok(Self {
            cpu_monitor: CpuLoadMonitor::new(ema_alpha)?,
        })
    }

    fn estimate_temp(&mut self) -> f32 {
        let load = self.cpu_monitor.read_load();
        // Linear interpolation: 0% load → IDLE_TEMP, 100% load → FULL_LOAD_TEMP
        IDLE_TEMP + (load / 100.0) * (FULL_LOAD_TEMP - IDLE_TEMP)
    }
}

impl TempReader for LoadProxyReader {
    fn read_temp(&mut self) -> Option<TempReading> {
        let temp = self.estimate_temp();
        Some(TempReading {
            temp_c: temp,
            source: "Load Proxy".into(),
        })
    }

    fn name(&self) -> &str {
        "Load Proxy"
    }
}
