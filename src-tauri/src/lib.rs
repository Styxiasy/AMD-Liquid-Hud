// AMD Liquid HUD - Tauri 2 desktop shell.
//
// The front end is ../web/index.html, grown from the page the user sent. This
// crate supplies what the page expects from a Tauri host: window controls,
// click-through, the global overlay hotkey, the CSV log, the logon task, and
// real user-mode hardware readings.

mod adlx;
mod autostart;
mod cputemp;
mod csvlog;
mod fps;
mod game;
mod hardware;
mod oldinstall;
mod shell;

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
      // Only the settings window asks to be sized to its panel. The overlay
      // window is sized by the page's own fit_overlay call.
      if (window.__HUD_ROLE !== 'settings') return false;
      // A maximised window is the screen: sizing it back to the panel would
      // shrink it the moment the page touched the DOM.
      if (document.body && document.body.dataset.maximized === 'true') return true;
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

/// `async` on purpose: Tauri runs a plain command on the thread that draws the
/// window, and this one reads the performance counters and appends a log row.
/// While a game is running that work landed between two frames of the overlay.
#[tauri::command]
async fn get_hardware_stats(window: tauri::WebviewWindow) -> Result<hardware::HardwareStats, String> {
    if !hardware::is_supported() {
        return Err("User-mode hardware readings are available on Windows only".to_string());
    }
    let stats = hardware::snapshot();
    csvlog::record(&stats, window.label() == shell::MAIN);
    Ok(stats)
}

/// Turns the CSV log on or off. Returns the file path while it is on, or an
/// empty string when it is off, so the page always gets a non-null answer.
#[tauri::command]
fn set_csv_log(enabled: bool) -> Result<String, String> {
    csvlog::set(enabled).map(|path| path.unwrap_or_default())
}

#[tauri::command]
fn csv_log_path() -> String {
    csvlog::path().unwrap_or_default()
}

/// Whether the logon task exists. `async` for the same reason: it runs
/// schtasks, which is a process launch, and that is not work for the thread
/// that draws the overlay.
#[tauri::command]
async fn autostart_status() -> bool {
    autostart::is_registered()
}

/// Creates or removes the logon task. The task needs administrator rights, so
/// when this copy is not elevated Windows shows its own approval prompt for an
/// elevated copy that does the work. The page asks again for the status after.
#[tauri::command]
async fn set_autostart(enabled: bool) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        if !enabled && !autostart::is_registered() {
            return Ok("done".to_string());
        }
        if enabled {
            // Checked before anything else so a copy that must not have a task
            // is refused here rather than after a Windows approval prompt.
            autostart::installed_copy()?;
        }
        let direct = if enabled { autostart::register() } else { autostart::remove() };
        if direct.is_ok() {
            return Ok("done".to_string());
        }
        let flag = if enabled { "--register-autostart" } else { "--remove-autostart" };
        if autostart::relaunch_elevated(flag) {
            Ok("asked".to_string())
        } else {
            Err("Windows did not open its approval prompt.".to_string())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = enabled;
        Err("Start with Windows is a Windows feature.".to_string())
    }
}

