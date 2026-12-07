// Detects whether a fullscreen game has the foreground, so the interface can
// move into its overlay strip on its own and back out when the game closes.
//
// This reads three things about the window that has focus: its size, its
// position, and whether it is a tool window. It does not touch the game, does
// not read its memory, does not hook it and does not name it. Both exclusive
// fullscreen and borderless fullscreen look the same from here: a visible
// window that starts at the monitor's origin and covers the whole monitor.

#[cfg(target_os = "windows")]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use serde::Serialize;
    use tauri::{Emitter, Manager};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
        IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
    };

    #[derive(Clone, Serialize, PartialEq)]
    struct Activity {
        active: bool,
        exe: Option<String>,
        /// The game window itself, so the strip can be tied to it. Not sent to
        /// the page: it is a handle, and only Rust uses it.
        #[serde(skip)]
        hwnd: isize,
    }

    /// File name of the program that owns a window, lower-cased. Asking for a
    /// limited query right is enough and works for elevated games too.
    unsafe fn program_name(window: windows::Win32::Foundation::HWND) -> Option<String> {
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid as *mut u32));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; 1024];
        let mut length = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..(length as usize).min(buffer.len())]);
        let name = path.rsplit(['\\', '/']).next()?.trim().to_ascii_lowercase();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }

    static RUNNING: AtomicBool = AtomicBool::new(true);

    /// Some(true)/Some(false) when the answer is clear, None when the HUD
    /// itself has the focus: clicking or dragging the strip must not read as
    /// "the game ended", so the previous answer stands.
    fn fullscreen_in_front(app: &tauri::AppHandle) -> Option<Activity> {
        unsafe {
            let foreground = GetForegroundWindow();

            if foreground.0.is_null() {
                return Some(Activity { active: false, exe: None, hwnd: 0 });
            }

            // The HUD itself is never a game.
            if let Some(window) = app.get_webview_window("main") {
                if let Ok(own) = window.hwnd() {
                    if own.0 as usize == foreground.0 as usize {
                        return None;
                    }
                }
            }

            if !IsWindowVisible(foreground).as_bool() {
                return Some(Activity { active: false, exe: None, hwnd: 0 });
            }

            // Palettes and other tool windows are never games.
            let style = GetWindowLongW(foreground, GWL_EXSTYLE) as u32;
            if style & WS_EX_TOOLWINDOW.0 != 0 {
                return Some(Activity { active: false, exe: None, hwnd: 0 });
            }

            let mut rect = RECT::default();
            if GetWindowRect(foreground, &mut rect).is_err() {
                return Some(Activity { active: false, exe: None, hwnd: 0 });
            }

            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;

            if width < 640 || height < 360 {
                return Some(Activity { active: false, exe: None, hwnd: 0 });
            }

            let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };

            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Some(Activity { active: false, exe: None, hwnd: 0 });
            }

            let screen_width = info.rcMonitor.right - info.rcMonitor.left;
            let screen_height = info.rcMonitor.bottom - info.rcMonitor.top;

            // A maximised desktop window is a few pixels larger than its
            // monitor and does not start at the monitor's origin, so it fails
            // both of these while a fullscreen game passes both.
            let covers = width >= screen_width - 4 && height >= screen_height - 4;
            let at_origin = (rect.left - info.rcMonitor.left).abs() <= 2
                && (rect.top - info.rcMonitor.top).abs() <= 2;

            let active = covers && at_origin;
            Some(Activity {
                active,
                exe: if active { program_name(foreground) } else { None },
                hwnd: if active { foreground.0 as isize } else { 0 },
            })
        }
    }

    pub fn watch(app: tauri::AppHandle) {
        thread::spawn(move || {
            let mut was = Activity { active: false, exe: None, hwnd: 0 };

            while RUNNING.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(2500));

                let Some(now) = fullscreen_in_front(&app) else {
                    continue;
                };

                if now != was {
                    was = now.clone();
                    // The windows move before the page hears about it: a game
                    // starting must not wait for a repaint.
                    crate::shell::set_game_window(was.hwnd);
                    crate::shell::game_changed(&app, was.active, was.exe.clone());
                    let _ = app.emit("game-activity", was.clone());
                }
            }
        });
    }

    pub fn stop() {
        RUNNING.store(false, Ordering::Relaxed);
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn watch(_app: tauri::AppHandle) {}
    pub fn stop() {}
}

pub use imp::{stop, watch};
