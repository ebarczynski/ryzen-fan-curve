//! Fan curve configuration — temperature → throttle mapping.
//!
//! Supports two control modes:
//!   - "temperature": AMD ADL sensor readings (primary)
//!   - "load": CPU load as thermal proxy (fallback)

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurvePoint {
    /// Temperature in °C — input
    pub temp_c: u8,
    /// Maximum processor state percentage (5–100) — output
    pub throttle_pct: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlMode {
    Temperature,
    Load,
}

impl Default for ControlMode {
    fn default() -> Self {
        ControlMode::Temperature
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    /// Path to this config file (not serialized)
    #[serde(skip)]
    pub config_path: String,

    /// Control mode: "temperature" or "load"
    #[serde(default)]
    pub control_mode: ControlMode,

    /// Polling interval in seconds
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,

    /// Minimum throttle % change before applying (prevents oscillation)
    #[serde(default = "default_hysteresis")]
    pub hysteresis_percent: u8,

    /// EMA alpha (0.0–1.0) for CPU load smoothing (load mode only)
    #[serde(default = "default_ema_alpha")]
    pub ema_alpha: f32,

    /// Temperature smoothing: number of readings to average
    #[serde(default = "default_temp_smoothing")]
    pub temp_smoothing: usize,

    /// Fan curve points sorted by temp_c ascending
    pub curve: Vec<CurvePoint>,

    /// Enable file logging
    #[serde(default)]
    pub log_enabled: bool,
}

fn default_poll_interval() -> u64 {
    2
}
fn default_hysteresis() -> u8 {
    3
}
fn default_ema_alpha() -> f32 {
    0.3
}
fn default_temp_smoothing() -> usize {
    3
}

impl Default for Config {
    fn default() -> Self {
        Self {
            config_path: String::new(),
            control_mode: ControlMode::Temperature,
            poll_interval_secs: default_poll_interval(),
            hysteresis_percent: default_hysteresis(),
            ema_alpha: default_ema_alpha(),
            temp_smoothing: default_temp_smoothing(),
            curve: vec![
                CurvePoint { temp_c: 40, throttle_pct: 100 },
                CurvePoint { temp_c: 70, throttle_pct: 100 },
                CurvePoint { temp_c: 75, throttle_pct: 96 },
                CurvePoint { temp_c: 80, throttle_pct: 88 },
                CurvePoint { temp_c: 85, throttle_pct: 75 },
                CurvePoint { temp_c: 90, throttle_pct: 55 },
                CurvePoint { temp_c: 95, throttle_pct: 30 },
            ],
            log_enabled: false,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let content = std::fs::read_to_string(path)?;
        let mut config: Config = toml::from_str(&content)?;
        config.config_path = path.to_string_lossy().to_string();
        config.curve.sort_by_key(|p| p.temp_c);
        Ok(config)
    }

    pub fn save_default(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let config = Config::default();
        let content = toml::to_string_pretty(&config)?;
        std::fs::write(path, &content)?;
        Ok(config)
    }

    /// Save current config back to disk (used by UI curve editor).
    pub fn save_curve(
        path: &Path,
        config: &Config,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let content = toml::to_string_pretty(config)?;
        std::fs::write(path, &content)?;
        Ok(())
    }

    /// Linearly interpolate the curve to find throttle % for a given temperature.
    pub fn get_throttle_for_temp(&self, temp_c: f32) -> u8 {
        if self.curve.is_empty() {
            return 100;
        }
        if temp_c <= self.curve[0].temp_c as f32 {
            return self.curve[0].throttle_pct;
        }
        if temp_c >= self.curve.last().unwrap().temp_c as f32 {
            return self.curve.last().unwrap().throttle_pct;
        }

        for i in 1..self.curve.len() {
            let prev = &self.curve[i - 1];
            let curr = &self.curve[i];
            if temp_c <= curr.temp_c as f32 {
                let t = (temp_c - prev.temp_c as f32)
                    / (curr.temp_c as f32 - prev.temp_c as f32);
                let result = prev.throttle_pct as f32
                    + t * (curr.throttle_pct as f32 - prev.throttle_pct as f32);
                return result.round() as u8;
            }
        }
        100
    }

    /// Legacy: throttle for CPU load (load proxy mode).
    pub fn get_throttle_for_load(&self, load_percent: f32) -> u8 {
        // Reuse interpolation with temp curve converted to load curve
        // In load mode, we map load% to the same curve shape
        self.get_throttle_for_temp(load_percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_temp_interpolation() {
        let config = Config::default();
        // Below first point → first point value
        assert_eq!(config.get_throttle_for_temp(30.0), 100);
        // At a point: 70°C → 100%
        assert_eq!(config.get_throttle_for_temp(70.0), 100);
        // Between points: 77.5°C → halfway between 96 and 88 = 92
        assert_eq!(config.get_throttle_for_temp(77.5), 92);
        // Above last point
        assert_eq!(config.get_throttle_for_temp(96.0), 30);
        // Critical point: 90°C → 55%
        assert_eq!(config.get_throttle_for_temp(90.0), 55);
    }

    #[test]
    fn test_curve_sorted_on_load() {
        let mut toml_str = String::from("
control_mode = \"temperature\"
poll_interval_secs = 2
hysteresis_percent = 3
ema_alpha = 0.3
temp_smoothing = 3

[[curve]]
temp_c = 80
throttle_pct = 65

[[curve]]
temp_c = 40
throttle_pct = 100

[[curve]]
temp_c = 60
throttle_pct = 95
");
        let config: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.curve[0].temp_c, 40);
        assert_eq!(config.curve[1].temp_c, 60);
        assert_eq!(config.curve[2].temp_c, 80);
    }
}
