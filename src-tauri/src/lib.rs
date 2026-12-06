// AMD Liquid HUD - Tauri 2 desktop shell.
//
// The front end is the HTML file the user sent, byte-identical, served from
// ../web. This crate only supplies what the page already expects from a Tauri
// host: window controls, click-through, and real user-mode hardware readings.
// Nothing in the page's markup, styling or script is changed.

mod adlx;
mod autostart;
mod cputemp;
mod fps;
mod game;
mod hardware;

use tauri::{WebviewUrl, WebviewWindowBuilder};

/// Runs before the page's own scripts. It does two things the page expects from
/// its Tauri host: it supplies the bundled fonts (the page's own @import points
/// at Google Fonts, which would otherwise fail offline), and it asks Rust to
/// size the window to the panel the interface is currently showing. Neither
/// changes the page's markup, styles or logic.
const INIT_SCRIPT: &str = r#"
(function () {
  function injectFonts() {
    if (document.getElementById('hud-local-fonts')) return;
    fetch('fonts.css')
      .then(function (response) { return response.text(); })
      .then(function (css) {
        var style = document.createElement('style');
        style.id = 'hud-local-fonts';
        style.textContent = css;
        document.head.appendChild(style);
      })
      .catch(function () { /* the page falls back to system fonts */ });
  }

  function fit() {
    try {
      if (!window.__TAURI__ || !window.__TAURI__.core) return false;
      var panel = document.querySelector('#overlay');
      if (!panel) return false;
      var box = panel.getBoundingClientRect();
      if (!box.width || !box.height) return false;
      var side = 'right';
      try {
        var saved = JSON.parse(localStorage.getItem('amd-liquid-hud-settings') || '{}');
        if (saved && saved.overlaySide) side = saved.overlaySide;
      } catch (error) { /* the page's own default stands */ }
      window.__TAURI__.core
        .invoke('fit_window', {
          width: Math.ceil(box.width),
          height: Math.ceil(box.height),
          layout: (document.body && document.body.dataset.layout) || 'corner',
          side: side,
          pin: false
        })
        .catch(function () {});
      return true;
    } catch (error) {
      return false;
    }
  }

  function boot() {
    injectFonts();

    var attempts = 0;
    (function tryFit() {
      if (fit()) return;
      if (++attempts > 40) return;
      setTimeout(tryFit, 100);
    })();

    var pending = null;
    function schedule() {
      if (pending) clearTimeout(pending);
      pending = setTimeout(fit, 150);
    }

    try {
      var observer = new MutationObserver(schedule);
      if (document.body) {
        observer.observe(document.body, {
          attributes: true,
          attributeFilter: ['data-layout', 'data-theme', 'style']
        });
      }
      observer.observe(document.documentElement, {
        attributes: true,
        attributeFilter: ['data-layout', 'style']
      });
    } catch (error) {
      /* sizing is a nicety, never a requirement */
    }
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', boot);
  } else {
    boot();
  }
})();
"#;

/* ----------------------------- commands ----------------------------- */

#[tauri::command]
fn get_hardware_stats() -> Result<hardware::HardwareStats, String> {
    if !hardware::is_supported() {
        return Err("User-mode hardware readings are available on Windows only".to_string());
    }
    Ok(hardware::snapshot())
}

// Each of these returns a value, not `()`. The page treats a null reply as
// "command is not registered" and either shows that toast or reverts the
// toggle, and an Ok(()) command serialises to null. `true` means "done".

#[tauri::command]
fn close_overlay(window: tauri::WebviewWindow) -> Result<bool, String> {
    window.close().map_err(|error| error.to_string())?;
    Ok(true)
}

#[tauri::command]
fn minimize_overlay(window: tauri::WebviewWindow) -> Result<bool, String> {
    window.minimize().map_err(|error| error.to_string())?;
    Ok(true)
}

#[tauri::command]
fn set_always_on_top(window: tauri::WebviewWindow, enabled: bool) -> Result<bool, String> {
    window
        .set_always_on_top(enabled)
        .map_err(|error| error.to_string())?;
    Ok(true)
}

#[tauri::command]
fn set_click_through(window: tauri::WebviewWindow, enabled: bool) -> Result<bool, String> {
    window
        .set_ignore_cursor_events(enabled)
        .map_err(|error| error.to_string())?;
    hotkey::set_click_through(enabled);
    Ok(true)
}

