//! CPU throttling via Windows Power Management API (powrprof.dll).
//!
//! Direct FFI — no subprocess, no CMD popup, instant application.
//! Uses PowerWriteACValueIndex / PowerSetActiveScheme to set PROCTHROTTLEMAX.

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

// SUB_PROCESSOR: {54533251-82BE-4824-96C1-47B60B740D00}
const GUID_SUB_PROCESSOR: Guid = Guid {
    data1: 0x54533251,
    data2: 0x82be,
    data3: 0x4824,
    data4: [0x96, 0xc1, 0x47, 0xb6, 0x0b, 0x74, 0x0d, 0x00],
};

// PROCTHROTTLEMAX: {BC5038F7-23E0-4960-96DA-33ABAF5935EC}
const GUID_PROCTHROTTLEMAX: Guid = Guid {
    data1: 0xbc5038f7,
    data2: 0x23e0,
    data3: 0x4960,
    data4: [0x96, 0xda, 0x33, 0xab, 0xaf, 0x59, 0x35, 0xec],
};

const ERROR_SUCCESS: u32 = 0;

// ── FFI bindings ──────────────────────────────────────────

#[link(name = "powrprof")]
extern "system" {
    fn PowerGetActiveScheme(
        root_key: *mut std::ffi::c_void,
        policy_guid: *mut *mut Guid,
    ) -> u32;

    fn PowerWriteACValueIndex(
        root_key: *mut std::ffi::c_void,
        scheme: *const Guid,
        subgroup: *const Guid,
        setting: *const Guid,
        value: u32,
    ) -> u32;

    fn PowerWriteDCValueIndex(
        root_key: *mut std::ffi::c_void,
        scheme: *const Guid,
        subgroup: *const Guid,
        setting: *const Guid,
        value: u32,
    ) -> u32;

    fn PowerSetActiveScheme(
        root_key: *mut std::ffi::c_void,
        scheme: *const Guid,
    ) -> u32;

    fn PowerReadACValue(
        root_key: *mut std::ffi::c_void,
        scheme: *const Guid,
        subgroup: *const Guid,
        setting: *const Guid,
        buffer: *mut u8,
        buffer_size: *mut u32,
    ) -> u32;

    fn PowerReadDCValue(
        root_key: *mut std::ffi::c_void,
        scheme: *const Guid,
        subgroup: *const Guid,
        setting: *const Guid,
        buffer: *mut u8,
        buffer_size: *mut u32,
    ) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

// ── Scheme guard (auto-free) ──────────────────────────────

struct SchemeGuard {
    ptr: *mut Guid,
}

impl SchemeGuard {
    fn get_active() -> Result<Self, String> {
        let mut ptr: *mut Guid = std::ptr::null_mut();
        let err =
            unsafe { PowerGetActiveScheme(std::ptr::null_mut(), &mut ptr) };
        if err != ERROR_SUCCESS || ptr.is_null() {
            return Err(format!("PowerGetActiveScheme failed (error {err})"));
        }
        Ok(Self { ptr })
    }

    fn as_ptr(&self) -> *const Guid {
        self.ptr
    }
}

impl Drop for SchemeGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { LocalFree(self.ptr as *mut _) };
        }
    }
}

// ── Read throttle value ───────────────────────────────────

fn read_value(
    scheme: *const Guid,
    read_fn: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const Guid,
        *const Guid,
        *const Guid,
        *mut u8,
        *mut u32,
    ) -> u32,
) -> Result<u8, String> {
    let mut value: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let err = unsafe {
        read_fn(
            std::ptr::null_mut(),
            scheme,
            &GUID_SUB_PROCESSOR,
            &GUID_PROCTHROTTLEMAX,
            &mut value as *mut u32 as *mut u8,
            &mut size,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("PowerReadValue failed (error {err})"));
    }
    Ok(value.clamp(0, 100) as u8)
}

// ── Write throttle value ──────────────────────────────────

fn write_value(
    scheme: *const Guid,
    percent: u8,
) -> Result<(), String> {
    let value = percent as u32;

    // Write AC value
    let err = unsafe {
        PowerWriteACValueIndex(
            std::ptr::null_mut(),
            scheme,
            &GUID_SUB_PROCESSOR,
            &GUID_PROCTHROTTLEMAX,
            value,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("PowerWriteACValueIndex failed (error {err})"));
    }

    // Write DC value (same throttle on battery)
    let err = unsafe {
        PowerWriteDCValueIndex(
            std::ptr::null_mut(),
            scheme,
            &GUID_SUB_PROCESSOR,
            &GUID_PROCTHROTTLEMAX,
            value,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("PowerWriteDCValueIndex failed (error {err})"));
    }

    // Apply immediately
    let err = unsafe { PowerSetActiveScheme(std::ptr::null_mut(), scheme) };
    if err != ERROR_SUCCESS {
        return Err(format!("PowerSetActiveScheme failed (error {err})"));
    }

    Ok(())
}

// ── PowerManager ──────────────────────────────────────────

pub struct PowerManager {
    scheme: SchemeGuard,
    original_ac: u8,
    original_dc: u8,
    current_throttle: u8,
}

impl PowerManager {
    pub fn new() -> Result<Self, String> {
        let scheme = SchemeGuard::get_active()?;
        let ac = read_value(scheme.as_ptr(), PowerReadACValue)?;
        let dc = read_value(scheme.as_ptr(), PowerReadDCValue)?;

        log::info!("Power API initialized — AC: {ac}%, DC: {dc}%");

        Ok(Self {
            scheme,
            original_ac: ac,
            original_dc: dc,
            current_throttle: ac,
        })
    }

    pub fn set_max_processor_percent(&mut self, percent: u8) -> Result<(), String> {
        write_value(self.scheme.as_ptr(), percent)?;
        log::info!(
            "Throttle set to {}% (was {}%)",
            percent,
            self.current_throttle
        );
        self.current_throttle = percent;
        Ok(())
    }

    pub fn current_throttle(&self) -> u8 {
        self.current_throttle
    }
}

impl Drop for PowerManager {
    fn drop(&mut self) {
        // Restore AC
        if let Err(e) = write_value(self.scheme.as_ptr(), self.original_ac) {
            log::error!("Failed to restore AC throttle: {e}");
        }
        // Note: write_value sets both AC and DC to the same value.
        // Restore DC separately if they differed.
        if self.original_dc != self.original_ac {
            let err = unsafe {
                PowerWriteDCValueIndex(
                    std::ptr::null_mut(),
                    self.scheme.as_ptr(),
                    &GUID_SUB_PROCESSOR,
                    &GUID_PROCTHROTTLEMAX,
                    self.original_dc as u32,
                )
            };
            if err != ERROR_SUCCESS {
                log::error!(
                    "Failed to restore DC throttle (error {err})"
                );
            }
            let err = unsafe {
                PowerSetActiveScheme(
                    std::ptr::null_mut(),
                    self.scheme.as_ptr(),
                )
            };
            if err != ERROR_SUCCESS {
                log::error!(
                    "Failed to apply restored scheme (error {err})"
                );
            }
        }
        log::info!(
            "Restored original throttle: AC={}%, DC={}%",
            self.original_ac,
            self.original_dc
        );
    }
}


