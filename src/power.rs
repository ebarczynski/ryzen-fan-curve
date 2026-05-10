//! CPU throttling via Windows powercfg.exe (built-in, always available).
//!
//! No kernel drivers. Uses PROCTHROTTLEMAX to cap max processor frequency.
//! powercfg.exe lives in %SystemRoot%\System32 — always present on Windows.
//!
//! All subprocess calls use CREATE_NO_WINDOW (0x08000000) to prevent
//! console windows from flashing and stealing focus.

use std::os::windows::process::CommandExt;
use std::process::Command;

// CREATE_NO_WINDOW — prevents console window from appearing
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// powercfg GUID aliases (Windows built-in, locale-independent)
const SUB_PROCESSOR: &str = "SUB_PROCESSOR";
const PROCTHROTTLEMAX: &str = "PROCTHROTTLEMAX";

pub struct PowerManager {
    original_ac_max: u32,
    original_dc_max: u32,
    current_throttle: u8,
    restored: bool,
}

impl PowerManager {
    /// Initialize: read and save the current PROCTHROTTLEMAX values.
    pub fn new() -> Result<Self, String> {
        let (ac, dc) = Self::read_current_max()?;
        log::info!("Original throttle: AC={}%, DC={}%", ac, dc);
        Ok(Self {
            original_ac_max: ac,
            original_dc_max: dc,
            current_throttle: 100,
            restored: false,
        })
    }

    /// Parse powercfg /query output for current AC/DC throttle values.
    fn read_current_max() -> Result<(u32, u32), String> {
        let output = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/query", "SCHEME_CURRENT", SUB_PROCESSOR, PROCTHROTTLEMAX])
            .output()
            .map_err(|e| format!("Failed to run powercfg: {e}"))?;

        if !output.status.success() {
            return Err(format!(
                "powercfg /query failed: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        let text = String::from_utf8_lossy(&output.stdout);
        let mut ac = 100u32;
        let mut dc = 100u32;

        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("Current AC Power Setting Index:") {
                ac = Self::parse_hex_value(trimmed);
            } else if trimmed.starts_with("Current DC Power Setting Index:") {
                dc = Self::parse_hex_value(trimmed);
            }
        }

        Ok((ac, dc))
    }

    /// Parse "Current AC Power Setting Index: 0x00000064" → 100
    fn parse_hex_value(line: &str) -> u32 {
        line.split(':')
            .nth(1)
            .and_then(|v| v.trim().strip_prefix("0x").or_else(|| v.trim().strip_prefix("0X")))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .unwrap_or(100)
    }

    /// Set max processor state for both AC and DC (0–100%).
    /// Clamps to minimum 5% to avoid bricking the system.
    pub fn set_max_processor_percent(&mut self, percent: u8) -> Result<(), String> {
        let percent = percent.clamp(5, 100);
        if percent == self.current_throttle {
            return Ok(());
        }

        // Set AC value
        let ac_out = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/setacvalueindex",
                "SCHEME_CURRENT",
                SUB_PROCESSOR,
                PROCTHROTTLEMAX,
                &percent.to_string(),
            ])
            .output()
            .map_err(|e| format!("powercfg setac failed: {e}"))?;

        if !ac_out.status.success() {
            return Err(format!(
                "powercfg setacvalueindex failed: {}",
                String::from_utf8_lossy(&ac_out.stderr)
            ));
        }

        // Set DC value
        let dc_out = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/setdcvalueindex",
                "SCHEME_CURRENT",
                SUB_PROCESSOR,
                PROCTHROTTLEMAX,
                &percent.to_string(),
            ])
            .output()
            .map_err(|e| format!("powercfg setdc failed: {e}"))?;

        if !dc_out.status.success() {
            return Err(format!(
                "powercfg setdcvalueindex failed: {}",
                String::from_utf8_lossy(&dc_out.stderr)
            ));
        }

        // Apply changes
        let apply_out = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/setactive", "SCHEME_CURRENT"])
            .output()
            .map_err(|e| format!("powercfg setactive failed: {e}"))?;

        if !apply_out.status.success() {
            return Err(format!(
                "powercfg setactive failed: {}",
                String::from_utf8_lossy(&apply_out.stderr)
            ));
        }

        log::info!("Throttle set to {}% (was {}%)", percent, self.current_throttle);
        self.current_throttle = percent;
        Ok(())
    }

    pub fn current_throttle(&self) -> u8 {
        self.current_throttle
    }

    /// Restore original power settings. Called on Drop.
    pub fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;

        let _ = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/setacvalueindex",
                "SCHEME_CURRENT",
                SUB_PROCESSOR,
                PROCTHROTTLEMAX,
                &self.original_ac_max.to_string(),
            ])
            .output();

        let _ = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/setdcvalueindex",
                "SCHEME_CURRENT",
                SUB_PROCESSOR,
                PROCTHROTTLEMAX,
                &self.original_dc_max.to_string(),
            ])
            .output();

        let _ = Command::new("powercfg")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/setactive", "SCHEME_CURRENT"])
            .output();

        log::info!(
            "Restored original throttle: AC={}%, DC={}%",
            self.original_ac_max,
            self.original_dc_max
        );
    }
}

impl Drop for PowerManager {
    fn drop(&mut self) {
        self.restore();
    }
}
