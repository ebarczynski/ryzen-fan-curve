use crate::config::{Config, ProfileDef};
use anyhow::{Context, Result};
use regex::Regex;
use std::path::Path;
use tracing::{debug, info, warn};

/// Hardware state read from the system
#[derive(Debug, Clone)]
pub struct ThermalState {
    pub cpu_temp_c: f64,
    pub cpu_usage_pct: f64,
    pub current_stapm_mw: u64,
    pub current_fast_mw: u64,
    pub current_slow_mw: u64,
    pub compile_detected: bool,
    pub compile_processes: Vec<String>,
}

/// Interpolated TDP curve point
#[derive(Debug, Clone)]
pub struct TdpPoint {
    pub stapm_mw: u64,
    pub fast_mw: u64,
    pub slow_mw: u64,
}

/// Bridge info response (parsed JSON from the Python bridge)
#[derive(Debug, Clone, serde::Deserialize)]
struct BridgeInfo {
    #[serde(default)]
    cpu_temp_c: Option<f64>,
    #[serde(default)]
    thermal_limit_c: Option<f64>,
    #[serde(default)]
    stapm_limit_mw: Option<f64>,
    #[serde(default)]
    stapm_value_mw: Option<f64>,
    #[serde(default)]
    fast_limit_mw: Option<f64>,
    #[serde(default)]
    fast_value_mw: Option<f64>,
    #[serde(default)]
    slow_limit_mw: Option<f64>,
    #[serde(default)]
    slow_value_mw: Option<f64>,
    #[serde(default)]
    raw: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct BridgeApplyResponse {
    success: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    applied: Option<serde_json::Value>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct BridgeHealth {
    #[serde(default)]
    status: Option<String>,
}

/// Detect the bridge URL - try localhost first, then Windows host IP
fn bridge_url() -> String {
    // In WSL2, localhost often forwards to Windows host
    // If that doesn't work, we fall back to the Windows gateway IP
    "http://127.0.0.1:5930".to_string()
}

/// Check if the bridge is reachable
pub async fn check_bridge_health() -> Result<bool> {
    let url = format!("{}/health", bridge_url());
    debug!("Checking bridge health at {}", url);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()?;

    match client.get(&url).send().await {
        Ok(resp) => {
            if resp.status().is_success() {
                debug!("Bridge health check OK");
                return Ok(true);
            }
            debug!("Bridge health check returned status {}", resp.status());
            Ok(false)
        }
        Err(e) => {
            debug!("Bridge not reachable: {}", e);
            Ok(false)
        }
    }
}

/// Read current thermal and power state via the HTTP bridge
pub async fn read_thermal_state(config: &Config) -> Result<ThermalState> {
    let url = format!("{}/info", bridge_url());
    debug!("Reading thermal state from {}", url);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .context("Failed to create HTTP client")?;

    let resp = client
        .get(&url)
        .send()
        .await
        .context("Failed to reach ryzenadj bridge. Is the bridge service running? Run bridge/install_bridge.bat as Administrator.")?;

    if !resp.status().is_success() {
        anyhow::bail!("Bridge returned HTTP {}", resp.status());
    }

    let info: BridgeInfo = resp
        .json()
        .await
        .context("Failed to parse bridge response")?;

    if let Some(err) = &info.error {
        anyhow::bail!("Bridge error: {}", err);
    }

    let cpu_temp_c = info
        .cpu_temp_c
        .context("Bridge response missing cpu_temp_c. ryzenadj may not have admin privileges.")?;

    debug!(
        "Bridge data: temp={:.1}°C stapm={} fast={} slow={}",
        cpu_temp_c,
        info.stapm_limit_mw.unwrap_or(0.0),
        info.fast_limit_mw.unwrap_or(0.0),
        info.slow_limit_mw.unwrap_or(0.0),
    );

    // Read CPU usage from /proc/stat (native Linux, works in WSL2)
    let cpu_usage_pct = read_cpu_usage()?;

    // Check for compilation processes
    let compile_processes = detect_compile_processes(&config.auto.compile_processes);
    let compile_detected = !compile_processes.is_empty();

    Ok(ThermalState {
        cpu_temp_c,
        cpu_usage_pct,
        current_stapm_mw: info.stapm_limit_mw.unwrap_or(0.0) as u64,
        current_fast_mw: info.fast_limit_mw.unwrap_or(0.0) as u64,
        current_slow_mw: info.slow_limit_mw.unwrap_or(0.0) as u64,
        compile_detected,
        compile_processes,
    })
}

/// Apply TDP limits via the HTTP bridge
pub async fn apply_tdp_limits(config: &Config, point: &TdpPoint) -> Result<()> {
    let url = format!("{}/apply", bridge_url());

    // Clamp values
    let stapm = point
        .stapm_mw
        .clamp(config.hardware.min_tdp_mw, config.hardware.max_tdp_mw);
    let fast = point
        .fast_mw
        .clamp(config.hardware.min_tdp_mw, config.hardware.max_tdp_mw + 5000);
    let slow = point
        .slow_mw
        .clamp(config.hardware.min_tdp_mw, config.hardware.max_tdp_mw);

    info!(
        "Applying TDP limits: STAPM={}mW, Fast={}mW, Slow={}mW",
        stapm, fast, slow
    );

    let body = serde_json::json!({
        "stapm": stapm,
        "fast": fast,
        "slow": slow,
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;

    let resp = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .context("Failed to reach ryzenadj bridge for TDP adjustment")?;

    if !resp.status().is_success() {
        anyhow::bail!("Bridge returned HTTP {} for TDP adjustment", resp.status());
    }

    let result: BridgeApplyResponse = resp.json().await?;

    if !result.success {
        anyhow::bail!(
            "TDP adjustment failed: {}",
            result.error.unwrap_or_default()
        );
    }

    debug!("TDP applied successfully: {:?}", result.applied);
    Ok(())
}

/// Calculate the appropriate TDP point based on temperature and target profile
pub fn calculate_tdp_for_temp(
    current_temp_c: f64,
    profile: &ProfileDef,
    config: &Config,
) -> TdpPoint {
    let target = profile.target_temp_c;
    let throttle = config.hardware.throttle_temp_c;
    let critical = config.hardware.critical_temp_c;

    // Multi-zone interpolation
    let (stapm_factor, fast_factor, slow_factor) = if current_temp_c <= target {
        (1.0, 1.0, 1.0)
    } else if current_temp_c <= throttle {
        let ratio = (current_temp_c - target) / (throttle - target);
        let factor = 1.0 - (ratio * 0.4);
        (factor, factor, factor)
    } else if current_temp_c <= critical {
        let ratio = (current_temp_c - throttle) / (critical - throttle);
        let factor = 0.6 - (ratio * 0.4);
        (factor, factor * 0.8, factor)
    } else {
        (0.2, 0.2, 0.2)
    };

    TdpPoint {
        stapm_mw: ((profile.stapm_limit_mw as f64 * stapm_factor) as u64)
            .max(config.hardware.min_tdp_mw),
        fast_mw: ((profile.fast_limit_mw as f64 * fast_factor) as u64)
            .max(config.hardware.min_tdp_mw),
        slow_mw: ((profile.slow_limit_mw as f64 * slow_factor) as u64)
            .max(config.hardware.min_tdp_mw),
    }
}

/// Read CPU usage from /proc/stat (Linux native, works in WSL2)
static mut PREV_CPU_STATS: Option<(u64, u64)> = None;

fn read_cpu_usage() -> Result<f64> {
    let stat = std::fs::read_to_string("/proc/stat")?;
    let first_line = stat.lines().next().context("empty /proc/stat")?;

    let fields: Vec<u64> = first_line
        .split_whitespace()
        .skip(1)
        .map(|s| s.parse().unwrap_or(0))
        .collect();

    let idle = fields.get(3).copied().unwrap_or(0)
        + fields.get(4).copied().unwrap_or(0);
    let total: u64 = fields.iter().sum();

    let usage = unsafe {
        if let Some((prev_idle, prev_total)) = PREV_CPU_STATS {
            let diff_idle = idle.saturating_sub(prev_idle);
            let diff_total = total.saturating_sub(prev_total);
            if diff_total > 0 {
                (1.0 - (diff_idle as f64 / diff_total as f64)) * 100.0
            } else {
                0.0
            }
        } else {
            0.0
        }
        .min(100.0)
    };

    unsafe {
        PREV_CPU_STATS = Some((idle, total));
    }

    Ok(usage)
}

/// Detect if any compilation-related processes are running
fn detect_compile_processes(targets: &[String]) -> Vec<String> {
    let mut detected = Vec::new();

    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let pid_str = name.to_string_lossy();

            if !pid_str.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }

            let cmdline_path = format!("/proc/{}/cmdline", pid_str);
            if let Ok(cmdline) = std::fs::read_to_string(&cmdline_path) {
                let cmdline_lower = cmdline.to_lowercase();
                let cmdline_str = cmdline.replace('\0', " ");

                for target in targets {
                    let target_lower = target.to_lowercase();
                    if cmdline_lower.contains(&target_lower) {
                        if !detected.iter().any(|d: &String| d.contains(target)) {
                            let binary = cmdline_str
                                .split_whitespace()
                                .next()
                                .unwrap_or(target)
                                .to_string();
                            detected.push(format!("{}(pid={})", binary, pid_str));
                        }
                    }
                }
            }
        }
    }

    detected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_tdp_below_target() {
        let config = Config::generate_default();
        let profile = &config.profiles.balanced;
        let point = calculate_tdp_for_temp(40.0, profile, &config);
        assert_eq!(point.stapm_mw, profile.stapm_limit_mw);
    }

    #[test]
    fn test_calculate_tdp_at_critical() {
        let config = Config::generate_default();
        let profile = &config.profiles.balanced;
        let point = calculate_tdp_for_temp(96.0, profile, &config);
        assert!(point.stapm_mw <= config.hardware.min_tdp_mw + 500);
    }
}
