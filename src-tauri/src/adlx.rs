// ADLX (AMD Device Library eXtension), loaded at runtime.
//
// The six GPU values that have no plain Win32 source - temperature, hotspot,
// power, fan speed, GPU clock, VRAM clock - are published by AMD's own library
// that ships with the driver. This module loads amdadlx64.dll with
// LoadLibraryW, resolves ADLXInitialize with GetProcAddress, and reads the
// metrics through the library's interfaces. Nothing is linked at build time,
// nothing is installed, nothing is injected, and no kernel component or service
// is involved: the DLL is already on the machine, put there by the driver, and
// it runs inside this process.
//
// Every failure is soft. If the DLL is missing, the driver is too old, the card
// is not supported, or a sensor is not wired up, that value stays absent and
// the interface keeps its honest "--". The reason is written to
// %LOCALAPPDATA%\AMDLiquidHUD\adlx.log so it can be read afterwards.
//
// The interface layout below is transcribed from the ADLX 2.0 SDK headers
// (IADLXInterface: Acquire, Release, QueryInterface; then each interface's own
// methods in declaration order). It is a vtable call, not a header include,
// because the SDK is not part of this build.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuExtras {
    pub temperature: Option<f64>,
    pub hotspot: Option<f64>,
    pub power: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub clock: Option<f64>,
    pub vram_clock: Option<f64>,
}

static LATEST: OnceLock<Mutex<Option<(GpuExtras, Instant)>>> = OnceLock::new();

fn latest_slot() -> &'static Mutex<Option<(GpuExtras, Instant)>> {
    LATEST.get_or_init(|| Mutex::new(None))
}

/// The most recent ADLX reading, or None when ADLX is unavailable or has gone
/// quiet (game closed, driver reset, session ended).
pub fn latest() -> Option<GpuExtras> {
    let guard = latest_slot().lock().ok()?;
    match *guard {
        Some((extras, at)) if at.elapsed() <= Duration::from_millis(2500) => Some(extras),
        _ => None,
    }
}

fn publish(extras: Option<GpuExtras>) {
    if let Ok(mut guard) = latest_slot().lock() {
        *guard = extras.map(|value| (value, Instant::now()));
    }
}

pub fn start() {
    #[cfg(target_os = "windows")]
    platform::start();
}

