//! AMD ADL PMLog temperature reader.
//!
//! Uses the AMD Display Library (ADL) SDK via dynamic loading of atiadlxx.dll.
//! This DLL ships with the AMD graphics driver — no extra installation needed.
//!
//! For Ryzen APUs (like 4700U), the GPU and CPU are on the same die.
//! PMLog exposes per-sensor temperature readings including:
//!   - PMLOG_TEMPERATURE_CPU (32): exact CPU die temperature
//!   - PMLOG_TEMPERATURE_GFX (28): GPU/compute die temperature
//!   - PMLOG_TEMPERATURE_SOC (29): SOC fabric temperature
//!   - PMLOG_TEMPERATURE_EDGE (8):  legacy edge temperature
//!
//! The data is read from driver-managed shared memory — zero CPU overhead.

use crate::temp::TempReading;
use crate::temp::TempReader;

// ── ADL Constants ──────────────────────────────────────────
const ADL_OK: i32 = 0;
#[allow(dead_code)]
const ADL_ERR: i32 = -1;
const ADL_PMLOG_MAX_SUPPORTED_SENSORS: usize = 256;

// PMLog sensor IDs we care about (in priority order)
const PMLOG_TEMPERATURE_CPU: u32 = 32;
const PMLOG_TEMPERATURE_GFX: u32 = 28;
const PMLOG_TEMPERATURE_SOC: u32 = 29;
const PMLOG_TEMPERATURE_HOTSPOT: u32 = 27;
const PMLOG_TEMPERATURE_EDGE: u32 = 8;
const ADL_SENSOR_MAXTYPES: u32 = 0;

const AMD_VENDOR_ID: i32 = 1002;

// ── FFI Types (matching ADL SDK C structures) ──────────────

/// Memory allocation callback type: fn(size) -> *mut void
type AdlMallocCallback = unsafe extern "system" fn(i32) -> *mut std::ffi::c_void;

/// ADL context handle (opaque)
type AdlContextHandle = *mut std::ffi::c_void;

/// D3DKMT handle (opaque, can be 0 for some PMLog operations)
type AdlD3dkmtHandle = u64;

// ── PMLog Structures ──────────────────────────────────────

#[repr(C)]
struct AdlPmLogSupportInfo {
    sensors: [u16; ADL_PMLOG_MAX_SUPPORTED_SENSORS],
    reserved: [i32; 16],
}

#[repr(C)]
struct AdlPmLogStartInput {
    sensors: [u16; ADL_PMLOG_MAX_SUPPORTED_SENSORS],
    sample_rate: u32,
    reserved: [i32; 15],
}

#[repr(C)]
union PmLogLoggingAddress {
    ptr: *mut std::ffi::c_void,
    raw: u64,
}

#[repr(C)]
struct AdlPmLogStartOutput {
    logging_address: PmLogLoggingAddress,
    reserved: [i32; 14],
}

#[repr(C)]
struct AdlPmLogData {
    version: u32,
    active_sample_rate: u32,
    _last_updated: u64,
    values: [[u32; 2]; ADL_PMLOG_MAX_SUPPORTED_SENSORS],
    _reserved: [u32; 256],
}

// ── Adapter Info ───────────────────────────────────────────

#[repr(C)]
struct AdapterInfo {
    i_adapter_index: i32,
    _i_bus_num: i32,
    _i_device_num: i32,
    _i_function_num: i32,
    i_vendor_id: i32,
    // ... many more fields, but we only need the above
    _padding: [u8; 1024], // ensure struct is large enough
}

// ── Dynamic function pointer types ────────────────────────

type FnAdlMainControlCreate =
    unsafe extern "system" fn(AdlMallocCallback, i32) -> i32;
type FnAdlMainControlDestroy =
    unsafe extern "system" fn() -> i32;
type FnAdlAdapterNumberOfAdaptersGet =
    unsafe extern "system" fn(*mut i32) -> i32;
type FnAdlAdapterAdapterInfoGet =
    unsafe extern "system" fn(*mut AdapterInfo, i32) -> i32;