/// Sizes the window to the panel the interface is showing, and in the game
/// overlay layout pins it against the chosen screen edge. The interface hides
/// its DEMO/USER-MODE badge below a 470 px viewport, so the window never goes
/// narrower than 480 except in the vertical and overlay layouts, which hide
/// those elements by design.
#[tauri::command]
fn fit_window(
    window: tauri::WebviewWindow,
    width: f64,
    height: f64,
    layout: String,
    side: Option<String>,
    pin: Option<bool>,
) {
    let overlay = layout == "overlay" || layout == "mini";
    let top = layout == "mini";
    let minimum = if layout == "vertical" || layout == "overlay" {
        200.0
    } else if top {
        100.0
    } else {
        480.0
    };
    // The strip sits on top of a game, so it keeps no transparent margin
    // around itself: a transparent pixel still takes the mouse.
    let padding = if overlay { 2.0 } else { 12.0 };
    let target_width = (width.max(minimum) + padding).clamp(100.0, 1400.0);
    let target_height = (height + padding).clamp(120.0, 1400.0);
    let _ = window.set_size(tauri::LogicalSize::new(target_width, target_height));

    if overlay && pin.unwrap_or(true) {
        let side = side.unwrap_or_else(|| "right".to_string());
        pin_to_edge(&window, target_width, target_height, &side, top);
    }
}

/// Puts the overlay strip against a screen edge, vertically centred. It uses
/// the monitor the window is already on, so a second screen works too.
fn pin_to_edge(window: &tauri::WebviewWindow, width: f64, height: f64, side: &str, top: bool) {
    let monitor = match window.current_monitor() {
        Ok(Some(monitor)) => monitor,
        _ => return,
    };

    let scale = monitor.scale_factor();
    let screen = monitor.size().to_logical::<f64>(scale);
    let origin = monitor.position().to_logical::<f64>(scale);
    let margin = 10.0;

    let x = if side == "left" {
        origin.x + margin
    } else {
        origin.x + screen.width - width - margin
    };
    let y = if top {
        origin.y + margin
    } else {
        origin.y + ((screen.height - height) / 2.0).max(0.0)
    };

    let _ = window.set_position(tauri::LogicalPosition::new(x, y));
}

/* ------------------- click-through escape hatch ------------------- */

#[cfg(target_os = "windows")]
mod hotkey {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use tauri::Manager;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};

    static CLICK_THROUGH: AtomicBool = AtomicBool::new(false);

    pub fn set_click_through(enabled: bool) {
        CLICK_THROUGH.store(enabled, Ordering::Relaxed);
    }

    /// While the window ignores the mouse, Ctrl+Alt+H gives input back. Without
    /// this the user could only recover the window from the taskbar.
    pub fn watch(app: tauri::AppHandle) {
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(120));
            if !CLICK_THROUGH.load(Ordering::Relaxed) {
                continue;
            }
            let pressed = unsafe {
                GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
                    && GetAsyncKeyState(VK_MENU.0 as i32) < 0
                    && GetAsyncKeyState('H' as i32) < 0
            };
            if pressed {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_ignore_cursor_events(false);
                }
                CLICK_THROUGH.store(false, Ordering::Relaxed);
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod hotkey {
    pub fn set_click_through(_enabled: bool) {}
    pub fn watch(_app: tauri::AppHandle) {}
}

/* ------------------------------ app ------------------------------ */

pub fn run() {
    // --install-autostart and friends do their work and exit without a window.
    if autostart::handle_command_line() {
        return;
    }
    // A logon start must not stack on top of a copy the user opened by hand.
    if !autostart::acquire_single_instance() {
        return;
    }
    autostart::offer_once(std::env::args().any(|value| value == "--autostart"));

    hardware::start();
    fps::start();
    adlx::start();
    cputemp::start();

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_hardware_stats,
            close_overlay,
            minimize_overlay,
            set_always_on_top,
            set_click_through,
            fit_window
        ])
        .setup(|app| {
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("AMD Liquid HUD")
                .inner_size(480.0, 359.0)
                .min_inner_size(220.0, 160.0)
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .resizable(true)
                // No system shadow. With the CSS frame off as well, there is
                // no line or halo around the window at all.
                .shadow(false)
                .center()
                .visible(false)
                .initialization_script(INIT_SCRIPT)
                .build()?;

            window.show()?;
            hotkey::watch(app.handle().clone());
            game::watch(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build AMD Liquid HUD");

    // Closing the window ends the app; the ETW session has to go with it or it
    // is left behind for the next launch to clean up.
    app.run(|_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            fps::stop();
            adlx::stop();
            game::stop();
            cputemp::stop();
        }
    });
}
