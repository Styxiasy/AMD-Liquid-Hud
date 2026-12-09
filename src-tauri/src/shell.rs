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

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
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
/// Whether the strip ignores the mouse. It starts on, which is how the strip is
/// meant to behave over a game, and the switch in the settings window is the
/// only thing that changes it. The settings window itself is never
/// click-through: a window the user cannot click is a window he cannot use to
/// undo this.
static CLICK_THROUGH: AtomicBool = AtomicBool::new(true);

/// Whether the game in front has taken the display for itself. Nothing of ours
/// can be drawn over that, so the strip stays hidden instead of being shown
/// where he cannot see it.
static EXCLUSIVE: AtomicBool = AtomicBool::new(false);
/// The game window the strip belongs to, as a raw HWND, or 0 when no game has
/// the foreground. The strip is only ever shown over that window.
static GAME_WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Whether the strip should be on screen at all: a game took the foreground
/// and the hotkey has not hidden it since.
static WANTED: AtomicBool = AtomicBool::new(false);
/// The game window's client area on screen, in physical pixels. The strip is
/// laid out inside it, so it stays on the game when the game moves.
static ANCHOR: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);
/// The last size and edge the page asked for, kept so the strip can be put back
/// on the game window when it moves without waiting for a repaint.
static GEOMETRY: Mutex<Option<(f64, f64, String)>> = Mutex::new(None);
/// Where the strip was last put. The foreground watcher runs four times a
/// second, and a window that is already in the right place should not be moved
/// again for nothing.
static PLACED: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);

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

/// The settings window is the app he can go back to: a taskbar button, its own
/// place in Alt-Tab, and no always-on-top. It draws its own title bar, so the
/// window is created without a caption and the page supplies the three buttons,
/// the drag area and the resize edges. Windows still owns the behaviour around
/// the frame: the taskbar entry, Alt-Tab, Aero snap by dragging to a screen
/// edge, and the minimise and maximise animations.
pub fn build_main(app: &AppHandle, init_script: String) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(
        app,
        MAIN,
        WebviewUrl::App("index.html".into()),
    )
    .title("AMD Liquid HUD")
    .inner_size(480.0, 359.0)
    .decorations(false)
    .transparent(false)
    .always_on_top(false)
    .resizable(false)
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
        // WS_EX_TRANSPARENT alone does not pass the mouse to another program's
        // window; this also sets WS_EX_LAYERED and lets Tauri remember both.
        // A strip the user has asked to be clickable is built clickable.
        let click_through = CLICK_THROUGH.load(Ordering::Relaxed);
        let _ = window.set_ignore_cursor_events(click_through);
        if click_through {
            if let Some(hwnd) = raw::hwnd_of(&window) {
                raw::make_passive(hwnd);
            }
        }
    }

    Ok(window)
}

/// Called by the game watcher when the fullscreen window in front changes.
/// It moves the settings window out of the way and records the game window the
/// strip belongs to; the foreground watcher decides whether the strip is on
/// screen, so a window that is not the game never has a strip over it.
pub fn game_changed(app: &AppHandle, active: bool, exclusive: bool, exe: Option<String>) {
    let was_active = GAME_ACTIVE.swap(active, Ordering::Relaxed);
    EXCLUSIVE.store(exclusive, Ordering::Relaxed);
    sync_fps();

    if GAME_SWITCH.load(Ordering::Relaxed) {
        if active {
            // Only a game arriving shows the strip. A display-mode change in
            // the same game must not undo a hide made with the hotkey.
            if !was_active {
                WANTED.store(true, Ordering::Relaxed);
                minimize_main(app);
            }
        } else {
            WANTED.store(false, Ordering::Relaxed);
            restore_main(app);
        }
    } else if !active {
        WANTED.store(false, Ordering::Relaxed);
    }

    sync_overlay(app);
    let _ = exe;
}

/// Records the game window the strip is attached to. Zero means no game.
pub fn set_game_window(hwnd: isize) {
    GAME_WINDOW.store(hwnd, Ordering::Relaxed);
}