/// Chooses the global key that toggles the overlay strip. A bare key must be a
/// function key, so a letter or digit can never fire while typing or gaming.
#[tauri::command]
fn set_hotkey(vk: u32, ctrl: bool, alt: bool, shift: bool) -> Result<bool, String> {
    let is_function_key = (0x70..=0x87).contains(&vk);
    let is_modifier = matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
    if !(0x08..=0xFE).contains(&vk) || is_modifier {
        return Err("That key cannot be used.".to_string());
    }
    if !(ctrl || alt || shift) && !is_function_key {
        return Err("Use a function key, or hold Ctrl, Alt or Shift with the key.".to_string());
    }
    let mods = (ctrl as u32) | ((alt as u32) << 1) | ((shift as u32) << 2);
    hotkey::set_toggle(vk, mods);
    Ok(true)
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

/// The overlay page reports the size of the strip, and the window is moved to
/// the chosen screen edge at that size without ever being activated.
#[tauri::command]
fn fit_overlay(window: tauri::WebviewWindow, width: f64, height: f64, side: Option<String>) {
    shell::place_overlay(&window, width, height, &side.unwrap_or_else(|| "right".to_string()));
}

/// Hands the overlay window the look the settings window is currently showing,
/// so a per-game profile can be applied without touching the stored settings.
#[tauri::command]
fn sync_settings(app: tauri::AppHandle, json: String) {
    use tauri::Emitter;
    let _ = app.emit_to(shell::OVERLAY, "settings-changed", json);
}

/// Whether a game in front should move the windows out of the way. On by
/// default; the page's switch only exists to turn it off.
#[tauri::command]
fn set_game_switch(enabled: bool) {
    shell::set_game_switch(enabled);
}

/// The frame-timing session costs the most of anything in this app, so it runs
/// only while a game is in front and the FPS reading is switched on.
#[tauri::command]
fn set_fps_wanted(enabled: bool) {
    shell::set_fps_wanted(enabled);
}

#[tauri::command]
fn overlay_visible() -> bool {
    shell::overlay_shown()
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
    // The strip is 186 px wide at 100% and shrinks with the size control, so
    // the overlay window follows it down to the narrowest the page can draw
    // (150 px) instead of leaving a transparent band beside a smaller panel.
    let minimum = if layout == "overlay" {
        150.0
    } else if layout == "vertical" {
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

    let x = if side.ends_with("left") {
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
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::thread;
    use std::time::Duration;
    use tauri::Manager;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};

    static CLICK_THROUGH: AtomicBool = AtomicBool::new(false);
    static TOGGLE_VK: AtomicU32 = AtomicU32::new(0x78); // F9
    static TOGGLE_MODS: AtomicU32 = AtomicU32::new(0);

    pub fn set_toggle(vk: u32, mods: u32) {
        TOGGLE_VK.store(vk, Ordering::Relaxed);
        TOGGLE_MODS.store(mods, Ordering::Relaxed);
    }

    /// Polls the chosen toggle key and tells the page when it is pressed. The key
    /// is only watched, never swallowed, so a game still receives it. The page's
    /// own key handler cannot do this: a game in front has the keyboard focus.
    pub fn watch_toggle(app: tauri::AppHandle) {
        use tauri::Emitter;
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;
        thread::spawn(move || {
            let mut was_down = false;
            loop {
                thread::sleep(Duration::from_millis(40));
                let vk = TOGGLE_VK.load(Ordering::Relaxed) as i32;
                let mods = TOGGLE_MODS.load(Ordering::Relaxed);
                let down = |key: i32| unsafe { GetAsyncKeyState(key) < 0 };
                // A bare key must still work while sprinting or crouching, so
                // Ctrl and Shift only matter when the hotkey uses modifiers.
                let bare = mods == 0;
                let down_now = down(vk)
                    && (bare || down(VK_CONTROL.0 as i32) == (mods & 1 != 0))
                    && down(VK_MENU.0 as i32) == (mods & 2 != 0)
                    && (bare || down(VK_SHIFT.0 as i32) == (mods & 4 != 0));
                if down_now && !was_down {
                    // The hotkey shows and hides the in-game strip. Doing it
                    // here, in Rust, means it works whatever has the focus.
                    crate::shell::hotkey(&app);
                    let _ = app.emit("hotkey-toggle", true);
                }
                was_down = down_now;
            }
        });
    }

    pub fn set_click_through(enabled: bool) {
        CLICK_THROUGH.store(enabled, Ordering::Relaxed);
    }

    /// While the window ignores the mouse, Ctrl+Alt+H gives input back. Without
    /// this the user could only recover the window from the taskbar.
    pub fn watch(app: tauri::AppHandle) {
        use tauri::Emitter;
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
                let _ = app.emit("click-through-off", true);
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod hotkey {
    pub fn set_toggle(_vk: u32, _mods: u32) {}
    pub fn watch_toggle(_app: tauri::AppHandle) {}
    pub fn set_click_through(_enabled: bool) {}
    pub fn watch(_app: tauri::AppHandle) {}
}

/* ------------------------------ app ------------------------------ */

pub fn run() {
    // The installer's folder removal. Handled before anything else so that no
    // window, no hardware thread and no single-instance lock is involved.
    {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        if oldinstall::requested(&arguments) {
            std::process::exit(oldinstall::run(&arguments));
        }
    }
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
    adlx::start();
    cputemp::start();

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_hardware_stats,
            close_overlay,
            minimize_overlay,
            set_always_on_top,
            set_click_through,
            fit_window,
            set_csv_log,
            csv_log_path,
            autostart_status,
            set_autostart,
            set_hotkey,
            fit_overlay,
            sync_settings,
            set_game_switch,
            set_fps_wanted,
            overlay_visible
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let main_script = format!("window.__HUD_ROLE='settings';{INIT_SCRIPT}");
            let overlay_script = format!("window.__HUD_ROLE='overlay';{INIT_SCRIPT}");

            shell::build_main(&handle, main_script)?;

            // A strip that cannot be created must not take the whole app with
            // it: everything else still works without it.
            if let Err(error) = shell::build_overlay(&handle, overlay_script) {
                eprintln!("the in-game strip could not be created: {error}");
            }

            hotkey::watch(app.handle().clone());
            hotkey::watch_toggle(app.handle().clone());
            game::watch(app.handle().clone());
            shell::watch_foreground(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build AMD Liquid HUD");

    // Closing the window ends the app; the ETW session has to go with it or it
    // is left behind for the next launch to clean up.
    app.run(|handle, event| {
        // The settings window is the app. Closing it must end everything,
        // including the overlay window, which has no close button of its own.
        if let tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { .. },
            ..
        } = &event
        {
            if label.as_str() == shell::MAIN {
                handle.exit(0);
            }
        }
        if matches!(event, tauri::RunEvent::Exit) {
            fps::stop();
            adlx::stop();
            game::stop();
            cputemp::stop();
        }
    });
}