type FnAdlAdapterActiveGet =
    unsafe extern "system" fn(i32, *mut i32) -> i32;
type FnAdl2AdapterPmLogSupportGet =
    unsafe extern "system" fn(AdlContextHandle, i32, *mut AdlPmLogSupportInfo) -> i32;
type FnAdl2AdapterPmLogStart = unsafe extern "system" fn(
    AdlContextHandle,
    i32,
    *mut AdlPmLogStartInput,
    *mut AdlPmLogStartOutput,
    AdlD3dkmtHandle,
) -> i32;
type FnAdl2AdapterPmLogStop =
    unsafe extern "system" fn(AdlContextHandle, i32, AdlD3dkmtHandle) -> i32;

// ── Loaded function pointers ──────────────────────────────

struct AdlFunctions {
    main_control_create: FnAdlMainControlCreate,
    main_control_destroy: FnAdlMainControlDestroy,
    adapter_number_get: FnAdlAdapterNumberOfAdaptersGet,
    adapter_info_get: FnAdlAdapterAdapterInfoGet,
    adapter_active_get: FnAdlAdapterActiveGet,
    pmlog_support_get: FnAdl2AdapterPmLogSupportGet,
    pmlog_start: FnAdl2AdapterPmLogStart,
    pmlog_stop: FnAdl2AdapterPmLogStop,
}

// ── ADL Temp Reader ────────────────────────────────────────

// Safety: Raw pointers are Send because we have exclusive ownership
// and only access them from one thread at a time.
unsafe impl Send for AdlTempReader {}

pub struct AdlTempReader {
    _dll: windows_dll_handle::DllHandle,
    fns: AdlFunctions,
    adapter_index: i32,
    pmlog_data: *mut AdlPmLogData,
    sensor_id: u32,
    sensor_name: String,
    initialized: bool,
}

mod windows_dll_handle {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    /// RAII wrapper around Windows LoadLibrary/FreeLibrary.
    pub struct DllHandle(pub *mut std::ffi::c_void);

    impl DllHandle {
        pub fn load(name: &str) -> Option<Self> {
            let wide: Vec<u16> = OsStr::new(name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            unsafe {
                let handle = windows_sys::Win32::System::LibraryLoader::LoadLibraryW(
                    wide.as_ptr(),
                );
                if handle.is_null() || handle as usize == 0 {
                    None
                } else {
                    Some(Self(handle as *mut std::ffi::c_void))
                }
            }
        }

        pub fn get_proc(&self, name: &str) -> Option<*mut std::ffi::c_void> {
            unsafe {
                let proc = windows_sys::Win32::System::LibraryLoader::GetProcAddress(
                    self.0 as *mut _,
                    std::ffi::CString::new(name).ok()?.as_ptr() as *const u8,
                );
                if proc.is_null() {
                    None
                } else {
                    Some(proc as *mut std::ffi::c_void)
                }
            }
        }
    }

    impl Drop for DllHandle {
        fn drop(&mut self) {
            unsafe {
                windows_sys::Win32::System::LibraryLoader::FreeLibrary(
                    self.0 as *mut _,
                );
            }
        }
    }

