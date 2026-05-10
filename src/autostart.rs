//! Windows Registry auto-start management.
//!
//! Uses HKCU\Software\Microsoft\Windows\CurrentVersion\Run
//! to start the tray app at login. No elevation required.

use std::path::PathBuf;

const AUTOSTART_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_NAME: &str = "RyzenTray";

/// Check if auto-start is currently enabled.
#[cfg(target_os = "windows")]
pub fn is_enabled() -> bool {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu
        .open_subkey(AUTOSTART_KEY)
        .and_then(|key| key.get_value::<String, _>(APP_NAME))
        .is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn is_enabled() -> bool {
    false
}

/// Enable or disable auto-start at login.
#[cfg(target_os = "windows")]
pub fn set_enabled(enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    if enabled {
        // Open or create the Run key, then set our exe path
        let (key, _) = hkcu.create_subkey(AUTOSTART_KEY)?;
        let exe_path = std::env::current_exe()?;
        let path_str = exe_path.to_str().ok_or("Invalid exe path")?;
        key.set_value(APP_NAME, &path_str)?;
        log::info!("Auto-start enabled: {}", path_str);
    } else {
        // Remove the entry if it exists
        if let Ok(key) = hkcu.open_subkey_with_flags(AUTOSTART_KEY, KEY_SET_VALUE) {
            let _ = key.delete_value(APP_NAME);
        }
        log::info!("Auto-start disabled");
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn set_enabled(_enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}

/// Get the path used for auto-start (for display purposes).
#[cfg(target_os = "windows")]
pub fn get_autostart_path() -> Option<PathBuf> {
    use winreg::enums::*;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu
        .open_subkey(AUTOSTART_KEY)
        .and_then(|key| key.get_value::<String, _>(APP_NAME))
        .ok()
        .map(PathBuf::from)
}

#[cfg(not(target_os = "windows"))]
pub fn get_autostart_path() -> Option<PathBuf> {
    None
}
