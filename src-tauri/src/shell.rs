// Two windows, the way the tools he is used to work: a normal window for
// settings, and a separate strip that lives over the game.
//
// The strip is the part that has to behave. It is created once, hidden, and it
// never takes the mouse, the keyboard or the focus:
//   WS_EX_NOACTIVATE  - clicking it cannot activate it
//   WS_EX_TRANSPARENT - the mouse goes straight through to the game
//   WS_EX_TOOLWINDOW  - no taskbar button, no Alt-Tab entry
// and it is shown with SW_SHOWNOACTIVATE and moved with SWP_NOACTIVATE.
//
// That matters for more than convenience. A window that keeps asking to be
// activated makes Windows play its activation sound, and a window that takes
// focus while a game is running can interrupt the game's audio. Nothing here
// ever calls set_focus, and the settings window is only minimized, never
// focused, while a game is in front.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const OVERLAY: &str = "overlay";

/// The page's "switch to the overlay when a game starts" switch. On by default,
/// because that is the behaviour that makes sense; the switch only exists for
/// the case where he wants the settings window to stay put.
static GAME_SWITCH: AtomicBool = AtomicBool::new(true);
/// Whether the FPS reading is on. The frame-timing session is the heaviest thing
/// this app does, so it runs only when a game is in front and this is true.
static FPS_WANTED: AtomicBool = AtomicBool::new(true);
static GAME_ACTIVE: AtomicBool = AtomicBool::new(false);
static OVERLAY_SHOWN: AtomicBool = AtomicBool::new(false);

pub fn set_game_switch(enabled: bool) {
    GAME_SWITCH.store(enabled, Ordering::Relaxed);
}

pub fn set_fps_wanted(enabled: bool) {
    FPS_WANTED.store(enabled, Ordering::Relaxed);
    sync_fps();
}

/// Starts or stops the frame-timing session to match the current state. Called
/// from the page when the FPS reading is switched, and from the game watcher.
pub fn sync_fps() {
    if GAME_ACTIVE.load(Ordering::Relaxed) && FPS_WANTED.load(Ordering::Relaxed) {
        crate::fps::start();
    } else {
        crate::fps::stop();
    }
}

pub fn build_main(app: &AppHandle, init_script: String) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(
        app,
        MAIN,
        WebviewUrl::App("index.html".into()),
    )
    .title("AMD Liquid HUD")
    .inner_size(480.0, 359.0)
    .min_inner_size(220.0, 160.0)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .resizable(true)
    // No system shadow. With the CSS frame off as well, there is no line or
    // halo around the window at all.
    .shadow(false)
    .center()
    .visible(false)
    .initialization_script(&init_script)
    .build()?;

    window.show()?;
    Ok(window)
}

pub fn build_overlay(app: &AppHandle, init_script: String) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(
        app,
        OVERLAY,
        WebviewUrl::App("index.html".into()),
    )
    .title("AMD Liquid HUD overlay")
    .inner_size(260.0, 420.0)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    .resizable(false)
    .focused(false)
    .visible(false)
    .initialization_script(&init_script)
    .build()?;

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(&window) {
            raw::make_passive(hwnd);
        }
    }

    Ok(window)
}

/// Called by the game watcher whenever the fullscreen window in front changes.
pub fn game_changed(app: &AppHandle, active: bool, exe: Option<String>) {
    GAME_ACTIVE.store(active, Ordering::Relaxed);
    sync_fps();

    if !GAME_SWITCH.load(Ordering::Relaxed) {
        return;
    }

    if active {
        minimize_main(app);
        show_overlay(app);
    } else {
        hide_overlay(app);
        restore_main(app);
    }

    let _ = exe;
}

/// One key, two jobs. With no game in front, a minimized settings window is
/// what he is most likely missing, so the hotkey brings it back. With the
/// settings window in view, it shows and hides the strip.
pub fn hotkey(app: &AppHandle) {
    if !GAME_ACTIVE.load(Ordering::Relaxed) && main_minimized(app) {
        restore_main(app);
        return;
    }

    toggle_overlay(app);
}

fn main_minimized(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window(MAIN) else {
        return false;
    };

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(&window) {
            return raw::is_minimized(hwnd);
        }
    }

    window.is_minimized().unwrap_or(false)
}