/// Shows the strip only while its game window has the foreground, and lays it
/// out inside that window so it follows the game instead of the desktop.
/// Called every 250 ms, and whenever the game or the hotkey changes the wish.
#[cfg(target_os = "windows")]
pub fn sync_overlay(app: &AppHandle) {
    let wanted = WANTED.load(Ordering::Relaxed);
    let hwnd = GAME_WINDOW.load(Ordering::Relaxed);

    let anchor = if hwnd != 0 && raw::owns_foreground(hwnd) {
        raw::client_area(hwnd)
    } else {
        None
    };

    if let Ok(mut slot) = ANCHOR.lock() {
        *slot = anchor;
    }

    if wanted && anchor.is_some() && !EXCLUSIVE.load(Ordering::Relaxed) {
        // Size and position first, then show: a strip that is shown before it
        // is placed is visible for a frame wherever Windows last left it.
        replace_overlay(app);
        if !OVERLAY_SHOWN.load(Ordering::Relaxed) {
            show_overlay(app);
        }
    } else if OVERLAY_SHOWN.load(Ordering::Relaxed) {
        hide_overlay(app);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn sync_overlay(_app: &AppHandle) {}

/// Watches which window has the foreground, so the strip can follow its game
/// and get out of the way of everything else. Cheap: one query every 250 ms.
pub fn watch_foreground(app: AppHandle) {
    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            sync_overlay(&app);
        });
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
    }
}

