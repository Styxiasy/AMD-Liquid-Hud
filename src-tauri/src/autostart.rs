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
//
// Because the task runs elevated, the program it starts must live where an
// ordinary process cannot write. That is why the app installs per machine, into
// Program Files: from a per-user install in %LOCALAPPDATA% any program running
// as the user could replace the exe and be started elevated at the next sign-in.
// Do not move the install back without taking the elevated task away.

pub const TASK_NAME: &str = "AMD Liquid HUD";
const AUTOSTART_FLAG: &str = "--autostart";
const REGISTER_FLAG: &str = "--register-autostart";

const NOT_INSTALLED: &str = "Start with Windows needs the installed copy. This one \
is running from a folder any program running as you can write to, and a task that \
starts it at sign-in with administrator rights would run whatever is in that folder. \
Install AMD Liquid HUD with the installer to use this.";

/// Refuses to register the logon task for a copy that lives where an ordinary
/// program can write.
///
/// The task starts the program at sign-in with the highest available
/// privileges. Pointed at a folder the user can write to, it would start
/// whatever had been put there by the next sign-in, elevated and without a
/// prompt, which is the hole the per-machine install exists to close. So the
/// task is only ever registered for a copy under Program Files, and the
/// portable copy keeps working without it.
pub fn installed_copy() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let Some(folder) = exe.parent() else {
        return Err(NOT_INSTALLED.to_string());
    };
    // Belt and braces: the environment could name anything, so a folder inside
    // the user's own profile is refused even if some variable calls it Program
    // Files.
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        if folder.starts_with(std::path::Path::new(&profile)) {
            return Err(NOT_INSTALLED.to_string());
        }
    }
    for root in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(root) {
            if folder.starts_with(std::path::Path::new(&base)) {
                return Ok(());
            }
        }
    }
    Err(NOT_INSTALLED.to_string())
}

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
///
/// The task is registered from an XML definition rather than from schtasks'
/// switches: the switches cannot say "do not stop on battery" or "no time
/// limit", and the code that patched those in afterwards ran a second program,
/// PowerShell, inside an elevated process for two settings. One definition sets
/// everything, and there is nothing left to run.
pub fn register() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        installed_copy()?;
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let user = current_user()?;
        let definition = task_xml(&user, &exe.to_string_lossy());

        // Handed over as a string, not as a file. Writing the definition to
        // %TEMP% and giving schtasks its path left the definition of a task that
        // runs elevated in a folder any process running as this user can write
        // to, for as long as the two steps took: long enough for another process
        // to replace the file and have an administrator register its task.
        platform::register_task(&definition)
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

/// The signed-in account, in the form the task definition wants.
fn current_user() -> Result<String, String> {
    let name = std::env::var("USERNAME")
        .map_err(|_| "Windows did not report the signed-in user".to_string())?;
    Ok(match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{name}"),
        _ => name,
    })
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The task definition handed to schtasks. Pure so its shape can be checked
/// without a scheduler: the run level, the two battery settings and the missing
/// time limit are the fields that matter, and they are what the old code needed
/// a second program for.
fn task_xml(user: &str, exe: &str) -> String {
    let user = escape_xml(user);
    let exe = escape_xml(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts AMD Liquid HUD at sign-in with the privileges the frame counter needs.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>{flag}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        user = user,
        exe = exe,
        flag = AUTOSTART_FLAG
    )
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

    /// A program in the system folder, by full path. Never by bare name: Windows
    /// resolves a bare name through the program's own folder first, and this runs
    /// inside an elevated process, so a schtasks.exe dropped beside the app would
    /// be started with administrator rights.
    ///
    /// The folder comes from Windows itself rather than from %SystemRoot%. That
    /// variable is a string any process running as this user can set, and the
    /// path built from it is the program an elevated process runs; asking
    /// Windows for the folder costs the same and removes the question.
    fn system_tool(name: &str) -> Result<PathBuf, String> {
        use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

        let mut buffer = [0u16; 260];
        let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        if length == 0 || length >= buffer.len() {
            return Err("Windows would not say where its system folder is".to_string());
        }
        let folder = PathBuf::from(String::from_utf16_lossy(&buffer[..length]));
        Ok(folder.join(name))
    }

    pub fn schtasks(arguments: &[&str]) -> Result<String, String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let output = Command::new(system_tool("schtasks.exe")?)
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

    /// Registers the logon task straight from its definition, through the Task
    /// Scheduler's own interface.
    ///
    /// schtasks can only read a definition from a file, so this is the one way
    /// to hand one over without a file existing at any point. The definition is
    /// passed as text and the scheduler parses it itself; the user, password and
    /// security-descriptor arguments are left empty because the definition names
    /// the account and the run level.
    ///
    /// The interface is per-thread, so COM is initialised on the calling thread
    /// and uninitialised only if it was this call that initialised it.
    pub fn register_task(definition: &str) -> Result<(), String> {
        use windows::core::BSTR;
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::System::TaskScheduler::{
            ITaskService, TaskScheduler, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN,
        };
        use windows::Win32::System::Variant::VARIANT;

        unsafe {
            // S_FALSE means this thread was already initialised, and a changed
            // mode means something else initialised it differently; either way
            // the call below works and this function must not uninitialise what
            // it did not initialise.
            let owned = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let result = (|| -> Result<(), String> {
                let service: ITaskService =
                    CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
                        .map_err(|error| format!("could not reach the Task Scheduler: {error}"))?;
                let empty = VARIANT::default();
                service
                    .Connect(&empty, &empty, &empty, &empty)
                    .map_err(|error| format!("could not connect to the Task Scheduler: {error}"))?;
                let folder = service
                    .GetFolder(&BSTR::from("\\"))
                    .map_err(|error| format!("could not open the task folder: {error}"))?;
                folder
                    .RegisterTask(
                        &BSTR::from(TASK_NAME),
                        &BSTR::from(definition),
                        TASK_CREATE_OR_UPDATE.0,
                        &empty,
                        &empty,
                        TASK_LOGON_INTERACTIVE_TOKEN,
                        &empty,
                    )
                    .map_err(|error| format!("Windows refused to create the task: {error}"))?;
                Ok(())
            })();
            if owned {
                CoUninitialize();
            }
            result
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_runs_elevated_at_logon_with_no_time_limit() {
        let xml = task_xml("PC\\mohammed", r"C:\Program Files\AMD Liquid HUD\amd-liquid-hud.exe");
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        assert!(xml.contains("--autostart"));
    }

    #[test]
    fn a_path_with_an_ampersand_cannot_break_the_definition() {
        let xml = task_xml("PC\\user", r"C:\Games & Tools\hud.exe");
        assert!(xml.contains("C:\\Games &amp; Tools\\hud.exe"));
        assert!(!xml.contains("Games & Tools"));
    }

    #[test]
    fn the_definition_is_handed_over_as_text_with_no_byte_order_mark() {
        // It used to be written to a file as UTF-16LE with a byte order mark,
        // because that is what schtasks reads. It now goes to the Task
        // Scheduler as a string, where a byte order mark would be a character
        // in the definition rather than a file marker.
        let xml = task_xml("PC\\user", r"C:\Program Files\AMD Liquid HUD\amd-liquid-hud.exe");
        assert!(xml.starts_with("<?xml"));
        assert!(!xml.contains('\u{feff}'));
    }
}
