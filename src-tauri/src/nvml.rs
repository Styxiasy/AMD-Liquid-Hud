// NVML (NVIDIA Management Library), loaded at runtime.
//
// NVIDIA puts nvml.dll on the machine with its graphics driver: in System32
// for DCH drivers, and in "NVIDIA Corporation\NVSMI" for older standard
// drivers. This module loads that DLL from one of those two driver folders
// with LoadLibraryExW, resolves the query functions with GetProcAddress, and
// reads the readings through them. Nothing is linked at build time, nothing is
// installed, nothing is injected, and no kernel component or service is added.
//
// NVML supplies GPU temperature, board power, fan RPM (when the driver
// exposes the RPM call), GPU and memory clocks, plus utilization and memory
// figures that hardware.rs uses as a fallback when the Windows counters are
// silent. NVML has no hotspot sensor, so hotspot stays at "--" on NVIDIA cards.
//
// Every failure is soft. If nvml.dll is absent, initialisation fails, or a
// sensor is not wired up, the field stays absent and the interface keeps its
// honest "--". The reason is written to %LOCALAPPDATA%\AMDLiquidHUD\nvml.log.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct NvidiaExtras {
    pub temperature: Option<f64>,
    pub power: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub clock: Option<f64>,
    pub vram_clock: Option<f64>,
    pub utilization: Option<f64>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
}

static LATEST: OnceLock<Mutex<Option<(NvidiaExtras, Instant)>>> = OnceLock::new();

fn latest_slot() -> &'static Mutex<Option<(NvidiaExtras, Instant)>> {
    LATEST.get_or_init(|| Mutex::new(None))
}

/// The most recent NVML reading, or None when NVML is unavailable or has gone
/// quiet (driver reset, session ended).
pub fn latest() -> Option<NvidiaExtras> {
    let guard = latest_slot().lock().ok()?;
    match *guard {
        Some((extras, at)) if at.elapsed() <= Duration::from_millis(2500) => Some(extras),
        _ => None,
    }
}

