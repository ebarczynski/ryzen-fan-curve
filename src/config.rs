use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Fan curve configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Path to ryzenadj executable (default: search next to this exe, then PATH)
    pub ryzenadj_path: Option<String>,

    /// Polling interval in seconds
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,

    /// Hysteresis: minimum temperature change (°C) before adjusting TDP.
    /// Prevents rapid oscillation at curve boundaries.
    #[serde(default = "default_hysteresis")]
    pub hysteresis: f32,

    /// Fan curve points sorted by temperature.
    /// Higher temp → lower TDP (thermal throttling).
    /// Lower temp → higher TDP (full performance when cool).
    pub curve: Vec<CurvePoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurvePoint {
    /// Temperature threshold in °C
    pub temp: f32,
    /// TDP limit in milliwatts (e.g., 25000 = 25W)
    pub tdp: u32,
}

fn default_poll_interval() -> u64 {
    2
}

fn default_hysteresis() -> f32 {
    2.0
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ryzenadj_path: None,
            poll_interval_secs: 2,
            hysteresis: 2.0,
            curve: vec![
                CurvePoint { temp: 40.0, tdp: 25000 },
                CurvePoint { temp: 50.0, tdp: 20000 },
                CurvePoint { temp: 60.0, tdp: 15000 },
                CurvePoint { temp: 70.0, tdp: 10000 },
                CurvePoint { temp: 80.0, tdp: 5000 },
            ],
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let content = fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        fs::write(path, content)?;
        Ok(())
    }

    /// Look up TDP for a given temperature by linearly interpolating the curve.
    /// Below the lowest point → use that TDP. Above the highest → use that TDP.
    pub fn tdp_for_temp(&self, temp: f32) -> u32 {
        if self.curve.is_empty() {
            return 25000;
        }

        let mut sorted = self.curve.clone();
        sorted.sort_by(|a, b| a.temp.partial_cmp(&b.temp).unwrap_or(std::cmp::Ordering::Equal));

        // Below the lowest temperature point → highest TDP (coolest = max power)
        if temp <= sorted[0].temp {
            return sorted[0].tdp;
        }

        // Above the highest → lowest TDP (hottest = heavy throttle)
        if temp >= sorted.last().unwrap().temp {
            return sorted.last().unwrap().tdp;
        }

        // Linear interpolation between the two bracketing points
        for i in 0..sorted.len() - 1 {
            if temp >= sorted[i].temp && temp <= sorted[i + 1].temp {
                let fraction =
                    (temp - sorted[i].temp) / (sorted[i + 1].temp - sorted[i].temp);
                let tdp_low = sorted[i].tdp as f64;
                let tdp_high = sorted[i + 1].tdp as f64;
                // Higher temp → lower TDP, so we interpolate inversely
                return (tdp_low + (tdp_high - tdp_low) * fraction as f64) as u32;
            }
        }

        sorted.last().unwrap().tdp
    }
}

/// Find the config file path. Searches:
/// 1. Next to the executable
/// 2. In %APPDATA%/RyzenTray/ (Windows)
/// 3. Falls back to exe directory
pub fn find_config_path() -> PathBuf {
    // Try next to executable first
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("fan-curve.toml");
            if candidate.exists() {
                return candidate;
            }
        }
    }

    // Try %APPDATA%/RyzenTray/
    if let Some(appdata) = dirs_appdata() {
        let dir = PathBuf::from(appdata).join("RyzenTray");
        let candidate = dir.join("fan-curve.toml");
        if candidate.exists() {
            return candidate;
        }
        // Create and return default path
        let _ = fs::create_dir_all(&dir);
        return candidate;
    }

    // Fallback: next to exe
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("fan-curve.toml");
        }
    }

    PathBuf::from("fan-curve.toml")
}

#[cfg(target_os = "windows")]
fn dirs_appdata() -> Option<String> {
    std::env::var("APPDATA").ok()
}

#[cfg(not(target_os = "windows"))]
fn dirs_appdata() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tdp_interpolation() {
        let config = Config::default();

        // Below range → max TDP
        assert_eq!(config.tdp_for_temp(30.0), 25000);

        // At exact points
        assert_eq!(config.tdp_for_temp(40.0), 25000);
        assert_eq!(config.tdp_for_temp(50.0), 20000);
        assert_eq!(config.tdp_for_temp(80.0), 5000);

        // Above range → min TDP
        assert_eq!(config.tdp_for_temp(90.0), 5000);

        // Between points (linear interpolation)
        // At 45°C: halfway between 25000 and 20000 → 22500
        assert_eq!(config.tdp_for_temp(45.0), 22500);

        // At 65°C: halfway between 15000 and 10000 → 12500
        assert_eq!(config.tdp_for_temp(65.0), 12500);
    }
}
