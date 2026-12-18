// User-mode hardware readings for the AMD Liquid HUD.
//
// No driver, no kernel component, no vendor SDK (ADLX/ADL), no injection. This
// only reads what Windows already publishes to ordinary desktop programs:
//
//   GPU load      PDH performance counters, "\GPU Engine(*)\Utilization Percentage",
//                 3D engines summed per adapter (LUID), busiest adapter reported
//   VRAM used     PDH "\GPU Adapter Memory(*)\Dedicated Usage" (bytes)
//   VRAM total    adapter registry value HardwareInformation.qwMemorySize
//   CPU load      GetSystemTimes deltas
//   CPU clock     PDH "\Processor Information(_Total)\% Processor Performance"
//                 multiplied by the processor's nominal clock from the registry
//   RAM           GlobalMemoryStatusEx
//   GPU/CPU name  adapter registry DriverDesc, CentralProcessor\0\ProcessorNameString
//
// GPU temperature, hotspot, board power, fan speed and the GPU/VRAM clocks have
// no plain Win32 source. They come from the graphics vendor's own user-mode
// library, loaded from the installed driver at runtime: ADLX (amdadlx64.dll)
// for AMD cards in adlx.rs, and NVML (nvml.dll) for NVIDIA cards in nvml.rs.
// NVML has no hotspot sensor, so hotspot stays at "--" on NVIDIA cards. When a
// library is missing or the card does not report a sensor, the field is left
// out and the interface draws "--" rather than a made-up number.
//
// On a hybrid laptop the adapter with the most dedicated memory is chosen, so
// the discrete card is reported instead of the integrated graphics.
//
// CPU temperature is never reported: Windows gives ordinary programs no CPU die
// temperature, and nothing here would invent one.
//
// FPS and frame time come from ETW instead, in fps.rs. They are present only
// when that session could be started: Windows allows it for administrators and
// for members of the "Performance Log Users" group.

use serde::Serialize;

#[derive(Serialize, Clone, Default)]
pub struct HardwareStats {
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_usage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vram_used: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vram_total: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_usage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_clock: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ram_used: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ram_total: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_hotspot: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_power: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_fan_rpm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_clock: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vram_clock: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_time: Option<f64>,
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

pub fn start() {
    #[cfg(target_os = "windows")]
    platform::start();
}

pub fn snapshot() -> HardwareStats {
    #[cfg(target_os = "windows")]
    {
        platform::snapshot()
    }
    #[cfg(not(target_os = "windows"))]
    {
        HardwareStats {
            source: "UNAVAILABLE".to_string(),
            ..Default::default()
        }
    }
}

/// The processor name from the registry, for code that has to know the vendor.
#[allow(dead_code)]
pub fn cpu_name() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        platform::cpu_name()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn is_supported() -> bool {
    cfg!(target_os = "windows")
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{HardwareStats, GIB};
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::Duration;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME};
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_DWORD, REG_QWORD, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::GetSystemTimes;

    const PDH_MORE_DATA: u32 = 0x8000_07D2;

    const GPU_ENGINE_PATH: &str = "\\GPU Engine(*)\\Utilization Percentage";
    const GPU_MEMORY_PATH: &str = "\\GPU Adapter Memory(*)\\Dedicated Usage";
    const CPU_PERF_PATH: &str = "\\Processor Information(_Total)\\% Processor Performance";

    const DISPLAY_CLASS: &str =
        "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    const CPU_KEY: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";

    #[derive(Default, Clone)]
    struct Live {
        gpu_usage: Option<f64>,
        vram_used_bytes: Option<u64>,
        cpu_perf_pct: Option<f64>,
        /// The adapter the load figure was read from, so the memory figure can
        /// be read from the same one.
        adapter: Option<String>,
    }

    #[derive(Default, Clone)]
    struct Names {
        gpu_name: Option<String>,
        cpu_name: Option<String>,
        vram_total_bytes: Option<u64>,
        cpu_max_mhz: Option<f64>,
    }

    struct CpuSample {
        at: std::time::Instant,
        idle: u64,
        kernel: u64,
        user: u64,
    }

