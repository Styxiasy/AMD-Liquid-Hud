// Start with Windows, with the permissions the ETW frame counter needs.
//
// The FPS reading needs an ETW session, and Windows only lets administrators or
// "Performance Log Users" members start one. Asking for that at every boot would
// mean a UAC prompt at every boot, so instead this registers a Scheduled Task
// that runs the app at sign-in with the highest available privileges. Windows
// starts it without a prompt; the user approves one elevation when the task is
// created, and never again.
//
// Registering a highest-privileges task is itself an administrative action
// (schtasks refuses from a normal process with "Access is denied"), so the first
// run offers it once and, if accepted, re-launches this same executable elevated
// to do the registration. Everything here is optional: with no task registered
// the app runs normally and FPS stays at "N/A".

pub const TASK_NAME: &str = "AMD Liquid HUD";
const AUTOSTART_FLAG: &str = "--autostart";
const REGISTER_FLAG: &str = "--register-autostart";

/// True when the Scheduled Task exists.
pub fn is_registered() -> bool {
    #[cfg(target_os = "windows")]
    {
        platform::schtasks(&["/Query", "/TN", TASK_NAME]).is_ok()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Creates or refreshes the logon task. Needs to run elevated.
pub fn register() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let action = format!("\"{}\" {}", exe.display(), AUTOSTART_FLAG);
        platform::schtasks(&[
            "/Create",
            "/TN",
            TASK_NAME,
            "/TR",
            &action,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])?;
        platform::relax_task_limits();
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Autostart is a Windows feature".to_string())
    }
}

/// Removes the logon task.
pub fn remove() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        platform::schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]).map(|_| ())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Autostart is a Windows feature".to_string())
    }
}

/// Starts an elevated copy of this program with one switch, which makes
/// Windows show its approval prompt. Returns false if the prompt could not open.
pub fn relaunch_elevated(argument: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        platform::relaunch_elevated(argument)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = argument;
        false
    }
}

/// Handles the command line switches. Returns true when the process has done
/// its work and should exit without starting the interface.
pub fn handle_command_line() -> bool {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|value| value == REGISTER_FLAG) {
        #[cfg(target_os = "windows")]
        {
            let message = match register() {
                Ok(()) => format!(
                    "AMD Liquid HUD will now start with Windows, elevated, with no prompt.\n\n\
                     To undo this, run:\nschtasks /Delete /TN \"{}\" /F",
                    TASK_NAME
                ),
                Err(error) => format!(
                    "Windows refused to create the startup task.\n\n{}",
                    error
                ),
            };
            platform::message(&message, "AMD Liquid HUD");
        }
        return true;
    }

    if arguments.iter().any(|value| value == "--remove-autostart") {
        #[cfg(target_os = "windows")]
        {
            let message = match remove() {
                Ok(()) => "AMD Liquid HUD no longer starts with Windows.".to_string(),
                Err(error) => format!("Could not remove the startup task.\n\n{}", error),
            };
            platform::message(&message, "AMD Liquid HUD");
        }
        return true;
    }

    if arguments.iter().any(|value| value == "--install-autostart") {
        #[cfg(target_os = "windows")]
        {
            if is_registered() {
                platform::message(
                    "AMD Liquid HUD already starts with Windows.",
                    "AMD Liquid HUD",
                );
            } else if register().is_err() {
                // Not elevated: hand the same work to an elevated copy of us.
                if !platform::relaunch_elevated(REGISTER_FLAG) {
                    platform::message(
                        "Could not ask Windows for permission to create the startup task.",
                        "AMD Liquid HUD",
                    );
                }
            } else {
                platform::message(
                    "AMD Liquid HUD will now start with Windows, elevated, with no prompt.",
                    "AMD Liquid HUD",
                );
            }
        }
        return true;
    }

    false
}

/// First run: offer the logon task once, then remember the answer.
pub fn offer_once(started_by_task: bool) {
    #[cfg(target_os = "windows")]
    {
        if started_by_task || is_registered() || platform::declined_before() {
            return;
        }
        let accepted = platform::ask(
            "Start AMD Liquid HUD automatically when you sign in?\n\n\
             The FPS counter needs permission to trace frames, which Windows only \
             gives to administrators. Starting the app from a startup task gives it \
             that permission without a prompt at every boot. Windows will ask for \
             approval once, now.\n\n\
             تشغيل البرنامج تلقائياً عند تسجيل الدخول مع صلاحيات المدير؟ ستظهر \
             نافذة الموافقة مرة واحدة فقط، ولن تظهر عند كل تشغيل.",
            "AMD Liquid HUD",
        );
        if accepted {
            if register().is_err() {
                platform::relaunch_elevated(REGISTER_FLAG);
            }
        } else {
            platform::remember_declined();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = started_by_task;
    }
}

/// One running copy per user session. Returns false when another copy already
/// holds the lock, which is what stops a logon start from stacking on top of a
/// copy the user opened by hand.
pub fn acquire_single_instance() -> bool {
    #[cfg(target_os = "windows")]
    {
        platform::acquire_single_instance()
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::TASK_NAME;
    use std::path::PathBuf;
    use std::process::Command;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, SW_SHOWNORMAL,
    };

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn schtasks(arguments: &[&str]) -> Result<String, String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let output = Command::new("schtasks.exe")
            .args(arguments)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| error.to_string())?;

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if output.status.success() {
            Ok(stdout)
        } else if stderr.is_empty() {
            Err(stdout)
        } else {
            Err(stderr)
        }
    }

    /// schtasks defaults to "not on battery" and "stop after 3 days", and has
    /// no switches for either. Best effort: the task works without this.
    pub fn relax_task_limits() {
        use std::os::windows::process::CommandExt;
        let script = format!(
            "$s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries \
             -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
             Set-ScheduledTask -TaskName '{TASK_NAME}' -Settings $s"
        );
        let _ = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(0x0800_0000) // no console window
            .status();
    }

    pub fn message(text: &str, caption: &str) {
        let body = wide(text);
        let title = wide(caption);
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    pub fn ask(text: &str, caption: &str) -> bool {
        let body = wide(text);
        let title = wide(caption);
        let answer = unsafe {
            MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        answer == IDYES
    }

    pub fn relaunch_elevated(argument: &str) -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let verb = wide("runas");
        let file = wide(&exe.to_string_lossy());
        let parameters = wide(argument);
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR(parameters.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        result.0 as isize > 32
    }

    fn marker_path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")?;
        let mut path = PathBuf::from(base);
        path.push("AMDLiquidHUD");
        Some(path.join("autostart-declined"))
    }

    pub fn declined_before() -> bool {
        marker_path().map(|path| path.exists()).unwrap_or(false)
    }

    pub fn remember_declined() {
        if let Some(directory) = marker_path().and_then(|path| path.parent().map(|p| p.to_path_buf())) {
            let _ = std::fs::create_dir_all(directory);
        }
        if let Some(path) = marker_path() {
            let _ = std::fs::write(path, b"1");
        }
    }

    pub fn acquire_single_instance() -> bool {
        let name = wide(&format!("Local\\{}-single-instance", TASK_NAME.replace(' ', "")));
        match unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) } {
            Ok(_handle) => unsafe { GetLastError() != ERROR_ALREADY_EXISTS },
            // An elevated copy owns the mutex and this one may not open it:
            // that still means a copy is running.
            Err(error) => error.code() != ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}
