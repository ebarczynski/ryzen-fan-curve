mod cli;
mod config;
mod engine;
mod hardware;
mod simulation;

use clap::Parser;
use config::Config;
use engine::{FanCurveEngine, Profile};
use std::io::Write;
use tracing::{debug, error, info, warn};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = cli::Args::parse();

    // Initialize logging
    let log_level = if args.verbose { "debug" } else { "info" };
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new(log_level)),
        )
        .with_target(false)
        .with_thread_ids(false)
        .init();

    info!("🌀 Ryzen Fan Curve Daemon v0.1.0");
    info!("   Ryzen 4700U Mini PC Thermal Manager");

    // Simulation mode: test engine logic without hardware
    if args.simulate {
        simulation::run_simulation();
        return Ok(());
    }

    // Load or generate config
    let config = if std::path::Path::new(&args.config).exists() {
        info!("Loading config from {}", args.config);
        Config::load(&args.config)?
    } else {
        info!("Generating default config at {}", args.config);
        let config = Config::generate_default();
        let toml_str = config.to_toml_string()?;
        let mut file = std::fs::File::create(&args.config)?;
        file.write_all(toml_str.as_bytes())?;
        info!("Default config written to {}", args.config);
        config
    };

    // Determine initial profile
    let initial_profile = if args.profile == "auto" {
        Profile::Balanced
    } else {
        Profile::from_str(&args.profile).unwrap_or_else(|| {
            warn!("Unknown profile '{}', using Balanced", args.profile);
            Profile::Balanced
        })
    };

    info!("Initial profile: {} (auto={})", initial_profile, args.profile == "auto");
    info!("Poll interval: {}s", config.daemon.interval_secs);

    if args.dry_run {
        info!("🏃 DRY RUN MODE - no hardware changes will be made");
    }

    // Check bridge connectivity
    info!("Checking ryzenadj bridge at http://127.0.0.1:5930 ...");
    match hardware::check_bridge_health().await {
        Ok(true) => info!("✅ Bridge is reachable"),
        Ok(false) | Err(_) => {
            error!("❌ Bridge is NOT reachable at http://127.0.0.1:5930");
            error!("   The bridge must be running on Windows with admin privileges.");
            error!("   Install it by running bridge/install_bridge.bat as Administrator.");
            error!("");
            error!("   Or start manually from an Admin PowerShell:");
            error!("   cd C:\\path\\to\\bridge && python ryzenadj_bridge.py");
            if !args.dry_run {
                anyhow::bail!("Bridge not available. Use --dry-run to test without hardware.");
            }
        }
    }

    // Create engine
    let mut engine = FanCurveEngine::new(initial_profile);

    // Main loop
    let interval = tokio::time::Duration::from_secs(config.daemon.interval_secs);
    let mut tick_interval = tokio::time::interval(interval);

    // First tick immediately
    tick_interval.tick().await;

    loop {
        tick_interval.tick().await;

        match hardware::read_thermal_state(&config).await {
            Ok(state) => {
                debug!(
                    "Thermal state: temp={:.1}°C cpu={:.1}% compile={:?}",
                    state.cpu_temp_c, state.cpu_usage_pct, state.compile_processes
                );

                if let Err(e) = engine.tick(&state, &config, args.dry_run).await {
                    error!("Engine tick failed: {}", e);
                }
            }
            Err(e) => {
                error!("Failed to read thermal state: {}", e);
            }
        }

        if args.once {
            info!("--once flag set, exiting after first tick");
            break;
        }
    }

    Ok(())
}
