// ETW frame timing for the AMD Liquid HUD.
//
// FPS and frame time come from the same Event Tracing for Windows providers
// Intel's PresentMon reads:
//
//   Microsoft-Windows-DXGI  {CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}
//                           Present_Start = event 42
//   Microsoft-Windows-D3D9  {783ACA0A-790E-4D7F-8451-AA850511C6B9}
//                           Present_Start = event 1
//
// One present is one frame. D3D11 and D3D12 games present through a DXGI
// swapchain, so their frames arrive on the DXGI events; only D3D9 titles use
// the second provider. Nothing is injected into the game, no driver is
// involved, and the game's memory is never touched.
//
// The one thing this needs that nothing else in the app needs: the right to
// control an ETW session. Windows grants that to administrators, to members of
// the "Performance Log Users" group, and to LocalSystem-class services, and to
// nobody else (StartTraceW, ERROR_ACCESS_DENIED). If the session cannot be
// started the app keeps working and the interface keeps its honest "N/A".
//
// Real-time ETW buffers flush once a second at best, so the number trails
// reality by roughly a second. Frame times are exact once they arrive.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub struct FrameRate {
    pub fps: f64,
    pub frame_ms: f64,
}

static LATEST: OnceLock<Mutex<Option<(FrameRate, Instant)>>> = OnceLock::new();

fn latest_slot() -> &'static Mutex<Option<(FrameRate, Instant)>> {
    LATEST.get_or_init(|| Mutex::new(None))
}

/// The most recent reading, or None when nothing is presenting or the ETW
/// session is not running (no rights, or the feature was never started).
pub fn latest() -> Option<FrameRate> {
    let guard = latest_slot().lock().ok()?;
    match *guard {
        Some((rate, at)) if at.elapsed() <= Duration::from_millis(2500) => Some(rate),
        _ => None,
    }
}

fn publish(rate: FrameRate) {
    if let Ok(mut guard) = latest_slot().lock() {
        *guard = Some((rate, Instant::now()));
    }
}

/// Starts the ETW session on a background thread. Safe to call once; calling it
/// again while a session is running does nothing.
pub fn start() {
    #[cfg(target_os = "windows")]
    platform::start();
}

