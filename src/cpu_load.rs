//! CPU load monitoring via GetSystemTimes() — kernel32 FFI.
//!
//! No PDH, no performance counters, no WMI, no drivers.
//! Just a single kernel32.dll call.

/// FILETIME struct (two u32s making a u64 of 100ns intervals).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    dw_low_date_time: u32,
    dw_high_date_time: u32,
}

impl FileTime {
    fn to_u64(&self) -> u64 {
        ((self.dw_high_date_time as u64) << 32) | (self.dw_low_date_time as u64)
    }
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(
        idle_time: *mut FileTime,
        kernel_time: *mut FileTime,
        user_time: *mut FileTime,
    ) -> i32;
}

#[cfg(not(target_os = "windows"))]
unsafe fn GetSystemTimes(_: *mut FileTime, _: *mut FileTime, _: *mut FileTime) -> i32 {
    0
}

pub struct CpuLoadMonitor {
    prev_idle: u64,
    prev_total: u64,
    smoothed_load: f32,
    ema_alpha: f32,
}

impl CpuLoadMonitor {
    pub fn new(ema_alpha: f32) -> Result<Self, String> {
        let (idle, total) = Self::read_times();
        Ok(Self {
            prev_idle: idle,
            prev_total: total,
            smoothed_load: 0.0,
            ema_alpha: ema_alpha.clamp(0.01, 1.0),
        })
    }

    /// Read kernel idle/kernel/user times.
    /// kernel includes idle, so total = kernel + user.
    fn read_times() -> (u64, u64) {
        let mut idle = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();

        unsafe {
            GetSystemTimes(&mut idle, &mut kernel, &mut user);
        }

        let idle_val = idle.to_u64();
        let total = kernel.to_u64() + user.to_u64(); // kernel already includes idle
        (idle_val, total)
    }

    /// Read current CPU load % with EMA smoothing. Returns 0.0–100.0.
    pub fn read_load(&mut self) -> f32 {
        let (idle, total) = Self::read_times();

        let delta_idle = idle.saturating_sub(self.prev_idle);
        let delta_total = total.saturating_sub(self.prev_total);

        self.prev_idle = idle;
        self.prev_total = total;

        let instant_load = if delta_total > 0 {
            (1.0 - (delta_idle as f32 / delta_total as f32)) * 100.0
        } else {
            0.0
        };

        // Clamp to [0, 100] (floating point safety)
        let instant_load = instant_load.clamp(0.0, 100.0);

        // Exponential moving average
        self.smoothed_load =
            self.ema_alpha * instant_load + (1.0 - self.ema_alpha) * self.smoothed_load;

        self.smoothed_load.clamp(0.0, 100.0)
    }

    #[allow(dead_code)]
    pub fn smoothed_load(&self) -> f32 {
        self.smoothed_load
    }
}
