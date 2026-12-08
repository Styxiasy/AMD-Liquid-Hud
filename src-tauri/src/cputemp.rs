// CPU temperature for AMD Ryzen, through the PawnIO driver.
//
// Windows gives ordinary programs no CPU die temperature. The Ryzen reports it in
// a register that is only reachable through the chipset, so this reads it the way
// LibreHardwareMonitor does: the user installs PawnIO (a signed kernel driver
// from pawnio.eu), this program loads the signed AMDFamily17 module into it and
// asks that module for one fixed register, THM_TCON_CUR_TMP at SMN 0x59800.
//
// This program ships no driver and installs none. Everything here is soft: if
// PawnIO is not installed, if the program is not elevated, if the CPU is not an
// AMD part, or if any call fails, no temperature is published and the interface
// shows its dash. The work runs on its own thread, so nothing here can delay
// startup or any other reading. The reason for every state is written to
// %LOCALAPPDATA%\AMDLiquidHUD\cputemp.log.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static LATEST: OnceLock<Mutex<Option<(f64, Instant)>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<(f64, Instant)>> {
    LATEST.get_or_init(|| Mutex::new(None))
}

/// The newest reading, or None when none arrived in the last few seconds.
pub fn latest() -> Option<f64> {
    let guard = slot().lock().ok()?;
    match *guard {
        Some((value, at)) if at.elapsed() <= Duration::from_millis(3500) => Some(value),
        _ => None,
    }
}

fn publish(value: Option<f64>) {
    if let Ok(mut guard) = slot().lock() {
        *guard = value.map(|reading| (reading, Instant::now()));
    }
}

