# 🌀 Ryzen Fan Curve Daemon

Thermal management daemon for AMD Ryzen 4700U mini PCs running under WSL2 on Windows 11.

Dynamically adjusts CPU power limits (TDP) via `ryzenadj` to control fan speed — silent at idle, full power during compilation.

## Architecture

```
WSL2 (Ubuntu)                     Windows 11
┌───────────────────┐             ┌───────────────────────┐
│  ryzen-fan-curve  │───HTTP────▶│  ryzenadj_bridge.ps1  │
│  (Rust daemon)    │◀──JSON────│  (SYSTEM privileges)  │
│                   │             │         │             │
│  /proc/stat       │             │    ryzenadj.exe       │──▶ Ryzen 4700U
│  /proc/*/cmdline  │             │    (v0.17.0)          │    SMU/PMU
└───────────────────┘             └───────────────────────┘
       port 5930                      Task Scheduler
```

**Why the bridge?** WSL2 cannot pass Windows admin privileges to child `.exe` processes. The bridge runs as a Windows Scheduled Task with SYSTEM privileges.

## Quick Start

### 1. Build the Rust daemon

```bash
cd ~/projects/ryzen-fan-curve
cargo build --release
```

### 2. Install the Windows bridge

Open **Command Prompt as Administrator** and run:

```cmd
\\wsl.localhost\Ubuntu\home\ed\projects\ryzen-fan-curve\bridge\install_bridge.bat
```

Or open the folder in Explorer: `\\wsl.localhost\Ubuntu\home\ed\projects\ryzen-fan-curve\bridge\` and right-click `install_bridge.bat` → **Run as Administrator**.

### 3. Test

```bash
# Test simulation (no hardware needed)
./target/release/ryzen-fan-curve --simulate

# Test with real hardware
./target/release/ryzen-fan-curve --dry-run --verbose --once

# Run for real
./target/release/ryzen-fan-curve
```

## Profiles

| Profile | STAPM | Fast Boost | Slow | Target Temp | Use Case |
|---------|-------|------------|------|-------------|----------|
| **Silent** | 8W | 10W | 8W | 60°C | Idle, Hermes agent waiting |
| **Balanced** | 15W | 18W | 15W | 75°C | Normal operation |
| **Performance** | 25W | 30W | 25W | 85°C | Compilation, heavy tasks |

### Auto Mode (default)

- 🔥 **Compilation detected** → **immediate Performance**
- 📈 CPU > 60% for 6s → Performance
- 📉 CPU < 15% for 24s → Balanced → Silent
- 🌡️ Approaching 90°C → gradual TDP reduction
- 🚨 Critical 95°C → minimum TDP

## CLI

```
ryzen-fan-curve [OPTIONS]

Options:
  -c, --config <CONFIG>        Config file [default: fan-curve.toml]
  -p, --profile <PROFILE>      silent, balanced, performance, auto [default: auto]
      --once                   Run once and exit
  -v, --verbose                Verbose logging
      --dry-run                Show actions without hardware changes
      --simulate               Simulation mode (no hardware needed)
```

## Bridge Management

```cmd
:: Start bridge
schtasks /run /tn "RyzenAdjBridge"

:: Stop bridge
schtasks /end /tn "RyzenAdjBridge"

:: Remove bridge
bridge\uninstall_bridge.bat

:: Check bridge status
schtasks /query /tn "RyzenAdjBridge"

:: Manual test (from Admin PowerShell)
Invoke-WebRequest http://127.0.0.1:5930/health -UseBasicParsing
Invoke-WebRequest http://127.0.0.1:5930/info -UseBasicParsing
```

## Tuning

Edit `fan-curve.toml` (generated on first run):

```toml
# Fan still noisy? Lower these:
[profiles.silent]
stapm_limit_mw = 6000

# CPU throttling? Raise these:
[profiles.performance]
stapm_limit_mw = 25000

[hardware]
throttle_temp_c = 92.0
```

## License

MIT
