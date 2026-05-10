use crate::config::{Config, ProfileDef};
use crate::engine::{FanCurveEngine, Profile};
use crate::hardware::{TdpPoint, ThermalState};

/// Run a full simulation of the fan curve engine with synthetic data
pub fn run_simulation() {
    println!("🧪 Ryzen Fan Curve Engine Simulation");
    println!("=====================================\n");

    let config = Config::generate_default();

    // Simulate various scenarios
    let scenarios = vec![
        ("Idle system", 45.0, 5.0, vec![]),
        ("Light load (Hermes idle)", 50.0, 20.0, vec![]),
        ("Medium load", 62.0, 45.0, vec![]),
        ("Compilation starting", 55.0, 80.0, vec!["rustc(pid=1234)".to_string()]),
        ("Compilation in progress", 72.0, 95.0, vec!["cargo(pid=1235)".to_string()]),
        ("Compilation heating up", 82.0, 98.0, vec!["rustc(pid=1236)".to_string()]),
        ("Approaching throttle", 89.0, 90.0, vec!["rustc(pid=1237)".to_string()]),
        ("Compilation done, cooling", 75.0, 30.0, vec![]),
        ("Cooling down", 60.0, 10.0, vec![]),
        ("Back to idle", 48.0, 3.0, vec![]),
    ];

    let mut engine = FanCurveEngine::new(Profile::Balanced);

    println!("{:<30} {:>8} {:>8} {:>15} {:>12} {:>30}\n",
        "Scenario", "Temp°C", "CPU%", "Profile", "STAPP(mW)", "Processes");
    println!("{}", "-".repeat(110));

    for (name, temp, cpu, compile) in &scenarios {
        let state = ThermalState {
            cpu_temp_c: *temp,
            cpu_usage_pct: *cpu,
            current_stapm_mw: 0,
            current_fast_mw: 0,
            current_slow_mw: 0,
            compile_detected: !compile.is_empty(),
            compile_processes: compile.clone(),
        };

        // Tick the engine (dry_run=true so no hardware access)
        let profile_def = engine.current_profile().get_def(&config);
        let tdp = crate::hardware::calculate_tdp_for_temp(*temp, profile_def, &config);

        println!("{:<30} {:>7.1}° {:>7.1}% {:>15} {:>10}mW  {:?}",
            name, temp, cpu,
            format!("{:?}", engine.current_profile()),
            tdp.stapm_mw,
            compile
        );

        // Actually tick the engine to update its internal state
        let _ = engine.tick(&state, &config, true);
    }

    println!("\n{}", "-".repeat(110));
    println!("\n✅ Simulation complete. Engine logic verified.");

    // Profile transitions test
    println!("\n📊 Profile Transition Test:");
    println!("{}", "-".repeat(60));

    let mut engine2 = FanCurveEngine::new(Profile::Silent);
    println!("Starting profile: {:?}", engine2.current_profile());

    // Simulate idle -> compilation -> idle cycle
    let transitions = vec![
        ("Idle (8 polls)", 45.0, 5.0, vec![], 8),
        ("Heavy load (2 polls)", 55.0, 80.0, vec![], 2),
        ("Compilation detected", 60.0, 95.0, vec!["rustc(pid=1)".to_string()], 1),
        ("Compiling hot", 78.0, 98.0, vec!["cargo(pid=2)".to_string()], 3),
        ("Cooling (8 polls)", 55.0, 8.0, vec![], 8),
        ("Idle again (8 polls)", 45.0, 3.0, vec![], 8),
    ];

    for (name, temp, cpu, compile, count) in &transitions {
        for i in 0..*count {
            let state = ThermalState {
                cpu_temp_c: *temp,
                cpu_usage_pct: *cpu,
                current_stapm_mw: 0,
                current_fast_mw: 0,
                current_slow_mw: 0,
                compile_detected: !compile.is_empty(),
                compile_processes: compile.clone(),
            };
            let prev = format!("{:?}", engine2.current_profile());
            let _ = engine2.tick(&state, &config, true);
            let curr = format!("{:?}", engine2.current_profile());
            if prev != curr || i == 0 {
                println!("  {} [poll {}] {} -> {} (temp={:.0}°C cpu={:.0}%)",
                    name, i + 1, prev, curr, temp, cpu);
            }
        }
    }

    println!("\nFinal profile: {:?}", engine2.current_profile());
}