pub fn toggle_overlay(app: &AppHandle) {
    if OVERLAY_SHOWN.load(Ordering::Relaxed) {
        hide_overlay(app);
    } else {
        show_overlay(app);
    }
}

pub fn show_overlay(app: &AppHandle) {
    let Some(window) = app.get_webview_window(OVERLAY) else {
        return;
    };
    OVERLAY_SHOWN.store(true, Ordering::Relaxed);

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(&window) {
            raw::show_no_activate(hwnd);
            return;
        }
    }
    let _ = window.show();
}

pub fn hide_overlay(app: &AppHandle) {
    let Some(window) = app.get_webview_window(OVERLAY) else {
        return;
    };
    OVERLAY_SHOWN.store(false, Ordering::Relaxed);

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(&window) {
            raw::hide(hwnd);
            return;
        }
    }
    let _ = window.hide();
}

pub fn overlay_shown() -> bool {
    OVERLAY_SHOWN.load(Ordering::Relaxed)
}

fn minimize_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(&window) {
            raw::minimize(hwnd);
            return;
        }
    }
    let _ = window.minimize();
}

/// Brings the settings window back without giving it the focus: he may have
/// alt-tabbed somewhere else, and stealing the foreground from what he is
/// looking at would be worse than leaving the window minimized.
fn restore_main(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(&window) {
            raw::restore_no_activate(hwnd);

            // SW_SHOWNOACTIVATE does not always lift a minimized window, and a
            // settings window he cannot get back is worse than a window that
            // takes the focus for a moment.
            if raw::is_minimized(hwnd) {
                raw::restore(hwnd);
            }
            return;
        }
    }
    let _ = window.unminimize();
}

/// Sizes and pins the overlay strip against the top of the chosen screen edge.
///
/// The position is always worked out from the monitor, never remembered, so a
/// strip whose height changes because a reading was switched on or off stays
/// anchored at the top instead of growing around a centre point. A monitor that
/// is no longer there falls back to the primary one, which is what keeps a
/// stored side from leaving the strip off screen.
pub fn place_overlay(window: &WebviewWindow, width: f64, height: f64, side: &str) {
    let monitor = match window.current_monitor() {
        Ok(Some(monitor)) => Some(monitor),
        _ => window.primary_monitor().ok().flatten(),
    };

    let Some(monitor) = monitor else {
        return;
    };

    let scale = monitor.scale_factor();
    let screen = monitor.size();
    let origin = monitor.position();
    let margin = (10.0 * scale).round() as i32;
    let w = ((width.max(120.0) * scale).round() as i32).min(screen.width as i32 - margin * 2);
    let max_height = (screen.height as i32 - margin * 2).max(80);
    let h = ((height.max(80.0) * scale).round() as i32).min(max_height);
    let x = if side == "left" {
        origin.x + margin
    } else {
        origin.x + screen.width as i32 - w - margin
    };
    // Top of the chosen side, both sides.
    let y = origin.y + margin;

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(window) {
            raw::place(hwnd, x, y, w, h);
            return;
        }
    }

    let _ = window.set_size(tauri::LogicalSize::new(width, height));
    let _ = window.set_position(tauri::LogicalPosition::new(
        x as f64 / scale,
        y as f64 / scale,
    ));
}

#[cfg(target_os = "windows")]
mod raw {
    use tauri::WebviewWindow;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_MINIMIZE,
        SW_SHOWNOACTIVATE, SW_RESTORE, IsIconic, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    pub fn hwnd_of(window: &WebviewWindow) -> Option<HWND> {
        let raw = window.hwnd().ok()?.0;
        Some(HWND(raw as *mut core::ffi::c_void))
    }

    /// Marks the strip as a passive overlay: it cannot be activated, the mouse
    /// passes through it, and it stays out of the taskbar and Alt-Tab.
    pub fn make_passive(hwnd: HWND) {
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let extra = (WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0) as i32;
            SetWindowLongW(hwnd, GWL_EXSTYLE, style | extra);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn show_no_activate(hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn hide(hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }

    pub fn minimize(hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
    }

    pub fn restore_no_activate(hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }

    pub fn restore(hwnd: HWND) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
    }

    pub fn is_minimized(hwnd: HWND) -> bool {
        unsafe { IsIconic(hwnd).as_bool() }
    }

    pub fn place(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}
