use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Top-level configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub daemon: DaemonConfig,
    pub hardware: HardwareConfig,
    pub profiles: ProfilesConfig,
    pub auto: AutoConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonConfig {
    /// Polling interval in seconds
    #[serde(default = "default_interval")]
    pub interval_secs: u64,

    /// Log level: trace, debug, info, warn, error
    #[serde(default = "default_log_level")]
    pub log_level: String,

    /// PID file path (for daemon mode)
    #[serde(default = "default_pid_file")]
    pub pid_file: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareConfig {
    /// Path to ryzenadj.exe
    #[serde(default = "default_ryzenadj_path")]
    pub ryzenadj_path: PathBuf,

    /// Ryzen 4700U max TDP in milliwatts (25000 = 25W)
    #[serde(default = "default_max_tdp")]
    pub max_tdp_mw: u64,

    /// Ryzen 4700U min TDP in milliwatts (5000 = 5W)
    #[serde(default = "default_min_tdp")]
    pub min_tdp_mw: u64,

    /// Thermal throttle temperature in °C (start backing off)
    #[serde(default = "default_throttle_temp")]
    pub throttle_temp_c: f64,

    /// Critical temperature in °C (force minimum TDP)
    #[serde(default = "default_critical_temp")]
    pub critical_temp_c: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilesConfig {
    pub silent: ProfileDef,
    pub balanced: ProfileDef,
    pub performance: ProfileDef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileDef {
    /// Stapm (long-term) TDP limit in milliwatts
    pub stapm_limit_mw: u64,

    /// Fast (short-term boost) TDP limit in milliwatts
    pub fast_limit_mw: u64,

    /// Slow (sustained) TDP limit in milliwatts
    pub slow_limit_mw: u64,

    /// Target temperature ceiling in °C
    pub target_temp_c: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoConfig {
    /// CPU usage threshold (%) to consider "idle"
    #[serde(default = "default_idle_threshold")]
    pub idle_cpu_threshold: f64,

    /// CPU usage threshold (%) to consider "heavy load" (compilation, etc.)
    #[serde(default = "default_heavy_threshold")]
    pub heavy_cpu_threshold: f64,

    /// Number of consecutive polls at heavy load before switching to performance
    #[serde(default = "default_ramp_up_count")]
    pub ramp_up_polls: u32,

    /// Number of consecutive polls at idle before switching to silent
    #[serde(default = "default_ramp_down_count")]
    pub ramp_down_polls: u32,

    /// Process names that indicate compilation (trigger immediate performance mode)
    #[serde(default = "default_compile_processes")]
    pub compile_processes: Vec<String>,
}

// Defaults
fn default_interval() -> u64 { 3 }
fn default_log_level() -> String { "info".into() }
fn default_pid_file() -> PathBuf { "/tmp/ryzen-fan-curve.pid".into() }
fn default_ryzenadj_path() -> PathBuf {
    PathBuf::from(r"C:\Users\barcz\AppData\Local\ryzenadj\ryzenadj.exe")
}
fn default_max_tdp() -> u64 { 25000 }
fn default_min_tdp() -> u64 { 5000 }
fn default_throttle_temp() -> f64 { 90.0 }
fn default_critical_temp() -> f64 { 95.0 }
fn default_idle_threshold() -> f64 { 15.0 }
fn default_heavy_threshold() -> f64 { 60.0 }
fn default_ramp_up_count() -> u32 { 2 }
fn default_ramp_down_count() -> u32 { 8 }
fn default_compile_processes() -> Vec<String> {
    vec![
        "rustc".into(),
        "cargo".into(),
        "cc".into(),
        "c++".into(),
        "gcc".into(),
        "g++".into(),
        "make".into(),
        "cmake".into(),
        "ninja".into(),
        "ld".into(),
        "linker".into(),
        "clang".into(),
        "node".into(),       // for JS/TS builds
        "pip".into(),        // Python package builds
        "setup.py".into(),
        "buildkitd".into(),
        "docker".into(),     // docker builds
        "go".into(),         // Go compilation
    ]
}

impl Config {
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        config.validate()?;
        Ok(config)
    }

    pub fn generate_default() -> Self {
        Config {
            daemon: DaemonConfig {
                interval_secs: 3,
                log_level: "info".into(),
                pid_file: default_pid_file(),
            },
            hardware: HardwareConfig {
                ryzenadj_path: default_ryzenadj_path(),
                max_tdp_mw: 25000,
                min_tdp_mw: 5000,
                throttle_temp_c: 90.0,
                critical_temp_c: 95.0,
            },
            profiles: ProfilesConfig {
                silent: ProfileDef {
                    stapm_limit_mw: 8000,
                    fast_limit_mw: 10000,
                    slow_limit_mw: 8000,
                    target_temp_c: 60.0,
                },
                balanced: ProfileDef {
                    stapm_limit_mw: 15000,
                    fast_limit_mw: 18000,
                    slow_limit_mw: 15000,
                    target_temp_c: 75.0,
                },
                performance: ProfileDef {
                    stapm_limit_mw: 25000,
                    fast_limit_mw: 30000,
                    slow_limit_mw: 25000,
                    target_temp_c: 85.0,
                },
            },
            auto: AutoConfig {
                idle_cpu_threshold: 15.0,
                heavy_cpu_threshold: 60.0,
                ramp_up_polls: 2,
                ramp_down_polls: 8,
                compile_processes: default_compile_processes(),
            },
        }
    }

    pub fn to_toml_string(&self) -> anyhow::Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }

    fn validate(&self) -> anyhow::Result<()> {
        if self.hardware.min_tdp_mw >= self.hardware.max_tdp_mw {
            anyhow::bail!("min_tdp_mw must be less than max_tdp_mw");
        }
        if self.hardware.throttle_temp_c >= self.hardware.critical_temp_c {
            anyhow::bail!("throttle_temp_c must be less than critical_temp_c");
        }
        Ok(())
    }
}
