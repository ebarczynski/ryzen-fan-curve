# Ryzen Tray

Windows 11 system tray app that manages Ryzen CPU TDP based on temperature.

Monitors CPU temperature via [RyzenAdj](https://github.com/FlyGoat/RyzenAdj) and adjusts power limits according to a configurable fan curve. Designed for the Ryzen 4700U (Lucienne) to reduce fan noise by proactively throttling TDP before temperatures spike.

## Features

- 🌡 **Temperature-driven TDP control** — linear interpolation between configurable curve points
- 🔇 **Fan noise reduction** — proactively limits TDP before temps ramp up
- 📊 **System tray status** — live temp & TDP display in tooltip and menu
- ⏸ **Pause/Resume** — disable control without closing the app
- 📝 **Live config reload** — edit `fan-curve.toml` and reload from the tray menu
- 🚀 **Auto-start** — optional login auto-start via Registry Run key
- 🪶 **Lightweight** — ~2-5 MB binary, ~5-10 MB RAM, zero CPU when idle

## Tech Stack

| Component | Technology |
|-----------|-----------|
| Language | Rust |
| System tray | `tray-icon` crate (Win32 Shell_NotifyIconW) |
| Temp & TDP | RyzenAdj CLI subprocess |
| Config | TOML + serde |
| Auto-start | Windows Registry (HKCU\...\Run) via `winreg` |

## Prerequisites

- **Windows 11** (64-bit)
- **RyzenAdj v0.14+** — download from [releases](https://github.com/FlyGoat/RyzenAdj/releases)
- **Admin privileges** — required for RyzenAdj SMU access

## Build

### From Windows (recommended)

```powershell
# Install Rust if needed
# https://rustup.rs

# Clone and build
git clone <repo-url>
cd ryzen-fan-curve
cargo build --release

# Output: target/release/ryzen-tray.exe
```

### From WSL (cross-compilation)

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu
```

## Install

1. Copy `ryzen-tray.exe` to your preferred location (e.g., `C:\Tools\RyzenTray\`)
2. Copy `ryzenadj.exe` to the same directory (or set `ryzenadj_path` in config)
3. Copy `fan-curve.toml` to the same directory
4. **Right-click → Run as administrator** (required for SMU access)
5. Optionally enable auto-start from the tray menu

## Configuration

Edit `fan-curve.toml` (next to the exe or in `%APPDATA%\RyzenTray\`):

```toml
poll_interval_secs = 2
hysteresis = 2.0

[[curve]]
temp = 40
tdp = 25000  # 25W when cool

[[curve]]
temp = 60
tdp = 15000  # 15W

[[curve]]
temp = 80
tdp = 5000   # 5W heavy throttle
```

## Tray Menu

| Item | Action |
|------|--------|
| Status | Shows current temp / TDP (read-only) |
| Disable / Enable | Pause or resume fan curve control |
| Edit Config | Opens `fan-curve.toml` in default editor |
| Reload Config | Re-reads config without restarting |
| Auto-start on Login | Toggle Windows auto-start |
| Quit | Exit the app |

## Architecture

```
┌─────────────────────────────────────┐
│         Main Thread                 │
│    ┌──────────────────────┐         │
│    │   Tray Icon + Menu   │         │
│    │   (tray-icon crate)  │         │
│    └──────────┬───────────┘         │
│               │ 100ms poll          │
│    ┌──────────▼───────────┐         │
│    │   Event Loop         │         │
│    │   - Menu events      │         │
│    │   - Tooltip updates  │         │
│    └──────────────────────┘         │
├─────────────────────────────────────┤
│       Monitor Thread                │
│    ┌──────────────────────┐         │
│    │  Every N seconds:    │         │
│    │  1. Read temp        │─────────┼──► ryzenadj --info
│    │  2. Lookup curve     │         │
│    │  3. Apply TDP        │─────────┼──► ryzenadj --stapm-limit ...
│    │  4. Update state     │         │
│    └──────────────────────┘         │
│    Shared via Arc<Mutex<AppState>>  │
└─────────────────────────────────────┘
```

## License

MIT
