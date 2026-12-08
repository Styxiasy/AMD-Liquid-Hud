// Detects whether a fullscreen game has the foreground, so the interface can
// move into its overlay strip on its own and back out when the game closes.
//
// This reads three things about the window that has focus: its size, its
// position, and whether it is a tool window. It does not touch the game, does
// not read its memory, does not hook it and does not name it. Borderless and
// exclusive fullscreen look the same from here: a visible window that starts at
// the monitor's origin and covers the whole monitor. Which of the two it is
// shows up in the display mode instead: a game that switches resolution or
// refresh for itself has taken the display, and nothing of ours can be drawn
// over that.

#[cfg(target_os = "windows")]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use serde::Serialize;
    use std::sync::Mutex;
    use tauri::{Emitter, Manager};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, DEVMODEW, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, ENUM_CURRENT_SETTINGS,
    };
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
        /// The game has the display to itself, so no window of ours can be
        /// drawn over it. The strip stays hidden and the settings window says
        /// what to do about it.
        exclusive: bool,
        /// The game window itself, so the strip can be tied to it. Not sent to
        /// the page: it is a handle, and only Rust uses it.
        #[serde(skip)]
        hwnd: isize,
    }

    /// The display mode the desktop was in the last time no game had the front.
    /// A game that changes it has taken the display for itself.
    static DESKTOP_MODE: Mutex<Option<(u32, u32, u32)>> = Mutex::new(None);

    /// Width, height and refresh rate of the display right now, in physical
    /// pixels. None when Windows will not say.
    fn display_mode() -> Option<(u32, u32, u32)> {
        unsafe {
            let mut mode = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };

            if !EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
                return None;
            }

            Some((mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency))
        }
    }

    /// Whether the display has moved off the mode the desktop was using. A
    /// borderless game keeps the desktop mode; a game that switches resolution
    /// or refresh for itself is drawing fullscreen exclusively, where Windows
    /// has no way to put another window on top.
    fn is_exclusive(now: Option<(u32, u32, u32)>, desktop: Option<(u32, u32, u32)>) -> bool {
        match (now, desktop) {
            (Some(now), Some(desktop)) => now != desktop,
            _ => false,
        }
    }

    fn remember_desktop_mode() {
        if let Some(mode) = display_mode() {
            if let Ok(mut slot) = DESKTOP_MODE.lock() {
                *slot = Some(mode);
            }
        }
    }

    fn exclusive_now() -> bool {
        let desktop = DESKTOP_MODE.lock().map(|slot| *slot).unwrap_or(None);
        is_exclusive(display_mode(), desktop)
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
                return Some(Activity { active: false, exe: None, hwnd: 0, exclusive: false });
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
                return Some(Activity { active: false, exe: None, hwnd: 0, exclusive: false });
            }

            // Palettes and other tool windows are never games.
            let style = GetWindowLongW(foreground, GWL_EXSTYLE) as u32;
            if style & WS_EX_TOOLWINDOW.0 != 0 {
                return Some(Activity { active: false, exe: None, hwnd: 0, exclusive: false });
            }

            let mut rect = RECT::default();
            if GetWindowRect(foreground, &mut rect).is_err() {
                return Some(Activity { active: false, exe: None, hwnd: 0, exclusive: false });
            }

            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;

            if width < 640 || height < 360 {
                return Some(Activity { active: false, exe: None, hwnd: 0, exclusive: false });
            }

            let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };

            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Some(Activity { active: false, exe: None, hwnd: 0, exclusive: false });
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
                exclusive: false,
                hwnd: if active { foreground.0 as isize } else { 0 },
            })
        }
    }

    fn still_visible(hwnd: isize) -> bool {
        let handle = windows::Win32::Foundation::HWND(hwnd as *mut core::ffi::c_void);
        unsafe { IsWindowVisible(handle).as_bool() }
    }

    pub fn watch(app: tauri::AppHandle) {
        thread::spawn(move || {
            let mut was = Activity { active: false, exe: None, hwnd: 0, exclusive: false };
            remember_desktop_mode();

            while RUNNING.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(1000));

                let mut now = match fullscreen_in_front(&app) {
                    Some(now) => now,
                    // The HUD has the focus, but the game it was tracking has
                    // gone: report that instead of keeping the old answer.
                    None if was.active && !still_visible(was.hwnd) => {
                        Activity { active: false, exe: None, hwnd: 0, exclusive: false }
                    }
                    None => continue,
                };

                if now.active {
                    now.exclusive = exclusive_now();
                } else {
                    // No game in front: this is the mode the desktop itself is
                    // using, and the one a game has to leave alone to keep our
                    // strip visible.
                    remember_desktop_mode();
                }

                if now != was {
                    was = now.clone();
                    // The windows move before the page hears about it: a game
                    // starting must not wait for a repaint.
                    crate::shell::set_game_window(was.hwnd);
                    crate::shell::game_changed(&app, was.active, was.exclusive, was.exe.clone());
                    let _ = app.emit("game-activity", was.clone());
                }
            }
        });
    }

    pub fn stop() {
        RUNNING.store(false, Ordering::Relaxed);
    }

    #[cfg(test)]
    mod tests {
        use super::is_exclusive;

        const DESKTOP: (u32, u32, u32) = (2560, 1440, 144);

        #[test]
        fn the_desktop_mode_is_not_exclusive() {
            assert!(!is_exclusive(Some(DESKTOP), Some(DESKTOP)));
        }

        #[test]
        fn a_different_resolution_is_exclusive() {
            assert!(is_exclusive(Some((1920, 1080, 144)), Some(DESKTOP)));
        }

        #[test]
        fn a_different_refresh_rate_is_exclusive() {
            assert!(is_exclusive(Some((2560, 1440, 60)), Some(DESKTOP)));
        }

        #[test]
        fn an_unknown_mode_is_never_called_exclusive() {
            assert!(!is_exclusive(None, Some(DESKTOP)));
            assert!(!is_exclusive(Some(DESKTOP), None));
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn watch(_app: tauri::AppHandle) {}
    pub fn stop() {}
}

pub use imp::{stop, watch};
