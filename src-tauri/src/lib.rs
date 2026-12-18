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
mod nvml;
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

/// The switch belongs to the in-game strip. It takes no window argument on
/// purpose: there is no caller that can hand it the settings window, so the
/// app's own interface can never be made unclickable from here.
#[tauri::command]
fn set_click_through(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    shell::set_click_through(&app, enabled);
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

/// Toggles the in-game strip from the first-run guide's test button.
#[tauri::command]
fn toggle_overlay(app: tauri::AppHandle) -> bool {
    shell::hotkey(&app);
    true
}

/// Opens the releases page in the default browser. Only the project's own
/// releases URL is accepted, so the page cannot turn this into a general
/// launcher for any address.
#[tauri::command]
fn open_url(url: String) -> Result<bool, String> {
    if !url.starts_with("https://github.com/Styxiasy/AMD-Liquid-HUD/releases") {
        return Err("Only the release page can be opened.".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize > 32 {
            Ok(true)
        } else {
            Err("Windows could not open the browser.".to_string())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
        Err("Opening a browser link is a Windows feature.".to_string())
    }
}

/// Plain-text diagnostics for the System page's copy button. App version,
/// which readings have a value, and the sizes of the log files under
/// %LOCALAPPDATA%\AMDLiquidHUD. No user name, paths or readings are included.
#[tauri::command]
fn diagnostics_info() -> String {
    let reading = |ok: bool| if ok { "reading" } else { "no reading" };
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("Native build: {}", env!("CARGO_PKG_VERSION")));
    lines.push("Sensor status:".to_string());
    lines.push(format!(
        "  ADLX (AMD GPU temperature, power, fan): {}",
        reading(adlx::latest().is_some())
    ));
    lines.push(format!(
        "  NVML (NVIDIA GPU temperature, power, fan): {}",
        reading(nvml::latest().is_some())
    ));
    lines.push(format!(
        "  CPU temperature (PawnIO): {}",
        reading(cputemp::latest().is_some())
    ));
    lines.push(format!(
        "  FPS (ETW frame counter): {}",
        reading(fps::latest().is_some())
    ));
    lines.push("Log files:".to_string());
    let mut found = 0usize;
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        let dir = std::path::PathBuf::from(base).join("AMDLiquidHUD");
        for folder in [dir.clone(), dir.join("logs")] {
            let in_logs = folder != dir;
            if let Ok(entries) = std::fs::read_dir(&folder) {
                let mut entries: Vec<_> = entries.flatten().collect();
                entries.sort_by_key(|entry| entry.file_name());
                for entry in entries {
                    let path = entry.path();
                    if !path.is_file() {
                        continue;
                    }
                    if in_logs {
                        let csv = path
                            .extension()
                            .map(|ext| ext.to_string_lossy().as_ref() == "csv")
                            .unwrap_or(false);
                        if !csv {
                            continue;
                        }
                    }
                    let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
                    let name = entry.file_name().to_string_lossy().to_string();
                    let shown = if in_logs { format!("logs/{name}") } else { name };
                    lines.push(format!("  {shown}: {size} bytes"));
                    found += 1;
                }
            }
        }
    }
    if found == 0 {
        lines.push("  none yet".to_string());
    }
    lines.join("\n")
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
    // The window is the content, so there is no floor above the content width:
    // a 480px floor on a 390px panel was itself a source of empty bands.
    let minimum = if layout == "overlay" {
        150.0
    } else if layout == "vertical" {
        200.0
    } else if top {
        100.0
    } else {
        0.0
    };
    // The strip sits on top of a game, so it keeps no transparent margin
    // around itself: a transparent pixel still takes the mouse.
    // The panel carries its own gutter now, so the window adds nothing to it.
    let padding = if overlay { 2.0 } else { 0.0 };
    let target_width = (width.max(minimum) + padding).clamp(100.0, 1400.0);
    let target_height = (height + padding).clamp(120.0, 1400.0);

    if overlay {
        // The strip is sized and pinned in one call, and the position is worked
        // out from the size being applied. Doing it in two steps, size here and
        // position after, leaves a right-anchored strip hanging off the edge it
        // was pinned to, so this is the only path that may place it. `pin` is
        // kept in the signature because the page sends it; the position is now
        // recomputed on every fit rather than only when the corner changed.
        let side = side.unwrap_or_else(|| "right".to_string());
        shell::place_overlay(&window, target_width, target_height, &side);
        return;
    }

    let _ = window.set_size(tauri::LogicalSize::new(target_width, target_height));
    let _ = pin;
}

/* ------------------- click-through escape hatch ------------------- */

#[cfg(target_os = "windows")]
mod hotkey {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::thread;
    use std::time::Duration;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};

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

    /// While the strip ignores the mouse, Ctrl+Alt+H gives it back. The settings
    /// window is never click-through, so its own switch is always the other way
    /// out of this.
    pub fn watch(app: tauri::AppHandle) {
        use tauri::Emitter;
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(120));
            if !crate::shell::click_through() {
                continue;
            }
            let pressed = unsafe {
                GetAsyncKeyState(VK_CONTROL.0 as i32) < 0
                    && GetAsyncKeyState(VK_MENU.0 as i32) < 0
                    && GetAsyncKeyState('H' as i32) < 0
            };
            if pressed {
                crate::shell::set_click_through(&app, false);
                let _ = app.emit("click-through-off", true);
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod hotkey {
    pub fn set_toggle(_vk: u32, _mods: u32) {}
    pub fn watch_toggle(_app: tauri::AppHandle) {}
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
    adlx::start();
    nvml::start();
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
            overlay_visible,
            toggle_overlay,
            open_url,
            diagnostics_info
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
            nvml::stop();
            game::stop();
            cputemp::stop();
        }
    });
}
