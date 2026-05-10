use clap::Parser;

#[derive(Parser, Debug)]
#[command(name = "ryzen-fan-curve")]
#[command(about = "Thermal management daemon for Ryzen 4700U mini PCs (WSL2)")]
#[command(version)]
pub struct Args {
    /// Path to config file
    #[arg(short, long, default_value = "fan-curve.toml")]
    pub config: String,

    /// Profile to use: silent, balanced, performance, auto
    #[arg(short, long, default_value = "auto")]
    pub profile: String,

    /// Run once and exit (don't daemonize)
    #[arg(long)]
    pub once: bool,

    /// Verbose logging
    #[arg(short, long)]
    pub verbose: bool,

    /// Custom path to ryzenadj.exe
    #[arg(long)]
    pub ryzenadj_path: Option<String>,

    /// Dry run: show what would happen without changing hardware
    #[arg(long)]
    pub dry_run: bool,

    /// Run simulation mode (no hardware needed, tests engine logic)
    #[arg(long)]
    pub simulate: bool,
}
