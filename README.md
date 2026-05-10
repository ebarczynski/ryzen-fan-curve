# Ryzen Fan Curve — Windows 11 Tray App

Lightweight system tray application for **AMD Ryzen** CPU thermal management on Windows 11.

**Zero kernel drivers. Zero security compromises.** Uses AMD ADL + built-in Windows APIs.

## How It Works

```
CPU Temperature (AMD ADL) → Moving average → Fan curve lookup → powercfg PROCTHROTTLEMAX → Lower frequency → Less heat → Quieter fan
```

1. **Reads CPU die temperature** via AMD ADL PMLog (graphics driver — no extra driver needed)
   - `PMLOG_TEMPERATURE_CPU` (sensor 32): exact CPU die temperature
   - Falls back to `PMLOG_TEMPERATURE_GFX` (sensor 28): GPU/die temperature (same silicon on APUs)
   - Falls back to CPU load-based estimate if ADL unavailable
2. **Smooths** with configurable moving average to prevent brief spikes
3. **Looks up** the fan curve: temperature °C → max processor %
4. **Throttles** via `powercfg /setacvalueindex PROCTHROTTLEMAX` (built-in Windows tool)
5. Lower max CPU frequency → significantly less heat → fan stays quiet

### Why This Works Without Drivers

- **AMD ADL** ships with the AMD graphics driver — `atiadlxx.dll` is already on your system
- **`powercfg`** is a built-in Windows utility that controls processor P-states
- On Ryzen, `PROCTHROTTLEMAX` directly limits the max P-state, reducing both frequency and voltage (DVFS)
- Power ∝ Frequency × Voltage², so even modest throttling dramatically reduces heat output

## Architecture

```
┌──────────────────────────────────────────────────┐
│  ryzen-fan-curve.exe (tray app, ~2MB)            │
│                                                  │
│  main.rs ──► tray.rs        (UI + menu)          │
│          ──► monitor.rs     (background loop)     │
│               ├── temp/                          │
│               │   ├── adl.rs    (AMD ADL PMLog)   │
│               │   └── proxy.rs  (load estimate)   │
│               ├── cpu_load.rs (GetSystemTimes)    │
│               ├── power.rs    (powercfg)          │
│               └── config.rs   (TOML curve)        │
│          ──► autostart.rs   (Registry Run key)    │
│                                                  │
│  fan-curve.toml  (user-configurable curve)       │
└──────────────────────────────────────────────────┘
```

## Default Fan Curve (temperature-based)

| Temperature | Max Processor | Effect |
|------------|--------------|--------|
| 40–55°C | 100% | Full speed — fan is quiet here |
| 60°C | 95% | Gentle throttle — prevent fan ramp-up |
| 65°C | 90% | Light throttle |
| 70°C | 85% | Moderate throttle |
| 75°C | 75% | Noticeable throttle |
| 80°C | 65% | Aggressive throttle |
| 85°C | 50% | Heavy throttle |
| 90°C | 30% | Emergency cooling |

Edit `fan-curve.toml` to customize — changes take effect via "Reload Config" in the tray menu.

## Configuration (`fan-curve.toml`)

```toml
[control]
mode = "temperature"          # "temperature" or "load"
poll_interval_secs = 2        # How often to check temp
hysteresis_percent = 3        # Min change before adjusting
temp_smoothing = 3            # Moving average window

[[curve]]
temp_c = 40
throttle_pct = 100

[[curve]]
temp_c = 70
throttle_pct = 85

# ... add as many points as you want
```

## Build (cross-compile from WSL)

```bash
sudo apt install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu
```

## Build (native Windows)

```powershell
cargo build --release
```

## Deploy

Place these files together in one directory:
```
ryzen-fan-curve.exe
fan-curve.toml
```

Run the exe (no admin rights needed for power throttling).

## System Requirements

- Windows 11 (10.0.22621+)
- AMD Ryzen processor with Radeon graphics (ADL requires AMD graphics driver)
- No special drivers, no Memory Integrity changes, no admin elevation

## Compared to RyzenAdj

| Aspect | RyzenAdj | This App |
|--------|----------|----------|
| Driver needed | Yes (unsigned kernel driver) | **No** |
| Disable Memory Integrity | **Required** | Not needed |
| Security impact | Reduces system security | **None** |
| Temp reading | Direct SMU access | AMD ADL PMLog (driver) |
| Throttle method | SMU TDP limits | Windows PROCTHROTTLEMAX |
| Binary size | ~2MB + driver | ~2MB standalone |

## License

MIT
