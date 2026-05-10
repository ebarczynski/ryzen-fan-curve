# Ryzen Fan Curve — Windows 11 Tray App

Lightweight system tray application for **AMD Ryzen** CPU thermal management on Windows 11.

**Zero kernel drivers. Zero security compromises.** Uses only built-in Windows APIs.

## How It Works

```
CPU Load → EMA smoothing → Fan curve lookup → powercfg PROCTHROTTLEMAX → Lower frequency → Less heat → Quieter fan
```

1. **Reads CPU load** via `GetSystemTimes()` (kernel32 — no driver needed)
2. **Smooths** with exponential moving average (configurable alpha)
3. **Looks up** the fan curve: CPU load % → max processor %
4. **Throttles** via `powercfg /setacvalueindex PROCTHROTTLEMAX` (built-in Windows tool)
5. Lower max CPU frequency → significantly less heat → fan stays quiet

### Why This Works Without Drivers

- **`GetSystemTimes()`** is a standard kernel32 API available since Windows 2000
- **`powercfg`** is a built-in Windows utility that controls processor P-states
- On Ryzen, `PROCTHROTTLEMAX` directly limits the max P-state, reducing both frequency and voltage (DVFS)
- Power ∝ Frequency × Voltage², so even modest throttling dramatically reduces heat output

## Architecture

```
┌─────────────────────────────────────────────┐
│  ryzen-fan-curve.exe (tray app, ~2MB)       │
│                                             │
│  main.rs ──► tray.rs      (UI + menu)       │
│          ──► monitor.rs   (background loop)  │
│               ├── cpu_load.rs (GetSystemTimes)
│               ├── power.rs    (powercfg)     │
│               └── config.rs   (TOML curve)   │
│          ──► autostart.rs (Registry Run key) │
│                                             │
│  fan-curve.toml  (user-configurable curve)  │
└─────────────────────────────────────────────┘
```

## Default Fan Curve

| CPU Load | Max Processor |
|----------|--------------|
| 0–20%    | 100%         |
| 40%      | 85%          |
| 60%      | 70%          |
| 80%      | 50%          |
| 95%      | 30%          |

Edit `fan-curve.toml` to customize — changes take effect via "Reload Config" in the tray menu.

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
- AMD Ryzen processor
- No special drivers, no Memory Integrity changes, no admin elevation

## Compared to RyzenAdj

| Aspect | RyzenAdj | This App |
|--------|----------|----------|
| Driver needed | Yes (unsigned kernel driver) | **No** |
| Disable Memory Integrity | **Required** | Not needed |
| Security impact | Reduces system security | **None** |
| Temp reading | Direct SMU access | N/A (load-based) |
| Throttle method | SMU TDP limits | Windows PROCTHROTTLEMAX |
| Binary size | ~2MB + driver | ~2MB standalone |

## License

MIT
