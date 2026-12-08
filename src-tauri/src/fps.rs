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

/// Counts presents into a frame rate.
///
/// The counting is separated from ETW so it can be proved with tests rather
/// than argued about. Two rules matter:
///
/// * One frame can arrive as more than one event. A Direct3D 9 game on Windows
///   10 presents through the 9-on-12 layer, so the same frame shows up once on
///   the D3D9 provider and once on the DXGI provider, and some drivers emit the
///   present twice. Any event that lands within DUPLICATE_MILLIS of the frame
///   before it is the same frame and is not counted. The window is short enough
///   that a real 500 fps stream still counts every frame.
/// * The rate is frames over the elapsed time of the window, not a doubled or
///   halved conversion of anything else.
pub struct FrameCounter {
    freq: i64,
    span_ticks: i64,
    duplicate_ticks: i64,
    start_ticks: i64,
    last_ticks: i64,
    frames: u32,
    duplicates: u32,
    started: bool,
}

const WINDOW_MILLIS: i64 = 500;
const DUPLICATE_MILLIS: i64 = 2;

impl FrameCounter {
    pub fn new(freq: i64) -> Self {
        let freq = freq.max(1);
        Self {
            freq,
            span_ticks: freq * WINDOW_MILLIS / 1000,
            duplicate_ticks: freq * DUPLICATE_MILLIS / 1000,
            start_ticks: 0,
            last_ticks: 0,
            frames: 0,
            duplicates: 0,
            started: false,
        }
    }

    /// One present. Returns the frame rate when a window has just closed.
    pub fn push(&mut self, ticks: i64) -> Option<f64> {
        // After a long silence (loading screen, minimized game) start a new
        // window, or the gap is averaged in and reads as a fraction of a frame.
        if !self.started || ticks - self.last_ticks > self.freq * 5 / 2 {
            self.started = true;
            self.start_ticks = ticks;
            self.last_ticks = ticks;
            self.frames = 1;
            return None;
        }

        if ticks >= self.last_ticks && ticks - self.last_ticks < self.duplicate_ticks {
            self.duplicates += 1;
            return None;
        }

        self.last_ticks = ticks;
        self.frames += 1;

        if ticks - self.start_ticks < self.span_ticks {
            return None;
        }

        let elapsed_ms = (ticks - self.start_ticks) as f64 * 1000.0 / self.freq as f64;
        // The frame that opened the window is the zero of the elapsed time, so
        // it is not one of the frames that elapsed: a 60 Hz stream over 500 ms
        // is thirty frames, not thirty-one.
        let frames = self.frames.saturating_sub(1) as f64;
        // The closing frame opens the next window, exactly as the first frame
        // opened this one: the next window starts at 1, not 0, or every window
        // after the first loses its opening frame and reads low (60 Hz read as
        // 58, 500 as 498).
        self.frames = 1;
        self.start_ticks = ticks;

        if elapsed_ms <= 0.0 || frames < 1.0 {
            return None;
        }

        Some(frames * 1000.0 / elapsed_ms)
    }

    pub fn duplicates(&self) -> u32 {
        self.duplicates
    }
}

#[cfg(test)]
mod tests {
    use super::FrameCounter;

    const FREQ: i64 = 10_000_000; // 10 MHz, the usual Windows value

    fn run(rate: f64, millis: i64, duplicate_after_micros: Option<i64>) -> Option<f64> {
        let mut counter = FrameCounter::new(FREQ);
        let step = (FREQ as f64 / rate) as i64;
        let mut last = None;
        let mut ticks = 0i64;
        while ticks <= FREQ * millis / 1000 {
            last = counter.push(ticks).or(last);
            if let Some(offset) = duplicate_after_micros {
                // The same frame arriving a second time, from the other provider.
                counter.push(ticks + offset * FREQ / 1_000_000);
            }
            ticks += step;
        }
        last
    }

    #[test]
    fn sixty_frames_a_second_reads_sixty() {
        let fps = run(60.0, 2000, None).expect("a rate");
        assert!((fps - 60.0).abs() < 0.5, "{fps}");
    }

    #[test]
    fn a_duplicate_event_does_not_double_the_rate() {
        let fps = run(60.0, 2000, Some(200)).expect("a rate");
        assert!((fps - 60.0).abs() < 0.5, "{fps}");
    }

    #[test]
    fn a_duplicate_on_every_frame_of_an_uncapped_game_is_still_its_own_rate() {
        let fps = run(144.0, 2000, Some(150)).expect("a rate");
        assert!((fps - 144.0).abs() < 2.0, "{fps}");
    }

    #[test]
    fn uncapped_still_reads_its_own_rate() {
        for rate in [144.0, 240.0, 500.0] {
            let fps = run(rate, 2000, None).expect("a rate");
            assert!((fps - rate).abs() < 2.0, "{rate} read as {fps}");
        }
    }

