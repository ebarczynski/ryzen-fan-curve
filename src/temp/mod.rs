//! Temperature reading backends.
//!
//! Multi-backend approach with automatic fallback:
//!   1. AMD ADL PMLog — reads CPU/GPU die temperature via graphics driver
//!   2. CPU load proxy — estimates temperature from CPU utilization
//!
//! ADL PMLog provides these sensors for Ryzen APUs:
//!   - Sensor 32: PMLOG_TEMPERATURE_CPU (exact CPU die temp)
//!   - Sensor 28: PMLOG_TEMPERATURE_GFX (GPU die temp ≈ CPU temp on APUs)
//!   - Sensor  8: PMLOG_TEMPERATURE_EDGE (legacy GPU edge temp)

pub mod adl;
pub mod proxy;

/// Temperature reading result with metadata.
#[derive(Debug, Clone)]
pub struct TempReading {
    /// Temperature in °C
    pub temp_c: f32,
    /// Which sensor provided this reading
    pub source: String,
}

/// Trait for temperature reading backends.
pub trait TempReader: Send {
    /// Read current temperature. Returns None if unavailable.
    fn read_temp(&mut self) -> Option<TempReading>;

    /// Human-readable name of this backend
    fn name(&self) -> &str;
}

/// Auto-detect and create the best available temperature reader.
/// Falls back through backends: ADL → Load Proxy.
pub fn create_reader() -> Box<dyn TempReader> {
    // Try AMD ADL first (best accuracy, no extra driver)
    match adl::AdlTempReader::new() {
        Ok(reader) => {
            log::info!("Temperature backend: AMD ADL ({})", reader.name());
            return Box::new(reader);
        }
        Err(e) => {
            log::warn!("AMD ADL not available: {e} — falling back to load proxy");
        }
    }

    // Fallback: CPU load proxy
    log::info!("Temperature backend: CPU Load Proxy");
    Box::new(proxy::LoadProxyReader::new(0.3).expect("Load proxy always succeeds"))
}