/// One key, two jobs. With no game in front, a minimized settings window is
/// what he is most likely missing, so the hotkey brings it back. Inside a game
/// it shows and hides the strip.
pub fn hotkey(app: &AppHandle) {
    if !GAME_ACTIVE.load(Ordering::Relaxed) && main_minimized(app) {
        restore_main(app);
        return;
    }

    WANTED.store(!WANTED.load(Ordering::Relaxed), Ordering::Relaxed);
    sync_overlay(app);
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

/// Click-through belongs to the strip and to nothing else. The switch lives in
/// the settings window, which has to stay clickable whatever the switch says,
/// so this takes no window of its own: it can only ever reach the overlay.
pub fn set_click_through(app: &AppHandle, enabled: bool) {
    CLICK_THROUGH.store(enabled, Ordering::Relaxed);

    let Some(overlay) = app.get_webview_window(OVERLAY) else {
        // No strip on screen yet; the flag is applied when it is built.
        return;
    };

    let _ = overlay.set_ignore_cursor_events(enabled);

    #[cfg(target_os = "windows")]
    {
        if enabled {
            if let Some(hwnd) = raw::hwnd_of(&overlay) {
                raw::make_passive(hwnd);
            }
        }
    }
}

pub fn click_through() -> bool {
    CLICK_THROUGH.load(Ordering::Relaxed)
}

/// Sizes and pins the overlay strip against the top of the chosen edge.
///
/// The area it is laid out in is the game window's client area while a game is
/// in front, and the monitor otherwise. Working from the window means the strip
/// stays on the game when the game moves, and a strip that is taller than the
/// window is cut down to fit instead of running off it. The position is always
/// worked out fresh, never remembered, so a strip whose height changes because
/// a reading was switched on or off stays anchored at the top instead of
/// growing around a centre point.
///
/// The size and the position go to Windows in one call, and the position is
/// worked out from the size that is being applied. Sizing first and moving
/// afterwards leaves a right-anchored strip where its left edge used to be,
/// which reads as "it will only sit on the left".
pub fn place_overlay(window: &WebviewWindow, width: f64, height: f64, side: &str) {
    // The strip is the only window that remembers a geometry: a settings window
    // showing the mini or strip layout places itself through here too, and it
    // must not overwrite where the strip goes.
    let strip = window.label() == OVERLAY;

    if strip {
        if let Ok(mut slot) = GEOMETRY.lock() {
            *slot = Some((width, height, side.to_string()));
        }
    }

    let anchor = ANCHOR.lock().ok().and_then(|slot| *slot);

    let (origin_x, origin_y, screen_w, screen_h, scale) = match anchor {
        Some((x, y, w, h)) => {
            let scale = window.scale_factor().unwrap_or(1.0);
            (x, y, w.max(1), h.max(1), scale)
        }
        None => {
            let monitor = match window.current_monitor() {
                Ok(Some(monitor)) => Some(monitor),
                _ => window.primary_monitor().ok().flatten(),
            };

            let Some(monitor) = monitor else {
                return;
            };

            let size = monitor.size();
            let origin = monitor.position();
            (
                origin.x,
                origin.y,
                size.width as i32,
                size.height as i32,
                monitor.scale_factor(),
            )
        }
    };

    let margin = (10.0 * scale).round() as i32;
    let w = ((width.max(120.0) * scale).round() as i32).min((screen_w - margin * 2).max(120));
    let h = ((height.max(80.0) * scale).round() as i32).min((screen_h - margin * 2).max(80));
    let (x, y) = strip_position(
        (origin_x, origin_y, screen_w, screen_h),
        w,
        h,
        side,
        margin,
    );

    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = raw::hwnd_of(window) {
            if strip {
                if let Ok(mut slot) = PLACED.lock() {
                    if *slot == Some((x, y, w, h)) {
                        return;
                    }
                    *slot = Some((x, y, w, h));
                }
            }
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

/// Where the strip goes inside the area it belongs to: the top of the chosen
/// edge, and always inside that area even when the strip is bigger than it.
fn strip_position(
    area: (i32, i32, i32, i32),
    width: i32,
    height: i32,
    side: &str,
    margin: i32,
) -> (i32, i32) {
    let (area_x, area_y, area_w, area_h) = area;
    let x = if side.ends_with("left") {
        area_x + margin
    } else {
        area_x + area_w - width - margin
    };
    let y = if side.starts_with("bottom") {
        area_y + area_h - height - margin
    } else {
        area_y + margin
    };

    let max_x = (area_x + area_w - width - margin).max(area_x);
    let max_y = (area_y + area_h - height - margin).max(area_y);

    (x.clamp(area_x, max_x), y.clamp(area_y, max_y))
}

/// Puts the strip back where it belongs without the page having to ask again.
fn replace_overlay(app: &AppHandle) {
    let Some(window) = app.get_webview_window(OVERLAY) else {
        return;
    };

    let geometry = GEOMETRY.lock().ok().and_then(|slot| slot.clone());
    if let Some((width, height, side)) = geometry {
        place_overlay(&window, width, height, &side);
    }
}

#[cfg(target_os = "windows")]
mod raw {
    use tauri::WebviewWindow;
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetForegroundWindow, GetWindowLongW, IsWindowVisible, SetWindowLongW,
        SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_MINIMIZE, SW_SHOWNOACTIVATE, SW_RESTORE, IsIconic,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    /// Whether the window with this handle is the one the user is looking at.
    /// The strip is only shown while that is true, which is what keeps it off
    /// every other window on the desktop.
    pub fn owns_foreground(hwnd: isize) -> bool {
        unsafe {
            let foreground = GetForegroundWindow();
            !foreground.0.is_null() && foreground.0 as isize == hwnd
        }
    }

    /// The window's client area in screen pixels: where the game's picture is,
    /// without its frame or title bar.
    pub fn client_area(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let handle = HWND(hwnd as *mut core::ffi::c_void);
            if !IsWindowVisible(handle).as_bool() {
                return None;
            }

            let mut rect = RECT::default();
            if GetClientRect(handle, &mut rect).is_err() {
                return None;
            }

            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width < 2 || height < 2 {
                return None;
            }

            let mut corner = POINT {
                x: rect.left,
                y: rect.top,
            };
            if !ClientToScreen(handle, &mut corner).as_bool() {
                return None;
            }

            Some((corner.x, corner.y, width, height))
        }
    }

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

#[cfg(test)]
mod tests {
    use super::strip_position;

    /// A 1080p monitor at the origin.
    const SCREEN: (i32, i32, i32, i32) = (0, 0, 1920, 1080);

    #[test]
    fn the_right_edge_sits_ten_pixels_from_the_right_and_the_top() {
        assert_eq!(strip_position(SCREEN, 260, 420, "right", 10), (1650, 10));
    }

    #[test]
    fn the_left_edge_sits_ten_pixels_from_the_left_and_the_top() {
        assert_eq!(strip_position(SCREEN, 260, 420, "left", 10), (10, 10));
    }

    #[test]
    fn the_bottom_corners_sit_ten_pixels_above_the_bottom() {
        assert_eq!(strip_position(SCREEN, 260, 420, "bottom-left", 10), (10, 650));
        assert_eq!(strip_position(SCREEN, 260, 420, "bottom-right", 10), (1650, 650));
    }

    #[test]
    fn a_second_monitor_offsets_the_strip_with_its_own_origin() {
        let second = (1920, 0, 1920, 1080);
        assert_eq!(strip_position(second, 260, 420, "right", 10), (3570, 10));
        assert_eq!(strip_position(second, 260, 420, "left", 10), (1930, 10));
    }

    #[test]
    fn a_window_shorter_than_the_strip_keeps_it_inside_the_window() {
        let short = (0, 0, 1920, 300);
        assert_eq!(strip_position(short, 260, 420, "right", 10).1, 0);
        assert_eq!(strip_position(short, 260, 420, "left", 10).1, 0);
    }

    #[test]
    fn a_window_narrower_than_the_strip_keeps_it_inside_the_window() {
        let narrow = (0, 0, 200, 800);
        assert_eq!(strip_position(narrow, 260, 420, "right", 10).0, 0);
    }
}