    #[test]
    fn a_long_pause_is_not_averaged_into_the_rate() {
        let mut counter = FrameCounter::new(FREQ);
        counter.push(0);
        assert_eq!(counter.push(FREQ * 10), None);
    }

    #[test]
    fn a_real_frame_three_milliseconds_later_is_not_a_duplicate() {
        let mut counter = FrameCounter::new(FREQ);
        counter.push(0);
        counter.push(FREQ / 1000 * 3); // 3 ms later
        assert_eq!(counter.duplicates(), 0);
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{publish, FrameCounter, FrameRate};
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
    const STALE_MILLIS: u64 = 2500;

    struct Tracked {
        counter: FrameCounter,
        dxgi: u32,
        d3d9: u32,
    }

    struct Tracker {
        windows: HashMap<u32, Tracked>,
        recent: HashMap<u32, (f64, Instant)>,
        last_log: Instant,
    }

    impl Default for Tracker {
        fn default() -> Self {
            Self {
                windows: HashMap::new(),
                recent: HashMap::new(),
                last_log: Instant::now(),
            }
        }
    }

    /// A short record of what the counter saw, so a wrong reading can be
    /// explained from his machine instead of guessed at.
    fn log_line(text: &str) {
        use std::io::Write;
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let mut path = std::path::PathBuf::from(base);
        path.push("AMDLiquidHUD");
        let _ = std::fs::create_dir_all(&path);
        path.push("fps.log");
        if std::fs::metadata(&path).map(|meta| meta.len() > 2_000_000).unwrap_or(false) {
            return;
        }
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{text}");
        }
    }

    static TRACKER: OnceLock<Mutex<Tracker>> = OnceLock::new();
    static FREQ: OnceLock<i64> = OnceLock::new();
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static SESSION: AtomicU64 = AtomicU64::new(0);
    static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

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

        // The event number alone is not enough. Event 1 is a present only from
        // the D3D9 provider, and 42 only from DXGI; and when a game presents
        // through the 9-on-12 layer the same frame arrives on both.
        let is_dxgi = header.ProviderId == DXGI_PROVIDER && id == DXGI_PRESENT_START;
        let is_d3d9 = header.ProviderId == D3D9_PROVIDER && id == D3D9_PRESENT_START;
        if !is_dxgi && !is_d3d9 {
            return;
        }
        let pid = header.ProcessId;
        if pid == 0 {
            return;
        }
        count_present(pid, header.TimeStamp, is_dxgi);
    }

    fn count_present(pid: u32, ticks: i64, is_dxgi: bool) {
        let Ok(mut tracker) = tracker().lock() else {
            return;
        };

        // Short-lived processes come and go; do not let their counters pile up.
        if tracker.windows.len() > 64 {
            tracker.windows.retain(|key, _| *key == pid);
        }

        let entry = tracker.windows.entry(pid).or_insert_with(|| Tracked {
            counter: FrameCounter::new(freq()),
            dxgi: 0,
            d3d9: 0,
        });

        if is_dxgi {
            entry.dxgi += 1;
        } else {
            entry.d3d9 += 1;
        }

        let Some(fps) = entry.counter.push(ticks) else {
            return;
        };
        if !fps.is_finite() || fps <= 0.0 {
            return;
        }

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

        if tracker.last_log.elapsed() >= Duration::from_secs(5) {
            tracker.last_log = Instant::now();
            let (dxgi, d3d9, duplicates) = tracker
                .windows
                .get(&pid)
                .map(|window| (window.dxgi, window.d3d9, window.counter.duplicates()))
                .unwrap_or((0, 0, 0));
            log_line(&format!(
                "pid={pid} dxgi_events={dxgi} d3d9_events={d3d9} duplicates={duplicates} fps={fps:.1}"
            ));
            if let Some(window) = tracker.windows.get_mut(&pid) {
                window.dxgi = 0;
                window.d3d9 = 0;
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
                // stop() may have run before there was a handle to stop.
                if STOP_REQUESTED.load(Ordering::SeqCst) {
                    stop_session(handle, &name);
                } else {
                    consume(handle, &name);
                }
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
        STOP_REQUESTED.store(false, Ordering::SeqCst);
        if let Ok(mut state) = tracker().lock() {
            state.windows.clear();
            state.recent.clear();
        }
        let _ = freq();
        let spawned = std::thread::Builder::new()
            .name("hud-etw-fps".to_string())
            .spawn(run_session);
        if spawned.is_err() {
            RUNNING.store(false, Ordering::SeqCst);
        }
    }

    pub fn stop() {
        STOP_REQUESTED.store(true, Ordering::SeqCst);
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