/// Stops the session and waits briefly for the consumer thread to finish.
pub fn stop() {
    #[cfg(target_os = "windows")]
    platform::stop();
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{publish, FrameRate};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::core::{GUID, PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_ALREADY_EXISTS;
    use windows::Win32::System::Diagnostics::Etw::{
        CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, StartTraceW,
        CONTROLTRACE_HANDLE, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW,
        EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, PROCESS_TRACE_MODE_EVENT_RECORD,
        PROCESS_TRACE_MODE_REAL_TIME, WNODE_FLAG_TRACED_GUID,
    };
    use windows::Win32::System::Performance::QueryPerformanceFrequency;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    const SESSION_NAME: &str = "AMDLiquidHUD-FPS";
    const DXGI_PROVIDER: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
    const D3D9_PROVIDER: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
    const PRESENT_KEYWORD: u64 = 0x8000_0000_0000_0002;
    const DXGI_PRESENT_START: u16 = 42;
    const D3D9_PRESENT_START: u16 = 1;
    const ENABLE_PROVIDER: u32 = 1;
    const WINDOW_MILLIS: f64 = 500.0;
    const STALE_MILLIS: u64 = 2500;

    struct Window {
        start_ticks: i64,
        frames: u32,
    }

    #[derive(Default)]
    struct Tracker {
        windows: HashMap<u32, Window>,
        recent: HashMap<u32, (f64, Instant)>,
    }

    static TRACKER: OnceLock<Mutex<Tracker>> = OnceLock::new();
    static FREQ: OnceLock<i64> = OnceLock::new();
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static SESSION: AtomicU64 = AtomicU64::new(0);

    fn tracker() -> &'static Mutex<Tracker> {
        TRACKER.get_or_init(|| Mutex::new(Tracker::default()))
    }

    fn freq() -> i64 {
        *FREQ.get_or_init(|| {
            let mut value = 0i64;
            unsafe {
                let _ = QueryPerformanceFrequency(&mut value);
            }
            if value <= 0 {
                1
            } else {
                value
            }
        })
    }

    fn foreground_pid() -> Option<u32> {
        unsafe {
            let window = GetForegroundWindow();
            if window.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            let thread = GetWindowThreadProcessId(window, Some(&mut pid as *mut u32));
            if thread == 0 || pid == 0 {
                None
            } else {
                Some(pid)
            }
        }
    }

    fn session_name() -> Vec<u16> {
        SESSION_NAME.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// A zeroed EVENT_TRACE_PROPERTIES followed by the session name, aligned to
    /// 8 bytes. Returned with its storage so the buffer outlives the call.
    fn properties(name: &[u16]) -> (Vec<u64>, *mut EVENT_TRACE_PROPERTIES) {
        let header = std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
        let total = header + name.len() * std::mem::size_of::<u16>();
        let mut storage = vec![0u64; total.div_ceil(std::mem::size_of::<u64>())];
        let props = storage.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        unsafe {
            (*props).Wnode.BufferSize = total as u32;
            (*props).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            (*props).Wnode.ClientContext = 1; // QPC timestamps
            (*props).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
            (*props).FlushTimer = 1;
            (*props).LoggerNameOffset = header as u32;
            let destination = (props as *mut u8).add(header) as *mut u16;
            std::ptr::copy_nonoverlapping(name.as_ptr(), destination, name.len());
        }
        (storage, props)
    }

    fn stop_session(handle: CONTROLTRACE_HANDLE, name: &[u16]) {
        let (_storage, props) = properties(name);
        unsafe {
            let _ = ControlTraceW(handle, PCWSTR(name.as_ptr()), props, EVENT_TRACE_CONTROL_STOP);
        }
    }

    fn start_session(name: &[u16]) -> Result<CONTROLTRACE_HANDLE, u32> {
        let (_storage, props) = properties(name);
        unsafe {
            // A session left behind by an earlier run would block this one, so
            // clear it first. "Not found" is the normal case and is ignored.
            stop_session(CONTROLTRACE_HANDLE::default(), name);

            let mut handle = CONTROLTRACE_HANDLE::default();
            let mut status = StartTraceW(&mut handle, PCWSTR(name.as_ptr()), props);
            if status == ERROR_ALREADY_EXISTS {
                stop_session(CONTROLTRACE_HANDLE::default(), name);
                status = StartTraceW(&mut handle, PCWSTR(name.as_ptr()), props);
            }
            if status.0 != 0 {
                return Err(status.0);
            }

            for provider in [DXGI_PROVIDER, D3D9_PROVIDER] {
                let enabled = EnableTraceEx2(
                    handle,
                    &provider,
                    ENABLE_PROVIDER,
                    0,
                    PRESENT_KEYWORD,
                    0,
                    0,
                    None,
                );
                if enabled.0 != 0 {
                    stop_session(handle, name);
                    return Err(enabled.0);
                }
            }
            Ok(handle)
        }
    }

    unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
        if record.is_null() {
            return;
        }
        let event = unsafe { &*record };
        let header = &event.EventHeader;
        let id = header.EventDescriptor.Id;
        if id != DXGI_PRESENT_START && id != D3D9_PRESENT_START {
            return;
        }
        let pid = header.ProcessId;
        if pid == 0 {
            return;
        }
        count_present(pid, header.TimeStamp);
    }

    fn count_present(pid: u32, ticks: i64) {
        let Ok(mut tracker) = tracker().lock() else {
            return;
        };
        let span = freq() * WINDOW_MILLIS as i64 / 1000;

        // Short-lived processes come and go; do not let their counters pile up.
        if tracker.windows.len() > 64 {
            tracker.windows.retain(|key, _| *key == pid);
        }

        let window = tracker.windows.entry(pid).or_insert(Window {
            start_ticks: ticks,
            frames: 0,
        });
        window.frames += 1;
        if ticks - window.start_ticks < span {
            return;
        }
        let elapsed_ms = (ticks - window.start_ticks) as f64 * 1000.0 / freq() as f64;
        let frames = window.frames as f64;
        window.frames = 0;
        window.start_ticks = ticks;
        if elapsed_ms <= 0.0 || frames < 1.0 {
            return;
        }

        let fps = frames * 1000.0 / elapsed_ms;
        tracker.recent.insert(pid, (fps, Instant::now()));
        tracker
            .recent
            .retain(|_, (_, at)| at.elapsed() <= Duration::from_millis(STALE_MILLIS));

        // The foreground window's process is the honest default. If it is not
        // presenting (a launcher, a browser, this overlay), fall back to the
        // busiest presenter, which is the one drawing the most frames.
        let foreground = foreground_pid();
        let target = foreground
            .filter(|candidate| tracker.recent.contains_key(candidate))
            .or_else(|| {
                tracker
                    .recent
                    .iter()
                    .max_by(|left, right| left.1 .0.total_cmp(&right.1 .0))
                    .map(|(candidate, _)| *candidate)
            });

        if let Some(chosen) = target {
            if let Some((fps, _)) = tracker.recent.get(&chosen) {
                let fps = *fps;
                if fps.is_finite() && fps > 0.0 {
                    publish(FrameRate {
                        fps,
                        frame_ms: 1000.0 / fps,
                    });
                }
            }
        }
    }

    fn consume(handle: CONTROLTRACE_HANDLE, name: &[u16]) {
        let mut logfile: EVENT_TRACE_LOGFILEW = unsafe { std::mem::zeroed() };
        logfile.LoggerName = PWSTR(name.as_ptr() as *mut u16);
        // Writing a union field is safe in Rust; only reading one is unsafe.
        logfile.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        logfile.Anonymous2.EventRecordCallback = Some(on_event);

        let trace = unsafe { OpenTraceW(&mut logfile) };
        if trace.Value == u64::MAX {
            stop_session(handle, name);
            return;
        }

        let handles = [trace];
        unsafe {
            let _ = ProcessTrace(&handles, None, None);
        }
        unsafe {
            let _ = CloseTrace(trace);
        }
        stop_session(handle, name);
    }

    fn run_session() {
        let name = session_name();
        match start_session(&name) {
            Ok(handle) => {
                SESSION.store(handle.Value, Ordering::SeqCst);
                consume(handle, &name);
                SESSION.store(0, Ordering::SeqCst);
            }
            Err(_code) => {
                // Access denied means the user is not in "Performance Log
                // Users" and the app is not elevated. FPS stays N/A.
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    }

    pub fn start() {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = tracker();
        let _ = freq();
        let spawned = std::thread::Builder::new()
            .name("hud-etw-fps".to_string())
            .spawn(run_session);
        if spawned.is_err() {
            RUNNING.store(false, Ordering::SeqCst);
        }
    }

    pub fn stop() {
        let value = SESSION.load(Ordering::SeqCst);
        if value != 0 {
            let name = session_name();
            stop_session(CONTROLTRACE_HANDLE { Value: value }, &name);
        }
        for _ in 0..50 {
            if !RUNNING.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