pub fn stop() {
    #[cfg(target_os = "windows")]
    platform::stop();
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{publish, GpuExtras};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    type Code = i32;
    type InitFn = unsafe extern "system" fn(u64, *mut *mut c_void) -> Code;
    type InitWithIncompatibleFn = unsafe extern "system" fn(u64, *mut *mut c_void) -> Code;
    type QueryFullVersionFn = unsafe extern "system" fn(*mut u64) -> Code;
    type TerminateFn = unsafe extern "system" fn() -> Code;

    /// (major << 48) | (minor << 32) | (release << 16) | build, from
    /// ADLX_MAKE_FULL_VER in the SDK's ADLXDefines.h. A DLL older than this
    /// answers ADLX_BAD_VER (5) and the app falls back to dashes.
    const ADLX_FULL_VERSION: u64 = (2u64 << 48) | (0u64 << 32) | (0u64 << 16) | 125u64;
    const DLL_NAME: &str = "amdadlx64.dll";

    // IADLXInterface, which every metrics interface starts with.
    const SLOT_RELEASE: usize = 1;
    // IADLXSystem has no IADLXInterface base; its own methods start at 0.
    const SYSTEM_GET_GPUS: usize = 1;
    const SYSTEM_GET_PERFORMANCE_MONITORING: usize = 9;
    // IADLXGPUList: IADLXInterface (3) + IADLXList (8) + its own At.
    const LIST_SIZE: usize = 3;
    const GPU_LIST_AT: usize = 11;
    // IADLXPerformanceMonitoringServices: IADLXInterface (3) + 15 methods.
    const SERVICES_GET_CURRENT_GPU_METRICS: usize = 18;
    // IADLXGPUMetrics: IADLXInterface (3) + its own getters.
    const METRICS_GPU_CLOCK: usize = 5;
    const METRICS_VRAM_CLOCK: usize = 6;
    const METRICS_TEMPERATURE: usize = 7;
    const METRICS_HOTSPOT: usize = 8;
    const METRICS_POWER: usize = 9;
    const METRICS_FAN: usize = 11;

    static RUNNING: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicBool = AtomicBool::new(false);

    fn log(line: &str) {
        use std::io::Write;
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let mut directory = std::path::PathBuf::from(base);
        directory.push("AMDLiquidHUD");
        let _ = std::fs::create_dir_all(&directory);
        directory.push("adlx.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&directory)
        {
            let _ = writeln!(file, "{}", line);
        }
    }

    fn reset_log() {
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let mut directory = std::path::PathBuf::from(base);
        directory.push("AMDLiquidHUD");
        let _ = std::fs::create_dir_all(&directory);
        directory.push("adlx.log");
        let _ = std::fs::write(&directory, b"");
    }

    unsafe fn slot_function<T>(object: *mut c_void, index: usize) -> T {
        let vtable = *(object as *const *const usize);
        std::mem::transmute_copy(&*vtable.add(index))
    }

    unsafe fn call_size(object: *mut c_void, index: usize) -> u32 {
        let function: unsafe extern "system" fn(*mut c_void) -> u32 = slot_function(object, index);
        function(object)
    }

    unsafe fn call_release(object: *mut c_void, index: usize) -> Code {
        let function: unsafe extern "system" fn(*mut c_void) -> Code = slot_function(object, index);
        function(object)
    }

    unsafe fn call_out_interface(object: *mut c_void, index: usize, out: *mut *mut c_void) -> Code {
        let function: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Code =
            slot_function(object, index);
        function(object, out)
    }

    unsafe fn call_at(object: *mut c_void, index: usize, position: u32, out: *mut *mut c_void) -> Code {
        let function: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> Code =
            slot_function(object, index);
        function(object, position, out)
    }

    unsafe fn call_get_metrics(object: *mut c_void, index: usize, gpu: *mut c_void, out: *mut *mut c_void) -> Code {
        let function: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> Code =
            slot_function(object, index);
        function(object, gpu, out)
    }

    unsafe fn call_out_double(object: *mut c_void, index: usize, out: *mut f64) -> Code {
        let function: unsafe extern "system" fn(*mut c_void, *mut f64) -> Code =
            slot_function(object, index);
        function(object, out)
    }

    unsafe fn call_out_int(object: *mut c_void, index: usize, out: *mut i32) -> Code {
        let function: unsafe extern "system" fn(*mut c_void, *mut i32) -> Code =
            slot_function(object, index);
        function(object, out)
    }

    fn positive(value: f64) -> Option<f64> {
        if value.is_finite() && value > 0.0 {
            Some(value)
        } else {
            None
        }
    }

    struct Session {
        library: HMODULE,
        terminate: Option<TerminateFn>,
        gpu_list: *mut c_void,
        gpu: *mut c_void,
        services: *mut c_void,
    }

    impl Session {
        unsafe fn close(&mut self) {
            for object in [self.services, self.gpu, self.gpu_list] {
                if !object.is_null() {
                    let _ = call_release(object, SLOT_RELEASE);
                }
            }
            self.services = std::ptr::null_mut();
            self.gpu = std::ptr::null_mut();
            self.gpu_list = std::ptr::null_mut();
            if let Some(terminate) = self.terminate.take() {
                let _ = terminate();
            }
            let _ = FreeLibrary(self.library);
        }
    }

    fn version_text(full: u64) -> String {
        format!(
            "{}.{}.{}.{}",
            (full >> 48) & 0xffff,
            (full >> 32) & 0xffff,
            (full >> 16) & 0xffff,
            full & 0xffff
        )
    }

    unsafe fn resolve(library: HMODULE, name: &'static [u8]) -> Option<*const c_void> {
        GetProcAddress(library, PCSTR(name.as_ptr())).map(|address| address as *const c_void)
    }

    unsafe fn open() -> Option<Session> {
        reset_log();
        let name: Vec<u16> = DLL_NAME.encode_utf16().chain(std::iter::once(0)).collect();
        // The system folder and nothing else. A bare name would also search this
        // program's own folder first, so a planted amdadlx64.dll beside the app
        // would be loaded in its place, and the app can be running elevated.
        // ADLX is installed into System32 by the graphics driver.
        let library = match LoadLibraryExW(PCWSTR(name.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            Ok(handle) => handle,
            Err(_) => {
                log("adlx: amdadlx64.dll is not in the system folder (no AMD driver, or no ADLX in it)");
                return None;
            }
        };
        log("adlx: amdadlx64.dll loaded");

        let init: InitFn = match resolve(library, b"ADLXInitialize\0") {
            Some(address) => std::mem::transmute(address),
            None => {
                log("adlx: ADLXInitialize is not exported by this DLL");
                let _ = FreeLibrary(library);
                return None;
            }
        };
        let terminate: Option<TerminateFn> = resolve(library, b"ADLXTerminate\0")
            .map(|address| std::mem::transmute(address));
        let query_version: Option<QueryFullVersionFn> =
            resolve(library, b"ADLXQueryFullVersion\0").map(|address| std::mem::transmute(address));
        let init_older: Option<InitWithIncompatibleFn> =
            resolve(library, b"ADLXInitializeWithIncompatibleDriver\0")
                .map(|address| std::mem::transmute(address));

        if let Some(query_version) = query_version {
            let mut dll_version = 0u64;
            if query_version(&mut dll_version) == 0 {
                log(&format!(
                    "adlx: the driver's DLL reports version {}, this build expects {}",
                    version_text(dll_version),
                    version_text(ADLX_FULL_VERSION)
                ));
            }
        }

        let mut system: *mut c_void = std::ptr::null_mut();
        let mut status = init(ADLX_FULL_VERSION, &mut system);
        if status != 0 || system.is_null() {
            log(&format!(
                "adlx: ADLXInitialize returned {} (0 ok, 2 already initialised, 3 fail, 5 version mismatch)",
                status
            ));
            // An older driver ships an older ADLX. AMD's documented route for
            // that case is the incompatible-driver entry point, initialised
            // with the DLL's own version. The performance interfaces this
            // module uses have not changed shape between those releases, but
            // if anything is off the reads fail soft and the values stay at --.
            let mut retried = false;
            if let (Some(query_version), Some(init_older)) = (query_version, init_older) {
                let mut dll_version = 0u64;
                if query_version(&mut dll_version) == 0 && dll_version > 0 {
                    log("adlx: retrying with ADLXInitializeWithIncompatibleDriver");
                    system = std::ptr::null_mut();
                    status = init_older(dll_version, &mut system);
                    retried = true;
                }
            }
            if status != 0 || system.is_null() {
                log(&format!(
                    "adlx: initialisation failed{} ({}); leaving the values at --",
                    if retried { " after the older-driver retry" } else { "" },
                    status
                ));
                let _ = FreeLibrary(library);
                return None;
            }
        }
        log("adlx: ADLXInitialize ok");

        let mut services: *mut c_void = std::ptr::null_mut();
        let mut list: *mut c_void = std::ptr::null_mut();
        if call_out_interface(system, SYSTEM_GET_PERFORMANCE_MONITORING, &mut services) != 0
            || services.is_null()
        {
            log("adlx: GetPerformanceMonitoringServices failed");
            if let Some(terminate) = terminate {
                let _ = terminate();
            }
            let _ = FreeLibrary(library);
            return None;
        }
        if call_out_interface(system, SYSTEM_GET_GPUS, &mut list) != 0 || list.is_null() {
            log("adlx: GetGPUs failed");
            let _ = call_release(services, SLOT_RELEASE);
            if let Some(terminate) = terminate {
                let _ = terminate();
            }
            let _ = FreeLibrary(library);
            return None;
        }

        // Pick the first adapter that actually reports a temperature. On a
        // laptop that skips the integrated GPU, which has no such sensor.
        let count = call_size(list, LIST_SIZE);
        let mut chosen: *mut c_void = std::ptr::null_mut();
        for index in 0..count.min(8) {
            let mut candidate: *mut c_void = std::ptr::null_mut();
            if call_at(list, GPU_LIST_AT, index, &mut candidate) != 0 || candidate.is_null() {
                continue;
            }
            if let Some(extras) = sample(services, candidate) {
                if extras.temperature.is_some() {
                    log(&format!("adlx: using GPU index {} of {}", index, count));
                    chosen = candidate;
                    break;
                }
            }
            let _ = call_release(candidate, SLOT_RELEASE);
        }
        if chosen.is_null() {
            log("adlx: no adapter reported a GPU temperature; leaving the values at --");
            let _ = call_release(services, SLOT_RELEASE);
            let _ = call_release(list, SLOT_RELEASE);
            if let Some(terminate) = terminate {
                let _ = terminate();
            }
            let _ = FreeLibrary(library);
            return None;
        }

        Some(Session {
            library,
            terminate,
            gpu_list: list,
            gpu: chosen,
            services,
        })
    }

    unsafe fn sample(services: *mut c_void, gpu: *mut c_void) -> Option<GpuExtras> {
        let mut metrics: *mut c_void = std::ptr::null_mut();
        if call_get_metrics(services, SERVICES_GET_CURRENT_GPU_METRICS, gpu, &mut metrics) != 0
            || metrics.is_null()
        {
            return None;
        }

        let mut extras = GpuExtras::default();
        let mut double = 0f64;
        if call_out_double(metrics, METRICS_TEMPERATURE, &mut double) == 0 {
            extras.temperature = positive(double);
        }
        if call_out_double(metrics, METRICS_HOTSPOT, &mut double) == 0 {
            extras.hotspot = positive(double);
        }
        if call_out_double(metrics, METRICS_POWER, &mut double) == 0 {
            extras.power = positive(double);
        }
        let mut integer = 0i32;
        if call_out_int(metrics, METRICS_FAN, &mut integer) == 0 {
            extras.fan_rpm = positive(integer as f64);
        }
        if call_out_int(metrics, METRICS_GPU_CLOCK, &mut integer) == 0 {
            extras.clock = positive(integer as f64);
        }
        if call_out_int(metrics, METRICS_VRAM_CLOCK, &mut integer) == 0 {
            extras.vram_clock = positive(integer as f64);
        }

        let _ = call_release(metrics, SLOT_RELEASE);
        Some(extras)
    }

    fn worker() {
        let session = unsafe { open() };
        let Some(mut session) = session else {
            ACTIVE.store(false, Ordering::SeqCst);
            publish(None);
            return;
        };

        log("adlx: sampling every 500 ms");
        let mut failures = 0u32;
        while RUNNING.load(Ordering::SeqCst) {
            match unsafe { sample(session.services, session.gpu) } {
                Some(extras) => {
                    failures = 0;
                    publish(Some(extras));
                }
                None => {
                    failures += 1;
                    if failures == 3 {
                        log("adlx: GetCurrentGPUMetrics keeps failing; values go back to --");
                        publish(None);
                    }
                }
            }
            for _ in 0..5 {
                if !RUNNING.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }

        unsafe { session.close() };
        log("adlx: session closed");
        publish(None);
        ACTIVE.store(false, Ordering::SeqCst);
    }

    pub fn start() {
        if ACTIVE.swap(true, Ordering::SeqCst) {
            return;
        }
        RUNNING.store(true, Ordering::SeqCst);
        let spawned = std::thread::Builder::new()
            .name("hud-adlx".to_string())
            .spawn(worker);
        if spawned.is_err() {
            ACTIVE.store(false, Ordering::SeqCst);
            RUNNING.store(false, Ordering::SeqCst);
        }
    }

    pub fn stop() {
        RUNNING.store(false, Ordering::SeqCst);
        for _ in 0..40 {
            if !ACTIVE.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