/// Converts the raw THM_TCON_CUR_TMP value to degrees Celsius.
/// CUR_TEMP is bits 31:21 in steps of 0.125 C. Bit 19 (RANGE_SEL) or both
/// TJ_SEL bits (17:16) mean the reading carries a -49 C offset.
/// Returns None for a value that cannot be a real temperature.
pub fn decode_tctl(raw: u32) -> Option<f64> {
    if raw == 0 || raw == u32::MAX {
        return None;
    }
    let offset_flag = raw & 0x0008_0000 != 0 || raw & 0x0003_0000 == 0x0003_0000;
    let mut value = (raw >> 21) as f64 * 0.125;
    if offset_flag {
        value -= 49.0;
    }
    if value.is_finite() && (1.0..=125.0).contains(&value) {
        Some(value)
    } else {
        None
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
    use super::{decode_tctl, publish};
    use std::ffi::c_void;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::thread;
    use std::time::Duration;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_ABANDONED, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Threading::{
        CreateMutexW, ReleaseMutex, WaitForSingleObject,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    // The module is the unmodified signed binary from the official PawnIO.Modules
    // release; see modules/NOTICE.txt.
    static MODULE: &[u8] = include_bytes!("../modules/AMDFamily17.bin");

    // From PawnIO's interface: device type 41394, function codes 0x821 and 0x841.
    const IOCTL_LOAD_BINARY: u32 = (41394u32 << 16) | (0x821 << 2);
    const IOCTL_EXECUTE: u32 = (41394u32 << 16) | (0x841 << 2);
    const FN_NAME_LENGTH: usize = 32;
    const THM_TCON_CUR_TMP: i64 = 0x0005_9800;

    static RUNNING: AtomicBool = AtomicBool::new(false);
    static LAST_LOG: Mutex<String> = Mutex::new(String::new());

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn log(line: &str) {
        // Same line twice in a row adds nothing.
        if let Ok(mut last) = LAST_LOG.lock() {
            if *last == line {
                return;
            }
            *last = line.to_string();
        }
        let Some(base) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let mut path = std::path::PathBuf::from(base);
        path.push("AMDLiquidHUD");
        let _ = std::fs::create_dir_all(&path);
        path.push("cputemp.log");
        // Keep the file small: start over once it grows past 100 KB.
        if std::fs::metadata(&path).map(|m| m.len() > 100_000).unwrap_or(false) {
            let _ = std::fs::remove_file(&path);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{}", line);
        }
    }

    struct Driver {
        handle: HANDLE,
    }

    impl Drop for Driver {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }

    enum OpenError {
        NotInstalled,
        AccessDenied,
        Other(u32),
        LoadRefused(u32),
    }

    fn open_driver() -> Result<Driver, OpenError> {
        let path = wide(r"\\?\GLOBALROOT\Device\PawnIO");
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        let handle = match handle {
            Ok(value) if value != INVALID_HANDLE_VALUE => value,
            _ => {
                let code = unsafe { GetLastError().0 };
                return Err(match code {
                    2 | 3 => OpenError::NotInstalled,
                    5 => OpenError::AccessDenied,
                    other => OpenError::Other(other),
                });
            }
        };
        let driver = Driver { handle };

        let loaded = unsafe {
            DeviceIoControl(
                driver.handle,
                IOCTL_LOAD_BINARY,
                Some(MODULE.as_ptr() as *const c_void),
                MODULE.len() as u32,
                None,
                0,
                None,
                None,
            )
        };
        if loaded.is_err() {
            let code = unsafe { GetLastError().0 };
            return Err(OpenError::LoadRefused(code));
        }
        Ok(driver)
    }

    /// Calls one function of the loaded module and returns its first output word.
    fn execute(driver: &Driver, name: &str, input: &[i64]) -> Option<i64> {
        let mut request = vec![0u8; FN_NAME_LENGTH + input.len() * 8];
        let bytes = name.as_bytes();
        let copy = bytes.len().min(FN_NAME_LENGTH - 1);
        request[..copy].copy_from_slice(&bytes[..copy]);
        for (index, value) in input.iter().enumerate() {
            let start = FN_NAME_LENGTH + index * 8;
            request[start..start + 8].copy_from_slice(&value.to_le_bytes());
        }

        let mut output = [0u8; 8];
        let mut returned = 0u32;
        let result = unsafe {
            DeviceIoControl(
                driver.handle,
                IOCTL_EXECUTE,
                Some(request.as_ptr() as *const c_void),
                request.len() as u32,
                Some(output.as_mut_ptr() as *mut c_void),
                output.len() as u32,
                Some(&mut returned),
                None,
            )
        };
        if result.is_err() || returned < 8 {
            return None;
        }
        Some(i64::from_le_bytes(output))
    }

    /// SMN access goes through a shared PCI index/data pair, so other monitoring
    /// tools take this named mutex around it. Take it too, briefly, and skip the
    /// sample rather than wait if someone else holds it.
    fn read_with_pci_lock(driver: &Driver) -> Option<u32> {
        let name = wide("Global\\Access_PCI");
        let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
        let waited = unsafe { WaitForSingleObject(mutex, 20) };
        let held = waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED;
        let value = if held {
            execute(driver, "ioctl_read_smn", &[THM_TCON_CUR_TMP]).map(|word| word as u32)
        } else {
            None
        };
        unsafe {
            if held {
                let _ = ReleaseMutex(mutex);
            }
            let _ = CloseHandle(mutex);
        }
        value
    }

    fn is_amd() -> bool {
        match crate::hardware::cpu_name() {
            Some(name) => {
                let lower = name.to_ascii_lowercase();
                lower.contains("amd") || lower.contains("ryzen")
            }
            None => false,
        }
    }

    fn sleep_while_running(seconds: u64) {
        for _ in 0..seconds {
            if !RUNNING.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn run() {
        if !is_amd() {
            log("CPU is not an AMD Ryzen; CPU temperature is not available through this route.");
            return;
        }

        while RUNNING.load(Ordering::Relaxed) {
            match open_driver() {
                Err(OpenError::NotInstalled) => {
                    log("PawnIO is not installed (device not found). Install it from pawnio.eu to see CPU temperature. Checking again every 30 s.");
                    sleep_while_running(30);
                }
                Err(OpenError::AccessDenied) => {
                    log("PawnIO is installed but opening it was denied. Run the app as administrator. Checking again every 30 s.");
                    sleep_while_running(30);
                }
                Err(OpenError::LoadRefused(code)) => {
                    log(&format!("PawnIO refused the AMDFamily17 module (Windows error {code}). Checking again every 60 s."));
                    sleep_while_running(60);
                }
                Err(OpenError::Other(code)) => {
                    log(&format!("Could not open PawnIO (Windows error {code}). Checking again every 30 s."));
                    sleep_while_running(30);
                }
                Ok(driver) => {
                    log("PawnIO opened and the AMDFamily17 module loaded.");
                    let mut failures = 0u32;
                    while RUNNING.load(Ordering::Relaxed) {
                        let reading = read_with_pci_lock(&driver).and_then(decode_tctl);
                        match reading {
                            Some(value) => {
                                failures = 0;
                                publish(Some(value));
                            }
                            None => {
                                // One skipped sample (PCI lock busy) is not a
                                // lost sensor; latest() ages the value out.
                                failures += 1;
                                if failures >= 8 {
                                    log("Eight reads in a row gave no usable temperature; reopening the driver.");
                                    break;
                                }
                            }
                        }
                        thread::sleep(Duration::from_secs(1));
                    }
                    // `driver` drops here and closes the handle.
                    sleep_while_running(5);
                }
            }
        }
    }

    pub fn start() {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let spawned = thread::Builder::new().name("cputemp".into()).spawn(|| {
            // A panic here must end only this thread.
            let _ = std::panic::catch_unwind(run);
        });
        if spawned.is_err() {
            RUNNING.store(false, Ordering::SeqCst);
        }
    }

    pub fn stop() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::decode_tctl;

    #[test]
    fn decodes_plain_values() {
        // 60.0 C = 480 steps of 0.125, stored in bits 31:21.
        assert_eq!(decode_tctl(480 << 21), Some(60.0));
    }

    #[test]
    fn applies_the_offset_flags() {
        // 105.0 C raw with RANGE_SEL set reads 56.0 C.
        assert_eq!(decode_tctl((840 << 21) | 0x0008_0000), Some(56.0));
        assert_eq!(decode_tctl((840 << 21) | 0x0003_0000), Some(56.0));
        assert_eq!(decode_tctl((840 << 21) | 0x0001_0000), Some(105.0));
    }

    #[test]
    fn rejects_impossible_values() {
        assert_eq!(decode_tctl(0), None);
        assert_eq!(decode_tctl(u32::MAX), None);
    }
}