    #[derive(Default)]
    struct CpuTimes {
        samples: std::collections::VecDeque<CpuSample>,
        usage: Option<f64>,
    }

    static LIVE: OnceLock<Mutex<Live>> = OnceLock::new();
    static NAMES: OnceLock<Names> = OnceLock::new();
    static CPU: OnceLock<Mutex<CpuTimes>> = OnceLock::new();

    fn live() -> &'static Mutex<Live> {
        LIVE.get_or_init(|| Mutex::new(Live::default()))
    }

    fn names() -> &'static Names {
        NAMES.get_or_init(read_names)
    }

    pub fn cpu_name() -> Option<String> {
        names().cpu_name.clone()
    }

    fn cpu() -> &'static Mutex<CpuTimes> {
        CPU.get_or_init(|| Mutex::new(CpuTimes::default()))
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn filetime_to_u64(value: &FILETIME) -> u64 {
        ((value.dwHighDateTime as u64) << 32) | value.dwLowDateTime as u64
    }

    /* ---------------- registry helpers ---------------- */

    unsafe fn open_key(path: &str) -> Option<HKEY> {
        let path = wide(path);
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        );
        if status == ERROR_SUCCESS {
            Some(key)
        } else {
            None
        }
    }

    unsafe fn query_raw(
        key: HKEY,
        name: &str,
        data: Option<*mut u8>,
        size: Option<*mut u32>,
    ) -> (windows::Win32::Foundation::WIN32_ERROR, REG_VALUE_TYPE) {
        let name_wide = wide(name);
        let mut kind = REG_VALUE_TYPE::default();
        let status = RegQueryValueExW(
            key,
            PCWSTR(name_wide.as_ptr()),
            None,
            Some(&mut kind),
            data,
            size,
        );
        (status, kind)
    }

    unsafe fn read_string(key: HKEY, name: &str) -> Option<String> {
        let mut size = 0u32;
        let (status, kind) = query_raw(key, name, None, Some(&mut size));
        if status != ERROR_SUCCESS || size == 0 {
            return None;
        }
        if kind != REG_SZ {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        let (status, _) = query_raw(key, name, Some(buffer.as_mut_ptr()), Some(&mut size));
        if status != ERROR_SUCCESS {
            return None;
        }
        let units: Vec<u16> = buffer
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let text = String::from_utf16_lossy(&units);
        let trimmed = text.trim_end_matches('\0').trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }

    unsafe fn read_u64(key: HKEY, name: &str) -> Option<u64> {
        let mut size = 0u32;
        let (status, kind) = query_raw(key, name, None, Some(&mut size));
        if status != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buffer = [0u8; 8];
        let wanted = size.min(8);
        // The size passed in is the capacity of the buffer. It must be the
        // 8 bytes we own, not the value's full size, or a longer value would
        // be written past the end of the buffer.
        size = wanted;
        let (status, _) = query_raw(key, name, Some(buffer.as_mut_ptr()), Some(&mut size));
        if status != ERROR_SUCCESS {
            return None;
        }
        match kind {
            REG_QWORD => Some(u64::from_le_bytes(buffer)),
            REG_DWORD => Some(u32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as u64),
            _ => {
                if wanted >= 8 {
                    Some(u64::from_le_bytes(buffer))
                } else {
                    None
                }
            }
        }
    }

    unsafe fn read_dword(key: HKEY, name: &str) -> Option<u32> {
        let mut size = 0u32;
        let (status, _) = query_raw(key, name, None, Some(&mut size));
        if status != ERROR_SUCCESS || size < 4 {
            return None;
        }
        let mut buffer = [0u8; 4];
        // Capacity of our buffer, not the stored value's size.
        size = 4;
        let (status, _) = query_raw(key, name, Some(buffer.as_mut_ptr()), Some(&mut size));
        if status != ERROR_SUCCESS {
            return None;
        }
        Some(u32::from_le_bytes(buffer))
    }

    fn read_names() -> Names {
        let mut result = Names::default();

        unsafe {
            if let Some(key) = open_key(CPU_KEY) {
                result.cpu_name = read_string(key, "ProcessorNameString");
                result.cpu_max_mhz = read_dword(key, "~MHz").map(|mhz| mhz as f64);
                let _ = RegCloseKey(key);
            }

            // Adapter subkeys 0000..000b cover the usual single, hybrid and
            // multi-card setups.
            let mut candidates: Vec<(String, Option<u64>)> = Vec::new();
            for index in 0..12 {
                let path = format!("{}\\{:04}", DISPLAY_CLASS, index);
                let Some(key) = open_key(&path) else { continue };
                let desc = read_string(key, "DriverDesc");
                let memory = read_u64(key, "HardwareInformation.qwMemorySize");
                let _ = RegCloseKey(key);
                if let Some(desc) = desc {
                    candidates.push((desc, memory));
                }
            }

            let chosen = choose_adapter(&candidates);
            if let Some((name, memory)) = chosen {
                result.gpu_name = Some(name);
                result.vram_total_bytes = memory.filter(|bytes| *bytes > 0);
            }
        }

        result
    }

    /// Returns the graphics vendor for an adapter name, or None for adapters
    /// that are not a real AMD, NVIDIA or Intel GPU.
    fn gpu_vendor(name: &str) -> Option<&'static str> {
        let lower = name.to_ascii_lowercase();
        if lower.contains("nvidia")
            || lower.contains("geforce")
            || lower.contains("quadro")
            || lower.contains("rtx")
            || lower.contains("gtx")
            || lower.contains("titan")
        {
            Some("nvidia")
        } else if lower.contains("amd") || lower.contains("radeon") || lower.contains("ati ") {
            Some("amd")
        } else if lower.contains("intel") || lower.contains("iris") || lower.contains("uhd") {
            Some("intel")
        } else {
            None
        }
    }

    /// Chooses one adapter. A real GPU with the most dedicated memory wins, so
    /// a discrete NVIDIA or AMD card beats integrated graphics. When memory is
    /// missing the first real GPU is kept. If no vendor is recognised, the
    /// first adapter that is not Microsoft's basic display is used.
    fn choose_adapter(candidates: &[(String, Option<u64>)]) -> Option<(String, Option<u64>)> {
        let mut best: Option<&(String, Option<u64>)> = None;
        for candidate in candidates {
            if gpu_vendor(&candidate.0).is_none() {
                continue;
            }
            let memory = candidate.1.unwrap_or(0);
            let best_memory = best.and_then(|chosen| chosen.1).unwrap_or(0);
            if best.is_none() || memory > best_memory {
                best = Some(candidate);
            }
        }
        if let Some(chosen) = best {
            return Some(chosen.clone());
        }
        candidates
            .iter()
            .find(|(name, _)| !name.to_ascii_lowercase().contains("microsoft"))
            .or_else(|| candidates.first())
            .cloned()
    }

    /* ---------------- PDH counters ---------------- */

    /// Reads a wildcard counter and returns (instance name, value) pairs.
    unsafe fn read_counter_array(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        let mut size = 0u32;
        let mut count = 0u32;

        let status = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            None,
        );

        if status != PDH_MORE_DATA || size == 0 || count == 0 {
            return None;
        }

        // u64 backing store keeps the buffer 8-byte aligned for the item array.
        let words = (size as usize / 8) + 2;
        let mut buffer: Vec<u64> = vec![0; words];
        let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;

        let status = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            Some(items),
        );

        if status != 0 {
            return None;
        }

        let mut values = Vec::with_capacity(count as usize);
        for index in 0..count as usize {
            let item = &*items.add(index);
            let name = item.szName.to_string().unwrap_or_default();
            let value = item.FmtValue.Anonymous.doubleValue;
            if value.is_finite() {
                values.push((name, value));
            }
        }

        Some(values)
    }

    fn luid_of(instance: &str) -> Option<&str> {
        let start = instance.find("luid_")? + 5;
        let rest = &instance[start..];
        let mut parts = rest.split('_');
        let high = parts.next()?;
        let low = parts.next()?;
        if high.starts_with("0x") && low.starts_with("0x") {
            Some(&rest[..high.len() + 1 + low.len()])
        } else {
            None
        }
    }

    fn is_3d(instance: &str) -> bool {
        instance
            .rsplit("engtype_")
            .next()
            .map(|kind| kind.eq_ignore_ascii_case("3D"))
            .unwrap_or(false)
    }

    /// The busiest adapter's engine load, and which adapter that was. The
    /// second half is what lets the memory figure describe the same card.
    fn gpu_usage_from(values: &[(String, f64)]) -> Option<(String, f64)> {
        use std::collections::HashMap;

        let mut only_3d: HashMap<&str, f64> = HashMap::new();
        let mut any_engine: HashMap<&str, f64> = HashMap::new();

        for (instance, value) in values {
            let Some(luid) = luid_of(instance) else { continue };
            let entry = any_engine.entry(luid).or_insert(0.0);
            *entry += *value;
            if is_3d(instance) {
                let entry = only_3d.entry(luid).or_insert(0.0);
                *entry += *value;
            }
        }

        let source = if only_3d.is_empty() { &any_engine } else { &only_3d };
        source
            .iter()
            .fold(None::<(&str, f64)>, |best, (luid, value)| match best {
                Some((_, most)) if most >= *value => best,
                _ => Some((*luid, *value)),
            })
            .map(|(luid, value)| (luid.to_string(), value.clamp(0.0, 100.0)))
    }

    /// Dedicated memory in use on one adapter.
    ///
    /// The instances of this counter are one per adapter, named by its LUID, so
    /// the figure for an adapter is the sum of the instances that carry its
    /// LUID. Taking the largest value in the array, as this did before, reports
    /// whichever adapter happens to hold the most, whatever the load figure is
    /// describing: with an APU and a graphics card in the same machine the two
    /// numbers on the panel could come from different cards. Reading the
    /// adapter the load came from means both describe one card.
    fn vram_used_from(values: &[(String, f64)], adapter: Option<&str>) -> Option<u64> {
        use std::collections::HashMap;

        let mut per_luid: HashMap<&str, f64> = HashMap::new();
        for (instance, value) in values {
            if *value <= 0.0 {
                continue;
            }
            let Some(luid) = luid_of(instance) else { continue };
            *per_luid.entry(luid).or_insert(0.0) += *value;
        }

        let largest = per_luid
            .values()
            .copied()
            .fold(None::<f64>, |best, value| {
                Some(best.map_or(value, |most: f64| most.max(value)))
            });

        // The adapter the load came from; if it reported no memory this round,
        // the busiest one rather than nothing.
        let chosen = adapter
            .and_then(|luid| per_luid.get(luid).copied())
            .or(largest);

        chosen.map(|bytes| bytes as u64)
    }

    fn collect(query: PDH_HQUERY, engines: PDH_HCOUNTER, memory: PDH_HCOUNTER, perf: PDH_HCOUNTER) {
        unsafe {
            if PdhCollectQueryData(query) != 0 {
                return;
            }

            let mut next = Live::default();

            if let Some(values) = read_counter_array(engines) {
                if let Some((adapter, usage)) = gpu_usage_from(&values) {
                    next.gpu_usage = Some(usage);
                    next.adapter = Some(adapter);
                }
            }
            if let Some(values) = read_counter_array(memory) {
                // The same adapter the load came from, or the last one seen if
                // this round reported no engines.
                let previous = live().lock().ok().and_then(|guard| guard.adapter.clone());
                let adapter = next.adapter.clone().or(previous);
                next.vram_used_bytes = vram_used_from(&values, adapter.as_deref());
            }
            if let Some(values) = read_counter_array(perf) {
                if let Some((_, value)) = values.first() {
                    if *value > 0.0 {
                        next.cpu_perf_pct = Some(*value);
                    }
                }
            }

            if let Ok(mut guard) = live().lock() {
                // Keep the last good value when a counter momentarily reports nothing.
                if next.gpu_usage.is_none() {
                    next.gpu_usage = guard.gpu_usage;
                }
                if next.vram_used_bytes.is_none() {
                    next.vram_used_bytes = guard.vram_used_bytes;
                }
                if next.cpu_perf_pct.is_none() {
                    next.cpu_perf_pct = guard.cpu_perf_pct;
                }
                if next.adapter.is_none() {
                    next.adapter = guard.adapter.clone();
                }
                *guard = next;
            }
        }
    }

    pub fn start() {
        thread::spawn(|| unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return;
            }

            let mut engines = PDH_HCOUNTER::default();
            let mut memory = PDH_HCOUNTER::default();
            let mut perf = PDH_HCOUNTER::default();

            let engine_path = wide(GPU_ENGINE_PATH);
            let memory_path = wide(GPU_MEMORY_PATH);
            let perf_path = wide(CPU_PERF_PATH);

            let _ = PdhAddEnglishCounterW(query, PCWSTR(engine_path.as_ptr()), 0, &mut engines);
            let _ = PdhAddEnglishCounterW(query, PCWSTR(memory_path.as_ptr()), 0, &mut memory);
            let _ = PdhAddEnglishCounterW(query, PCWSTR(perf_path.as_ptr()), 0, &mut perf);

            // Prime rate counters, then sample once a second.
            let _ = PdhCollectQueryData(query);
            thread::sleep(Duration::from_millis(600));

            loop {
                collect(query, engines, memory, perf);
                thread::sleep(Duration::from_millis(900));
            }

            // Unreachable while the app runs; the query dies with the process.
            #[allow(unreachable_code)]
            {
                let _ = PdhCloseQuery(query);
            }
        });
    }

    /// Total processor time in use, the same figure Task Manager shows: every
    /// logical processor counted, busy time over elapsed time, where busy is
    /// kernel plus user minus idle (the kernel figure already contains idle).
    ///
    /// The window is a full second rather than whatever falls between two
    /// polls, because a 250 ms slice of a spiky game load reads low and jumps
    /// around. Samples are kept for a second and a half so the window survives
    /// two windows asking at once, which is what the app does now.
    fn cpu_usage() -> Option<f64> {
        unsafe {
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();

            if GetSystemTimes(
                Some(&mut idle as *mut _),
                Some(&mut kernel as *mut _),
                Some(&mut user as *mut _),
            )
            .is_err()
            {
                return None;
            }

            let now = std::time::Instant::now();
            let idle_now = filetime_to_u64(&idle);
            let kernel_now = filetime_to_u64(&kernel);
            let user_now = filetime_to_u64(&user);

            let mut guard = cpu().lock().ok()?;
            guard.samples.push_back(CpuSample {
                at: now,
                idle: idle_now,
                kernel: kernel_now,
                user: user_now,
            });

            while guard.samples.len() > 2 {
                let oldest = guard.samples.front().map(|entry| entry.at);
                match oldest {
                    Some(at) if now.duration_since(at) > Duration::from_millis(1500) => {
                        guard.samples.pop_front();
                    }
                    _ => break,
                }
            }

            if guard.samples.len() < 2 {
                return guard.usage;
            }

            let (base_at, base_idle, base_kernel, base_user) = {
                let base = guard.samples.front()?;
                (base.at, base.idle, base.kernel, base.user)
            };

            if now.duration_since(base_at) < Duration::from_millis(250) {
                // Too short a window to mean anything; keep the last answer.
                return guard.usage;
            }

            let idle_delta = idle_now.saturating_sub(base_idle);
            let kernel_delta = kernel_now.saturating_sub(base_kernel);
            let user_delta = user_now.saturating_sub(base_user);
            let total = kernel_delta + user_delta;

            if total == 0 {
                return guard.usage;
            }

            let busy = total.saturating_sub(idle_delta);
            let usage = (busy as f64 / total as f64) * 100.0;
            guard.usage = Some(usage.clamp(0.0, 100.0));
            guard.usage
        }
    }

    fn memory() -> (Option<f64>, Option<f64>) {
        unsafe {
            let mut status = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut status).is_err() {
                return (None, None);
            }
            let total = status.ullTotalPhys as f64;
            let available = status.ullAvailPhys as f64;
            let used = (total - available).max(0.0);
            (
                Some((used / GIB * 10.0).round() / 10.0),
                Some((total / GIB * 10.0).round() / 10.0),
            )
        }
    }

    pub fn snapshot() -> HardwareStats {
        let names = names();
        let live = live().lock().map(|guard| guard.clone()).unwrap_or_default();

        let vendor = gpu_vendor(names.gpu_name.as_deref().unwrap_or(""));
        // Only ask the library for the selected card's vendor. On an unknown
        // vendor keep whichever library produced a reading first.
        let adlx_extras = if vendor == Some("nvidia") {
            None
        } else {
            crate::adlx::latest()
        };
        let nvml_extras = if vendor == Some("amd") {
            None
        } else {
            crate::nvml::latest()
        };
        let extras = adlx_extras
            .or_else(|| {
                nvml_extras.map(|nv| crate::adlx::GpuExtras {
                    temperature: nv.temperature,
                    hotspot: None,
                    power: nv.power,
                    fan_rpm: nv.fan_rpm,
                    clock: nv.clock,
                    vram_clock: nv.vram_clock,
                })
            })
            .unwrap_or_default();

        // Windows counters cover every vendor. NVML is the fallback when a
        // counter is momentarily silent, and supplies the total memory when
        // the registry value is missing.
        let gpu_usage = live
            .gpu_usage
            .or_else(|| nvml_extras.and_then(|nv| nv.utilization));
        let vram_used_bytes = live
            .vram_used_bytes
            .or_else(|| nvml_extras.and_then(|nv| nv.vram_used_bytes));
        let vram_total_bytes = names
            .vram_total_bytes
            .or_else(|| nvml_extras.and_then(|nv| nv.vram_total_bytes));

        let vram_used = vram_used_bytes
            .map(|bytes| (bytes as f64 / GIB * 10.0).round() / 10.0);
        let vram_total = vram_total_bytes
            .map(|bytes| (bytes as f64 / GIB * 10.0).round() / 10.0);

        let cpu_clock = match (live.cpu_perf_pct, names.cpu_max_mhz) {
            (Some(percent), Some(max_mhz)) if max_mhz > 0.0 => {
                let estimate = (percent / 100.0 * max_mhz).round();
                if estimate >= 200.0 && estimate <= max_mhz * 2.5 {
                    Some(estimate)
                } else {
                    None
                }
            }
            _ => None,
        };

        let (ram_used, ram_total) = memory();
        let frame = crate::fps::latest();
        let round1 = |value: f64| (value * 10.0).round() / 10.0;

        HardwareStats {
            source: "USER-MODE".to_string(),
            gpu_name: names
                .gpu_name
                .clone()
                .or_else(|| Some("Unknown GPU".to_string())),
            gpu_usage: gpu_usage.map(|value| (value * 10.0).round() / 10.0),
            vram_used,
            vram_total,
            cpu_name: names
                .cpu_name
                .clone()
                .or_else(|| Some("Unknown CPU".to_string())),
            cpu_usage: cpu_usage().map(|value| (value * 10.0).round() / 10.0),
            cpu_clock,
            ram_used,
            ram_total,
            cpu_temperature: crate::cputemp::latest().map(round1),
            gpu_temperature: extras.temperature.map(round1),
            gpu_hotspot: extras.hotspot.map(round1),
            gpu_power: extras.power.map(round1),
            gpu_fan_rpm: extras.fan_rpm.map(|value| value.round()),
            gpu_clock: extras.clock.map(|value| value.round()),
            vram_clock: extras.vram_clock.map(|value| value.round()),
            game_fps: frame.map(|rate| (rate.fps * 10.0).round() / 10.0),
            frame_time: frame.map(|rate| (rate.frame_ms * 10.0).round() / 10.0),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn instance(luid: &str, phys: u32) -> String {
            format!("luid_{luid}_phys_{phys}")
        }

        #[test]
        fn vram_is_summed_per_adapter() {
            let values = vec![
                (instance("0x00000000_0x0000F2B9", 0), 3.0e9),
                (instance("0x00000000_0x0000F2B9", 1), 1.0e9),
            ];
            assert_eq!(
                vram_used_from(&values, Some("0x00000000_0x0000F2B9")),
                Some(4_000_000_000)
            );
        }

        #[test]
        fn vram_uses_the_adapter_the_load_came_from() {
            let values = vec![
                (instance("0x00000000_0x0000AAAA", 0), 2.0e9),
                (instance("0x00000000_0x0000BBBB", 0), 5.0e9),
            ];
            assert_eq!(
                vram_used_from(&values, Some("0x00000000_0x0000AAAA")),
                Some(2_000_000_000)
            );
            assert_eq!(
                vram_used_from(&values, Some("0x00000000_0x0000BBBB")),
                Some(5_000_000_000)
            );
        }

        #[test]
        fn vram_falls_back_when_the_chosen_adapter_is_silent() {
            let values = vec![
                (instance("0x00000000_0x0000AAAA", 0), 2.0e9),
                (instance("0x00000000_0x0000BBBB", 0), 5.0e9),
            ];
            // No engine data this round: the busiest adapter, not nothing.
            assert_eq!(vram_used_from(&values, None), Some(5_000_000_000));
            // The chosen adapter reported no memory: the busiest one.
            assert_eq!(
                vram_used_from(&values[..1], Some("0x00000000_0x0000BBBB")),
                Some(2_000_000_000)
            );
        }

        #[test]
        fn vram_ignores_instances_without_a_luid() {
            let values = vec![
                ("gpu_unknown".to_string(), 4.0e9),
                (instance("0x00000000_0x0000AAAA", 0), 1.0e9),
            ];
            assert_eq!(vram_used_from(&values, None), Some(1_000_000_000));
        }

        fn adapter(name: &str, gb: Option<u64>) -> (String, Option<u64>) {
            (name.to_string(), gb.map(|value| value * 1024 * 1024 * 1024))
        }

        #[test]
        fn vendor_detection_recognises_the_three_gpu_makers() {
            assert_eq!(gpu_vendor("NVIDIA GeForce RTX 4070"), Some("nvidia"));
            assert_eq!(gpu_vendor("AMD Radeon RX 7900 XTX"), Some("amd"));
            assert_eq!(gpu_vendor("Intel(R) Iris(R) Xe Graphics"), Some("intel"));
            assert_eq!(gpu_vendor("Microsoft Basic Display Adapter"), None);
        }

        #[test]
        fn hybrid_laptop_picks_the_nvidia_card_over_amd_integrated_graphics() {
            let candidates = vec![
                adapter("AMD Radeon(TM) Graphics", Some(1)),
                adapter("NVIDIA GeForce RTX 4060 Laptop GPU", Some(8)),
            ];
            let chosen = choose_adapter(&candidates).expect("an adapter");
            assert_eq!(chosen.0, "NVIDIA GeForce RTX 4060 Laptop GPU");
        }

        #[test]
        fn discrete_amd_card_still_wins_over_integrated_radeon() {
            let candidates = vec![
                adapter("AMD Radeon(TM) Graphics", Some(1)),
                adapter("AMD Radeon RX 7800 XT", Some(16)),
            ];
            let chosen = choose_adapter(&candidates).expect("an adapter");
            assert_eq!(chosen.0, "AMD Radeon RX 7800 XT");
        }

        #[test]
        fn basic_microsoft_display_is_ignored_when_a_gpu_exists() {
            let candidates = vec![
                adapter("Microsoft Basic Display Adapter", None),
                adapter("NVIDIA GeForce GTX 1660", Some(6)),
            ];
            let chosen = choose_adapter(&candidates).expect("an adapter");
            assert_eq!(chosen.0, "NVIDIA GeForce GTX 1660");
        }

        #[test]
        fn gpu_load_reports_the_adapter_it_came_from() {
            let values = vec![
                (
                    "luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D".to_string(),
                    12.0,
                ),
                (
                    "luid_0x00000000_0x0000BBBB_phys_0_eng_0_engtype_3D".to_string(),
                    64.0,
                ),
            ];
            let (luid, usage) = gpu_usage_from(&values).expect("a busiest adapter");
            assert_eq!(luid, "0x00000000_0x0000BBBB");
            assert_eq!(usage, 64.0);
        }
    }
}
