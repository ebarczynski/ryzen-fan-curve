use crate::config::{Config, ProfileDef};
use crate::hardware::{self, TdpPoint, ThermalState};
use std::fmt;
use tracing::{debug, info};

/// Active operating profile
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Silent,
    Balanced,
    Performance,
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Profile::Silent => write!(f, "Silent"),
            Profile::Balanced => write!(f, "Balanced"),
            Profile::Performance => write!(f, "Performance"),
        }
    }
}

impl Profile {
    pub fn get_def<'a>(&self, config: &'a Config) -> &'a ProfileDef {
        match self {
            Profile::Silent => &config.profiles.silent,
            Profile::Balanced => &config.profiles.balanced,
            Profile::Performance => &config.profiles.performance,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "silent" => Some(Profile::Silent),
            "balanced" => Some(Profile::Balanced),
            "performance" => Some(Profile::Performance),
            _ => None,
        }
    }
}

/// Fan curve engine state
pub struct FanCurveEngine {
    current_profile: Profile,
    heavy_poll_count: u32,
    idle_poll_count: u32,
    last_applied: Option<TdpPoint>,
    temp_history: Vec<f64>,
    history_size: usize,
}

impl FanCurveEngine {
    pub fn new(initial_profile: Profile) -> Self {
        Self {
            current_profile: initial_profile,
            heavy_poll_count: 0,
            idle_poll_count: 0,
            last_applied: None,
            temp_history: Vec::with_capacity(10),
            history_size: 5,
        }
    }

    /// Run one iteration of the fan curve logic
    pub async fn tick(
        &mut self,
        state: &ThermalState,
        config: &Config,
        dry_run: bool,
    ) -> anyhow::Result<()> {
        self.temp_history.push(state.cpu_temp_c);
        if self.temp_history.len() > self.history_size {
            self.temp_history.remove(0);
        }

        let smoothed_temp = self.smoothed_temp();
        self.update_profile(state, config);

        let profile_def = self.current_profile.get_def(config);
        let tdp_point = hardware::calculate_tdp_for_temp(smoothed_temp, profile_def, config);

        info!(
            "[{}] temp={:.1}°C (smoothed={:.1}°C) cpu={:.1}% compile={:?} -> TDP: STAPM={}mW Fast={}mW Slow={}mW",
            self.current_profile,
            state.cpu_temp_c,
            smoothed_temp,
            state.cpu_usage_pct,
            state.compile_processes,
            tdp_point.stapm_mw,
            tdp_point.fast_mw,
            tdp_point.slow_mw,
        );

        if self.should_apply(&tdp_point) {
            if dry_run {
                info!(
                    "[DRY RUN] Would apply TDP limits: STAPM={}mW, Fast={}mW, Slow={}mW",
                    tdp_point.stapm_mw, tdp_point.fast_mw, tdp_point.slow_mw
                );
            } else {
                hardware::apply_tdp_limits(config, &tdp_point).await?;
            }
            self.last_applied = Some(tdp_point.clone());
        } else {
            debug!("TDP unchanged, skipping apply");
        }

        Ok(())
    }

    fn update_profile(&mut self, state: &ThermalState, config: &Config) {
        let auto = &config.auto;

        if state.compile_detected {
            if self.current_profile != Profile::Performance {
                info!(
                    "🔥 Compilation detected: {} -> switching to Performance",
                    state.compile_processes.join(", ")
                );
                self.current_profile = Profile::Performance;
                self.heavy_poll_count = 0;
                self.idle_poll_count = 0;
            }
            return;
        }

        if state.cpu_usage_pct >= auto.heavy_cpu_threshold {
            self.heavy_poll_count += 1;
            self.idle_poll_count = 0;

            if self.heavy_poll_count >= auto.ramp_up_polls
                && self.current_profile != Profile::Performance
            {
                info!(
                    "📈 Heavy load for {} polls (cpu={:.1}%) -> switching to Performance",
                    self.heavy_poll_count, state.cpu_usage_pct
                );
                self.current_profile = Profile::Performance;
                self.heavy_poll_count = 0;
            }
        } else if state.cpu_usage_pct <= auto.idle_cpu_threshold {
            self.idle_poll_count += 1;
            self.heavy_poll_count = 0;

            if self.idle_poll_count >= auto.ramp_down_polls {
                match self.current_profile {
                    Profile::Performance => {
                        info!(
                            "📉 Idle for {} polls -> switching to Balanced",
                            self.idle_poll_count
                        );
                        self.current_profile = Profile::Balanced;
                    }
                    Profile::Balanced => {
                        info!(
                            "📉 Idle for {} polls -> switching to Silent",
                            self.idle_poll_count
                        );
                        self.current_profile = Profile::Silent;
                    }
                    Profile::Silent => {}
                }
                self.idle_poll_count = 0;
            }
        } else {
            self.heavy_poll_count = 0;
            self.idle_poll_count = 0;
        }
    }

    fn smoothed_temp(&self) -> f64 {
        if self.temp_history.is_empty() {
            return 50.0;
        }

        let _n = self.temp_history.len();
        let mut weighted_sum = 0.0;
        let mut weight_total = 0.0;

        for (i, &temp) in self.temp_history.iter().enumerate() {
            let weight = (i + 1) as f64;
            weighted_sum += temp * weight;
            weight_total += weight;
        }

        weighted_sum / weight_total
    }

    fn should_apply(&self, new_point: &TdpPoint) -> bool {
        match &self.last_applied {
            None => true,
            Some(last) => {
                let threshold = 500;
                (new_point.stapm_mw as i64 - last.stapm_mw as i64).unsigned_abs() > threshold
                    || (new_point.fast_mw as i64 - last.fast_mw as i64).unsigned_abs()
                        > threshold
                    || (new_point.slow_mw as i64 - last.slow_mw as i64).unsigned_abs()
                        > threshold
            }
        }
    }

    pub fn current_profile(&self) -> Profile {
        self.current_profile
    }

    pub fn set_profile(&mut self, profile: Profile) {
        if self.current_profile != profile {
            info!(
                "Profile manually changed: {} -> {}",
                self.current_profile, profile
            );
            self.current_profile = profile;
            self.heavy_poll_count = 0;
            self.idle_poll_count = 0;
        }
    }
}
