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
    use tauri::{Emitter, Manager};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongW, GetWindowRect, IsWindowVisible, GWL_EXSTYLE,
        WS_EX_TOOLWINDOW,
    };

    static RUNNING: AtomicBool = AtomicBool::new(true);

    /// Some(true)/Some(false) when the answer is clear, None when the HUD
    /// itself has the focus: clicking or dragging the strip must not read as
    /// "the game ended", so the previous answer stands.
    fn fullscreen_in_front(app: &tauri::AppHandle) -> Option<bool> {
        unsafe {
            let foreground = GetForegroundWindow();

            if foreground.0.is_null() {
                return Some(false);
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
                return Some(false);
            }

            // Palettes and other tool windows are never games.
            let style = GetWindowLongW(foreground, GWL_EXSTYLE) as u32;
            if style & WS_EX_TOOLWINDOW.0 != 0 {
                return Some(false);
            }

            let mut rect = RECT::default();
            if GetWindowRect(foreground, &mut rect).is_err() {
                return Some(false);
            }

            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;

            if width < 640 || height < 360 {
                return Some(false);
            }

            let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };

            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Some(false);
            }

            let screen_width = info.rcMonitor.right - info.rcMonitor.left;
            let screen_height = info.rcMonitor.bottom - info.rcMonitor.top;

            // A maximised desktop window is a few pixels larger than its
            // monitor and does not start at the monitor's origin, so it fails
            // both of these while a fullscreen game passes both.
            let covers = width >= screen_width - 4 && height >= screen_height - 4;
            let at_origin = (rect.left - info.rcMonitor.left).abs() <= 2
                && (rect.top - info.rcMonitor.top).abs() <= 2;

            Some(covers && at_origin)
        }
    }

    pub fn watch(app: tauri::AppHandle) {
        thread::spawn(move || {
            let mut was_fullscreen = false;

            while RUNNING.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(2500));

                let Some(fullscreen) = fullscreen_in_front(&app) else {
                    continue;
                };

                if fullscreen != was_fullscreen {
                    was_fullscreen = fullscreen;
                    let _ = app.emit("game-activity", fullscreen);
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
