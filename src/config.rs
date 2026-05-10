//! Fan curve configuration — CPU load → throttle mapping.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurvePoint {
    /// CPU utilization percentage (0–100) — input
    pub load_percent: u8,
    /// Maximum processor state percentage (5–100) — output
    pub throttle_percent: u8,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    /// Path to this config file (not serialized)
    #[serde(skip)]
    pub config_path: String,

    /// Polling interval in seconds
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,

    /// Minimum throttle % change before applying (prevents oscillation)
    #[serde(default = "default_hysteresis")]
    pub hysteresis_percent: u8,

    /// EMA alpha (0.0–1.0) for CPU load smoothing
    #[serde(default = "default_ema_alpha")]
    pub ema_alpha: f32,

    /// Fan curve points sorted by load_percent ascending
    pub curve: Vec<CurvePoint>,

    /// Enable file logging
    #[serde(default)]
    pub log_enabled: bool,
}

fn default_poll_interval() -> u64 {
    3
}
fn default_hysteresis() -> u8 {
    5
}
fn default_ema_alpha() -> f32 {
    0.3
}

impl Default for Config {
    fn default() -> Self {
        Self {
            config_path: String::new(),
            poll_interval_secs: default_poll_interval(),
            hysteresis_percent: default_hysteresis(),
            ema_alpha: default_ema_alpha(),
            curve: vec![
                CurvePoint { load_percent: 0, throttle_percent: 100 },
                CurvePoint { load_percent: 20, throttle_percent: 100 },
                CurvePoint { load_percent: 40, throttle_percent: 85 },
                CurvePoint { load_percent: 60, throttle_percent: 70 },
                CurvePoint { load_percent: 80, throttle_percent: 50 },
                CurvePoint { load_percent: 95, throttle_percent: 30 },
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
        config.curve.sort_by_key(|p| p.load_percent);
        Ok(config)
    }

    pub fn save_default(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let config = Config::default();
        let content = toml::to_string_pretty(&config)?;
        std::fs::write(path, &content)?;
        Ok(config)
    }

    /// Linearly interpolate the curve to find throttle % for a given CPU load.
    pub fn get_throttle_for_load(&self, load_percent: f32) -> u8 {
        if self.curve.is_empty() {
            return 100;
        }
        if load_percent <= self.curve[0].load_percent as f32 {
            return self.curve[0].throttle_percent;
        }
        if load_percent >= self.curve.last().unwrap().load_percent as f32 {
            return self.curve.last().unwrap().throttle_percent;
        }

        for i in 1..self.curve.len() {
            let prev = &self.curve[i - 1];
            let curr = &self.curve[i];
            if load_percent <= curr.load_percent as f32 {
                let t = (load_percent - prev.load_percent as f32)
                    / (curr.load_percent as f32 - prev.load_percent as f32);
                let result = prev.throttle_percent as f32
                    + t * (curr.throttle_percent as f32 - prev.throttle_percent as f32);
                return result.round() as u8;
            }
        }
        100
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_interpolation() {
        let config = Config::default();
        // Below first point
        assert_eq!(config.get_throttle_for_load(-10.0), 100);
        // At a point
        assert_eq!(config.get_throttle_for_load(40.0), 85);
        // Between points (40→85, 60→70): at 50% load → 77.5% throttle
        assert_eq!(config.get_throttle_for_load(50.0), 78);
        // Above last point
        assert_eq!(config.get_throttle_for_load(99.0), 30);
    }
}