    // Minimal windows-sys definitions for library loading
    // (avoid pulling in the full windows-sys crate)
    #[allow(non_snake_case)]
    mod windows_sys {
        #[allow(non_snake_case)]
        pub mod Win32 {
            #[allow(non_snake_case)]
            pub mod System {
                #[allow(non_snake_case)]
                pub mod LibraryLoader {
                    #[link(name = "kernel32")]
                    extern "system" {
                        pub fn LoadLibraryW(lplibfilename: *const u16) -> *mut std::ffi::c_void;
                        pub fn GetProcAddress(
                            hmodule: *mut std::ffi::c_void,
                            lpprocname: *const u8,
                        ) -> *mut std::ffi::c_void;
                        pub fn FreeLibrary(hmodule: *mut std::ffi::c_void) -> i32;
                    }
                }
            }
        }
    }
}

// ── Memory allocation callback ─────────────────────────────

extern "system" fn adl_malloc(size: i32) -> *mut std::ffi::c_void {
    libc_malloc(size as usize)
}

#[link(name = "msvcrt")]
extern "C" {
    fn malloc(size: usize) -> *mut std::ffi::c_void;
}

fn libc_malloc(size: usize) -> *mut std::ffi::c_void {
    unsafe { malloc(size) }
}

impl AdlTempReader {
    /// Initialize ADL and start PMLog temperature monitoring.
    pub fn new() -> Result<Self, String> {
        // 1. Load atiadlxx.dll
        let dll = windows_dll_handle::DllHandle::load("atiadlxx.dll")
            .ok_or("atiadlxx.dll not found — AMD graphics driver may not be installed")?;

        // 2. Load function pointers
        let main_control_create = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdlMainControlCreate,
            >(dll.get_proc("ADL_Main_Control_Create")
                .ok_or("ADL_Main_Control_Create not found")?)
        };
        let main_control_destroy = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdlMainControlDestroy,
            >(dll.get_proc("ADL_Main_Control_Destroy")
                .ok_or("ADL_Main_Control_Destroy not found")?)
        };
        let adapter_number_get = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdlAdapterNumberOfAdaptersGet,
            >(dll.get_proc("ADL_Adapter_NumberOfAdapters_Get")
                .ok_or("ADL_Adapter_NumberOfAdapters_Get not found")?)
        };
        let adapter_info_get = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdlAdapterAdapterInfoGet,
            >(dll.get_proc("ADL_Adapter_AdapterInfo_Get")
                .ok_or("ADL_Adapter_AdapterInfo_Get not found")?)
        };
        let adapter_active_get = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdlAdapterActiveGet,
            >(dll.get_proc("ADL_Adapter_Active_Get")
                .ok_or("ADL_Adapter_Active_Get not found")?)
        };
        let pmlog_support_get = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdl2AdapterPmLogSupportGet,
            >(dll.get_proc("ADL2_Adapter_PMLog_Support_Get")
                .ok_or("ADL2_Adapter_PMLog_Support_Get not found")?)
        };
        let pmlog_start = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdl2AdapterPmLogStart,
            >(dll.get_proc("ADL2_Adapter_PMLog_Start")
                .ok_or("ADL2_Adapter_PMLog_Start not found")?)
        };
        let pmlog_stop = unsafe {
            std::mem::transmute::<
                *mut std::ffi::c_void,
                FnAdl2AdapterPmLogStop,
            >(dll.get_proc("ADL2_Adapter_PMLog_Stop")
                .ok_or("ADL2_Adapter_PMLog_Stop not found")?)
        };

        let fns = AdlFunctions {
            main_control_create,
            main_control_destroy,
            adapter_number_get,
            adapter_info_get,
            adapter_active_get,
            pmlog_support_get,
            pmlog_start,
            pmlog_stop,
        };

        // 3. Initialize ADL
        let result = unsafe { (fns.main_control_create)(adl_malloc, 1) };
        if result != ADL_OK {
            return Err(format!("ADL_Main_Control_Create failed: {result}"));
        }

        // 4. Find active AMD adapter
        let mut num_adapters = 0i32;
        let result = unsafe { (fns.adapter_number_get)(&mut num_adapters) };
        if result != ADL_OK || num_adapters == 0 {
            return Err("No AMD adapters found".into());
        }

        let mut adapters: Vec<AdapterInfo> = (0..num_adapters as usize)
            .map(|_| unsafe { std::mem::zeroed() })
            .collect();
        let result = unsafe {
            (fns.adapter_info_get)(
                adapters.as_mut_ptr(),
                (num_adapters as usize * std::mem::size_of::<AdapterInfo>()) as i32,
            )
        };
        if result != ADL_OK {
            return Err("Failed to get adapter info".into());
        }

        let mut adapter_index = -1i32;
        for adapter in &adapters {
            let mut active = 0i32;
            unsafe {
                (fns.adapter_active_get)(adapter.i_adapter_index, &mut active);
            }
            if active != 0 && adapter.i_vendor_id == AMD_VENDOR_ID {
                adapter_index = adapter.i_adapter_index;
                break;
            }
        }

        if adapter_index < 0 {
            return Err("No active AMD adapter found".into());
        }

        // 5. Get supported sensors
        let mut support_info = unsafe { std::mem::zeroed::<AdlPmLogSupportInfo>() };
        let result = unsafe {
            (fns.pmlog_support_get)(std::ptr::null_mut(), adapter_index, &mut support_info)
        };
        if result != ADL_OK {
            return Err(format!("PMLog_Support_Get failed: {result}"));
        }

        // 6. Find best temperature sensor (priority: CPU > GFX > SOC > HOTSPOT > EDGE)
        let sensor_priority = [
            (PMLOG_TEMPERATURE_CPU, "CPU"),
            (PMLOG_TEMPERATURE_GFX, "GFX"),
            (PMLOG_TEMPERATURE_SOC, "SOC"),
            (PMLOG_TEMPERATURE_HOTSPOT, "Hotspot"),
            (PMLOG_TEMPERATURE_EDGE, "Edge"),
        ];

        let mut found_sensor = None;
        let mut found_name = String::new();
        for i in 0..ADL_PMLOG_MAX_SUPPORTED_SENSORS {
            let sid = support_info.sensors[i] as u32;
            if sid == ADL_SENSOR_MAXTYPES {
                break;
            }
            for (priority_id, priority_name) in &sensor_priority {
                if sid == *priority_id {
                    found_sensor = Some(*priority_id);
                    found_name = priority_name.to_string();
                    break;
                }
            }
            if found_sensor.is_some() {
                break;
            }
        }

        let sensor_id = found_sensor.ok_or("No temperature sensor found in PMLog support list")?;

        log::info!(
            "ADL: Using {} temperature sensor (ID: {})",
            found_name,
            sensor_id
        );

        // 7. Start PMLog with just our sensor
        let mut start_input: AdlPmLogStartInput = unsafe { std::mem::zeroed() };
        start_input.sensors[0] = sensor_id as u16;
        start_input.sensors[1] = ADL_SENSOR_MAXTYPES as u16;
        start_input.sample_rate = 1000; // 1 second

        let mut start_output: AdlPmLogStartOutput = unsafe { std::mem::zeroed() };
        let result = unsafe {
            (fns.pmlog_start)(
                std::ptr::null_mut(),
                adapter_index,
                &mut start_input,
                &mut start_output,
                0, // no D3D device needed for reading
            )
        };
        if result != ADL_OK {
            return Err(format!("PMLog_Start failed: {result}"));
        }

        let pmlog_data = unsafe { start_output.logging_address.ptr as *mut AdlPmLogData };
        if pmlog_data.is_null() {
            return Err("PMLog returned null data pointer".into());
        }

        Ok(Self {
            _dll: dll,
            fns,
            adapter_index,
            pmlog_data,
            sensor_id,
            sensor_name: found_name,
            initialized: true,
        })
    }

    /// Find our sensor value in the PMLog data buffer.
    fn read_sensor_value(&self) -> Option<f32> {
        if self.pmlog_data.is_null() {
            return None;
        }

        unsafe {
            let data = &*self.pmlog_data;
            for i in 0..ADL_PMLOG_MAX_SUPPORTED_SENSORS {
                let sid = data.values[i][0];
                if sid == ADL_SENSOR_MAXTYPES {
                    break;
                }
                if sid == self.sensor_id {
                    return Some(data.values[i][1] as f32);
                }
            }
        }
        None
    }
}

impl TempReader for AdlTempReader {
    fn read_temp(&mut self) -> Option<TempReading> {
        let temp = self.read_sensor_value()?;
        Some(TempReading {
            temp_c: temp,
            source: format!("ADL {}", self.sensor_name),
        })
    }

    fn name(&self) -> &str {
        &self.sensor_name
    }
}

impl Drop for AdlTempReader {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                (self.fns.pmlog_stop)(
                    std::ptr::null_mut(),
                    self.adapter_index,
                    0,
                );
                (self.fns.main_control_destroy)();
            }
            log::info!("ADL: Cleaned up PMLog and ADL context");
        }
    }
}