fn publish(extras: Option<NvidiaExtras>) {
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
    use super::{publish, NvidiaExtras};
    use std::ffi::c_void;
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    type Code = i32;
    type InitFn = unsafe extern "system" fn() -> Code;
    type ShutdownFn = unsafe extern "system" fn() -> Code;
    type CountFn = unsafe extern "system" fn(*mut u32) -> Code;
    type HandleFn = unsafe extern "system" fn(u32, *mut *mut c_void) -> Code;
    type NameFn = unsafe extern "system" fn(*mut c_void, *mut u8, u32) -> Code;
    type TempFn = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> Code;
    type PowerFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> Code;
    type FanRpmFn = unsafe extern "system" fn(*mut c_void, *mut FanSpeedInfo) -> Code;
    type ClockFn = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> Code;
    type MemoryFn = unsafe extern "system" fn(*mut c_void, *mut MemoryInfo) -> Code;
    type UtilizationFn = unsafe extern "system" fn(*mut c_void, *mut Utilization) -> Code;

    const DLL_NAME: &str = "nvml.dll";
    // NVML_TEMPERATURE_GPU
    const TEMPERATURE_GPU: u32 = 0;
    // NVML_CLOCK_GRAPHICS, NVML_CLOCK_MEM
    const CLOCK_GRAPHICS: u32 = 0;
    const CLOCK_MEM: u32 = 2;

    // nvmlFanSpeedInfo_v1_t: version, fan index, output speed in RPM.
    #[repr(C)]
    #[derive(Default)]
    struct FanSpeedInfo {
        version: u32,
        fan: u32,
        speed: u32,
    }

    // NVML_STRUCT_VERSION(FanSpeedInfo, 1).
    const FAN_SPEED_INFO_V1: u32 =
        (1u32 << 24) | (std::mem::size_of::<FanSpeedInfo>() as u32);

    // nvmlMemory_t: total, free, used, in bytes.
    #[repr(C)]
    #[derive(Default)]
    struct MemoryInfo {
        total: u64,
        free: u64,
        used: u64,
    }

    // nvmlUtilization_t: GPU and memory utilization percentages.
    #[repr(C)]
    #[derive(Default)]
    struct Utilization {
        gpu: u32,
        memory: u32,
    }

    static RUNNING: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicBool = AtomicBool::new(false);

    fn log(line: &str) {
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let mut directory = std::path::PathBuf::from(base);
        directory.push("AMDLiquidHUD");
        let _ = std::fs::create_dir_all(&directory);
        directory.push("nvml.log");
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
        directory.push("nvml.log");
        let _ = std::fs::write(&directory, b"");
    }

    unsafe fn resolve(library: HMODULE, name: &'static [u8]) -> Option<*const c_void> {
        GetProcAddress(library, PCSTR(name.as_ptr())).map(|address| address as *const c_void)
    }

    /// Loads nvml.dll from a driver folder only: System32 first (DCH drivers),
    /// then the NVIDIA NVSMI folder used by older standard drivers. The local
    /// app folder is never searched.
    unsafe fn load_library() -> Option<(HMODULE, &'static str)> {
        let system_name: Vec<u16> = DLL_NAME.encode_utf16().chain(std::iter::once(0)).collect();
        if let Ok(handle) =
            LoadLibraryExW(PCWSTR(system_name.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        {
            return Some((handle, "Windows System32"));
        }

        let program_files = std::env::var_os("ProgramW6432")
            .or_else(|| std::env::var_os("ProgramFiles"))?;
        let mut path = std::path::PathBuf::from(program_files);
        path.push("NVIDIA Corporation");
        path.push("NVSMI");
        path.push(DLL_NAME);
        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
        LoadLibraryExW(PCWSTR(wide_path.as_ptr()), None, flags)
            .ok()
            .map(|handle| (handle, "NVIDIA NVSMI folder"))
    }

    struct Session {
        library: HMODULE,
        shutdown: ShutdownFn,
        device: *mut c_void,
        name: String,
        temp: TempFn,
        power: PowerFn,
        fan_rpm: Option<FanRpmFn>,
        clock: ClockFn,
        memory: Option<MemoryFn>,
        utilization: Option<UtilizationFn>,
    }

    unsafe fn cleanup(library: HMODULE, shutdown: ShutdownFn) {
        let _ = shutdown();
        let _ = FreeLibrary(library);
    }

    unsafe fn read_name(name_fn: NameFn, device: *mut c_void) -> String {
        let mut buffer = [0u8; 128];
        if name_fn(device, buffer.as_mut_ptr(), buffer.len() as u32) != 0 {
            return "NVIDIA GPU".to_string();
        }
        let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(buffer.len());
        let text = String::from_utf8_lossy(&buffer[..end]).trim().to_string();
        if text.is_empty() {
            "NVIDIA GPU".to_string()
        } else {
            text
        }
    }

    unsafe fn open() -> Option<Session> {
        reset_log();
        let Some((library, source)) = load_library() else {
            log("nvml: nvml.dll is not in the system folder or the NVIDIA NVSMI folder (no NVIDIA driver)");
            return None;
        };
        log(&format!("nvml: nvml.dll loaded from {}", source));

        let init: InitFn = match resolve(library, b"nvmlInit_v2\0")
            .or_else(|| resolve(library, b"nvmlInit\0"))
        {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlInit is not exported by this DLL");
                let _ = FreeLibrary(library);
                return None;
            }
        };
        let shutdown: ShutdownFn = match resolve(library, b"nvmlShutdown\0") {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlShutdown is not exported by this DLL");
                let _ = FreeLibrary(library);
                return None;
            }
        };
        let count: CountFn = match resolve(library, b"nvmlDeviceGetCount_v2\0")
            .or_else(|| resolve(library, b"nvmlDeviceGetCount\0"))
        {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlDeviceGetCount is not exported by this DLL");
                cleanup(library, shutdown);
                return None;
            }
        };
        let handle_by_index: HandleFn =
            match resolve(library, b"nvmlDeviceGetHandleByIndex_v2\0")
                .or_else(|| resolve(library, b"nvmlDeviceGetHandleByIndex\0"))
            {
                Some(address) => std::mem::transmute(address),
                None => {
                    log("nvml: nvmlDeviceGetHandleByIndex is not exported by this DLL");
                    cleanup(library, shutdown);
                    return None;
                }
            };
        let name_fn: NameFn = match resolve(library, b"nvmlDeviceGetName\0") {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlDeviceGetName is not exported by this DLL");
                cleanup(library, shutdown);
                return None;
            }
        };
        let temp_fn: TempFn = match resolve(library, b"nvmlDeviceGetTemperature\0") {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlDeviceGetTemperature is not exported by this DLL");
                cleanup(library, shutdown);
                return None;
            }
        };
        let power_fn: PowerFn = match resolve(library, b"nvmlDeviceGetPowerUsage\0") {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlDeviceGetPowerUsage is not exported by this DLL");
                cleanup(library, shutdown);
                return None;
            }
        };
        let clock_fn: ClockFn = match resolve(library, b"nvmlDeviceGetClockInfo\0") {
            Some(address) => std::mem::transmute(address),
            None => {
                log("nvml: nvmlDeviceGetClockInfo is not exported by this DLL");
                cleanup(library, shutdown);
                return None;
            }
        };
        let fan_rpm: Option<FanRpmFn> =
            resolve(library, b"nvmlDeviceGetFanSpeedRPM\0").map(|address| std::mem::transmute(address));
        let memory_fn: Option<MemoryFn> =
            resolve(library, b"nvmlDeviceGetMemoryInfo\0").map(|address| std::mem::transmute(address));
        let utilization_fn: Option<UtilizationFn> =
            resolve(library, b"nvmlDeviceGetUtilizationRates\0")
                .map(|address| std::mem::transmute(address));

        let status = init();
        if status != 0 {
            log(&format!(
                "nvml: nvmlInit returned {} (0 ok); leaving the values at --",
                status
            ));
            let _ = FreeLibrary(library);
            return None;
        }
        log("nvml: nvmlInit ok");

        let mut count_value = 0u32;
        if count(&mut count_value) != 0 || count_value == 0 {
            log("nvml: no NVIDIA GPU reported by nvmlDeviceGetCount");
            cleanup(library, shutdown);
            return None;
        }

        // Pick the first adapter that reports a temperature.
        let mut chosen: *mut c_void = std::ptr::null_mut();
        let mut chosen_name = String::new();
        for index in 0..count_value.min(8) {
            let mut device: *mut c_void = std::ptr::null_mut();
            if handle_by_index(index, &mut device) != 0 || device.is_null() {
                continue;
            }
            let mut temperature = 0u32;
            if temp_fn(device, TEMPERATURE_GPU, &mut temperature) == 0
                && (1..=200).contains(&temperature)
            {
                chosen = device;
                chosen_name = read_name(name_fn, device);
                log(&format!(
                    "nvml: using GPU index {} of {} ({})",
                    index, count_value, chosen_name
                ));
                break;
            }
        }
        if chosen.is_null() {
            log("nvml: no adapter reported a GPU temperature; leaving the values at --");
            cleanup(library, shutdown);
            return None;
        }

        Some(Session {
            library,
            shutdown,
            device: chosen,
            name: chosen_name,
            temp: temp_fn,
            power: power_fn,
            fan_rpm,
            clock: clock_fn,
            memory: memory_fn,
            utilization: utilization_fn,
        })
    }

    unsafe fn sample(session: &Session) -> NvidiaExtras {
        let mut extras = NvidiaExtras::default();
        let device = session.device;
        let mut value = 0u32;

        if (session.temp)(device, TEMPERATURE_GPU, &mut value) == 0
            && (1..=200).contains(&value)
        {
            extras.temperature = Some(value as f64);
        }
        if (session.power)(device, &mut value) == 0 && value > 0 {
            // NVML reports milliwatts.
            extras.power = Some(value as f64 / 1000.0);
        }
        if (session.clock)(device, CLOCK_GRAPHICS, &mut value) == 0 && value > 0 {
            extras.clock = Some(value as f64);
        }
        if (session.clock)(device, CLOCK_MEM, &mut value) == 0 && value > 0 {
            extras.vram_clock = Some(value as f64);
        }
        if let Some(fan_rpm) = session.fan_rpm {
            let mut fan = FanSpeedInfo {
                version: FAN_SPEED_INFO_V1,
                fan: 0,
                speed: 0,
            };
            if fan_rpm(device, &mut fan) == 0 && fan.speed <= 20_000 {
                extras.fan_rpm = Some(fan.speed as f64);
            }
        }
        if let Some(memory_fn) = session.memory {
            let mut memory = MemoryInfo::default();
            if memory_fn(device, &mut memory) == 0 && memory.total > 0 {
                extras.vram_used_bytes = Some(memory.used);
                extras.vram_total_bytes = Some(memory.total);
            }
        }
        if let Some(utilization_fn) = session.utilization {
            let mut utilization = Utilization::default();
            if utilization_fn(device, &mut utilization) == 0 && utilization.gpu <= 100 {
                extras.utilization = Some(utilization.gpu as f64);
            }
        }

        extras
    }

    fn worker() {
        let session = unsafe { open() };
        let Some(session) = session else {
            ACTIVE.store(false, Ordering::SeqCst);
            publish(None);
            return;
        };

        log(&format!(
            "nvml: sampling {} every 500 ms",
            session.name
        ));
        let mut failures = 0u32;
        while RUNNING.load(Ordering::SeqCst) {
            let extras = unsafe { sample(&session) };
            let has_reading = extras.temperature.is_some()
                || extras.power.is_some()
                || extras.clock.is_some()
                || extras.vram_clock.is_some()
                || extras.utilization.is_some();
            if has_reading {
                failures = 0;
                publish(Some(extras));
            } else {
                failures += 1;
                if failures == 3 {
                    log("nvml: metrics keep returning nothing; values go back to --");
                    publish(None);
                }
            }
            for _ in 0..5 {
                if !RUNNING.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }

        unsafe {
            log("nvml: session closed");
            let _ = (session.shutdown)();
            let _ = FreeLibrary(session.library);
        }
        publish(None);
        ACTIVE.store(false, Ordering::SeqCst);
    }

    pub fn start() {
        if ACTIVE.swap(true, Ordering::SeqCst) {
            return;
        }
        RUNNING.store(true, Ordering::SeqCst);
        let spawned = std::thread::Builder::new()
            .name("hud-nvml".to_string())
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
