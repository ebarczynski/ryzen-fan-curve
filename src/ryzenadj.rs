//! RyzenAdj CLI subprocess wrapper.
//!
//! Uses ryzenadj.exe for both temperature reading and TDP control.
//! Bundled alongside the tray app executable.

use std::path::PathBuf;
use std::process::Command;

use crate::config::Config;

/// Find the ryzenadj executable path.
/// Search order: config path → next to exe → in PATH
pub fn find_ryzenadj(config: &Config) -> PathBuf {
    // 1. Explicit config path
    if let Some(ref p) = config.ryzenadj_path {
        let path = PathBuf::from(p);
        if path.exists() {
            return path;
        }
    }

    // 2. Next to our executable (bundled)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Direct: ryzenadj.exe next to us
            let path = dir.join("ryzenadj.exe");
            if path.exists() {
                return path;
            }
            // In subfolder: ryzenadj/ryzenadj.exe
            let path = dir.join("ryzenadj").join("ryzenadj.exe");
            if path.exists() {
                return path;
            }
        }
    }

    // 3. Search known install locations
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let path = PathBuf::from(local)
            .join("ryzenadj")
            .join("ryzenadj.exe");
        if path.exists() {
            return path;
        }
    }

    // 4. Assume it's in PATH
    PathBuf::from("ryzenadj.exe")
}

/// Read CPU package temperature via ryzenadj --info.
pub fn get_temperature(ryzenadj: &PathBuf) -> Result<f32, String> {
    let output = Command::new(ryzenadj)
        .arg("--info")
        .output()
        .map_err(|e| format!("Failed to execute ryzenadj: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ryzenadj --info failed (exit {:?}): {}",
            output.status.code(), stderr.trim()));
    }

    // Parse combined stdout+stderr (ryzenadj may output to either)
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{}\n{}", stdout, stderr);

    parse_temperature(&combined)
}

/// Set TDP limits via ryzenadj.
/// Sets STAPM, fast, and slow limits all to the same value.
pub fn set_tdp(ryzenadj: &PathBuf, tdp_mw: u32) -> Result<(), String> {
    let tdp_str = tdp_mw.to_string();

    log::debug!("Setting TDP to {}mW", tdp_mw);

    let output = Command::new(ryzenadj)
        .args([
            "--stapm-limit", &tdp_str,
            "--fast-limit", &tdp_str,
            "--slow-limit", &tdp_str,
        ])
        .output()
        .map_err(|e| format!("Failed to execute ryzenadj: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ryzenadj set TDP failed (exit {:?}): {}",
            output.status.code(), stderr.trim()));
    }

    Ok(())
}

/// Parse temperature from ryzenadj output.
/// Looks for lines containing temperature-related keywords and extracts
/// the first plausible CPU temperature value (20-120°C).
fn parse_temperature(output: &str) -> Result<f32, String> {
    for line in output.lines() {
        let lower = line.to_lowercase();

        // Look for temperature-related lines
        if lower.contains("temp") || lower.contains("tctl") || lower.contains("thermal") {
            if let Some(temp) = extract_cpu_temp(line) {
                return Ok(temp);
            }
        }
    }

    // Fallback: try to find any number that looks like a temp in the whole output
    // This handles cases where the label format is unexpected
    for line in output.lines() {
        // Skip lines that are clearly not temperature (limits, time constants, etc.)
        let lower = line.to_lowercase();
        if lower.contains("limit") || lower.contains("time") || lower.contains("version")
            || lower.contains("family") || lower.contains("bios")
        {
            continue;
        }
        if let Some(temp) = extract_cpu_temp(line) {
            return Ok(temp);
        }
    }

    Err("Could not find CPU temperature in ryzenadj output".into())
}

/// Extract a plausible CPU temperature (20-120°C) from a text line.
fn extract_cpu_temp(line: &str) -> Option<f32> {
    let bytes = line.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Skip until we find a digit
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }

        // Gather the number (digits and optional decimal point)
        let start = i;
        let mut has_dot = false;

        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                i += 1;
            } else if bytes[i] == b'.' && !has_dot {
                has_dot = true;
                i += 1;
            } else {
                break;
            }
        }

        let num_str = &line[start..i];
        if let Ok(val) = num_str.parse::<f32>() {
            // Plausible CPU temperature range
            if (20.0..120.0).contains(&val) {
                return Some(val);
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_temp_tctl() {
        let output = "CPU Family: Lucienne\nTctl Temperature: 55.5 °C\n";
        assert_eq!(parse_temperature(output).unwrap(), 55.5);
    }

    #[test]
    fn test_parse_temp_uppercase() {
        let output = "TCTL TEMPERATURE | 62.3\n";
        assert_eq!(parse_temperature(output).unwrap(), 62.3);
    }

    #[test]
    fn test_parse_temp_with_extra_nums() {
        let output = "Thermal Design Power: 15000 mW\nTemperature: 48.2 °C";
        assert_eq!(parse_temperature(output).unwrap(), 48.2);
    }

    #[test]
    fn test_parse_no_temp() {
        let output = "CPU Family: Lucienne\nStapm Limit: 25000\n";
        assert!(parse_temperature(output).is_err());
    }
}
