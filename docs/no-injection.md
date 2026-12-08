# What this program does not do to other programs

The overlay is an ordinary always-on-top window. The application never injects into, reads from, or writes to another process.

This is a standing rule, not a description of one release. Anything that needs one of the calls below is a design change that has to be raised and agreed, not a detail added quietly.

## The calls that are out

- `OpenProcess` with any write, memory or thread right (`PROCESS_VM_WRITE`, `PROCESS_VM_OPERATION`, `PROCESS_CREATE_THREAD`, `PROCESS_ALL_ACCESS` and the rest)
- `ReadProcessMemory`, `WriteProcessMemory`, `NtReadVirtualMemory`, `NtWriteVirtualMemory`
- `CreateRemoteThread`, `CreateRemoteThreadEx`, `NtCreateThreadEx`, `QueueUserAPC`
- `VirtualAllocEx`, `VirtualProtectEx`
- `SetWindowsHookEx`, `SetWinEventHook`, and any global or API hook, including Detours, MinHook and EasyHook
- DLL injection of any kind, and any anti-cheat evasion: nothing here hides from, patches, or feeds a false result to another program's protection

## What it does instead, and why none of it is the above

- **Its own window.** The overlay, the strip and the drawer are windows this process owns. Click-through and always-on-top are properties of those windows.
- **No keyboard hook.** The hotkeys are read by polling the keyboard state with `GetAsyncKeyState` inside this process, in `lib.rs`. No hook is installed, so no keystroke is filtered, swallowed or forwarded for any other program.
- **Performance counters.** GPU load, VRAM, CPU load and clock come from PDH counters, read through the documented counter API. No process is opened.
- **An ETW session of its own.** Frames are counted by subscribing to the same Event Tracing for Windows providers Intel's PresentMon uses, as a consumer. Nothing is attached to the game.
- **The graphics library in the system folder.** `amdadlx64.dll` is loaded from `System32`, where the AMD driver put it, and only the documented entry points are called.
- **One read-only query of a process name.** To know which game is in front, for the per-game profiles, the app takes the foreground window, asks Windows for its process id, opens that process with `PROCESS_QUERY_LIMITED_INFORMATION` (the right Task Manager asks for, no memory access, no write, no thread) and reads its image name with `QueryFullProcessImageNameW`. Then it closes the handle. That is the whole of its contact with another process, and it is in `src-tauri/src/game.rs`.
- **A driver that is the user's install, not ours.** CPU temperature on Ryzen is read from a CPU register, and user-mode code cannot do that. The app opens the device of PawnIO, a signed kernel driver published at pawnio.eu, which the user installs themselves, and loads the unmodified signed AMDFamily17 module into it through PawnIO's published interface. Nothing in this repository builds, ships, bundles, downloads, installs or updates a driver, and the app never asks for one to be installed. Without PawnIO the app runs exactly as it otherwise would, with a dash where the temperature would be and a line in `cputemp.log` saying why.
- **What that means for a game with anti-cheat.** This is a gaming overlay, so it is worth reading before installing anything: a kernel driver loaded by another program can be visible to anti-cheat software, and whether that is acceptable is that game's decision and the user's. The app itself does nothing that touches another process, and it neither hides from nor interferes with any protection. If a game's anti-cheat objects to PawnIO, the answer is not to install PawnIO and lose the temperature reading, not to work around the protection.

## A related rule: no elevated delete of anything the user can write to

The installer and the uninstaller run as administrator, and the folders under `%LOCALAPPDATA%` and `%APPDATA%` are writable by any process running as the user. A recursive delete of such a folder checks a path and then walks it, which are two separate operations, so a junction swapped in between sends the delete somewhere else with administrator rights. 3.1.2 narrowed that with a reparse-point-aware walk run from the installed program. 3.1.3 removes the elevated delete instead of defending it.

What the installer and uninstaller delete, and nothing else: the program folder in Program Files, the shortcuts they created, their own registry keys and the start-with-Windows Scheduled Task. They never delete the old per-user folder, the settings, the per-game profiles or the logs, and the template's own recursive delete of the app data folders is switched off in the uninstall hook (`src-tauri/windows/hooks.nsh`). The old per-user build's uninstaller is still never run.

`src-tauri/src/oldinstall.rs` is not called by the installer, the uninstaller or the app. It runs only when a person starts the program by hand with `--remove-folder <full path>`. It refuses to run elevated (exit code 4, nothing deleted, checked before anything else), it removes exactly the folder typed on the command line and never one built from an environment variable or the registry, and a junction or directory symlink inside the tree is removed as a link and never entered. Run with the person's own rights, it can destroy nothing they could not already destroy. There is no window, so the outcome is the exit code and a line in `%LOCALAPPDATA%\AMDLiquidHUD\install.log`.

The uninstaller's "delete app data" box is hidden, because ticking it would delete nothing. That needed a change to Tauri's installer template. `src-tauri/windows/installer.nsi` is a copy of `crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi` at tag `tauri-cli-v2.13.0` in `tauri-apps/tauri`, and differs in one block: under "Uninstaller Pages", after `!include "pages\uninstall-confirm.nsh"`, a new `Function un.ConfirmShowKept` (calls the stock `un.ConfirmShow`, hides its check box, adds the text line) and the line `!define MUI_PAGE_CUSTOMFUNCTION_SHOW` now naming it. To upgrade the CLI, diff the new tag's template against this file, expect only that block, and re-apply it. The CI proof plants junctions and sentinel folders and fails if the install or the uninstall removes, replaces or follows any of them.

The photographed page is from the Windows Server CI runner at 100% scaling: four lines, breaking at word boundaries, nothing clipped, the paragraph sitting in the slot the box used. It has not been seen at 125% or 150% scaling, or in a language other than English. The text is a static control with a fixed 80-unit height, so a longer translation could clip.

If cleanup of the old per-user copy is wanted again, it belongs in a process that is not elevated, on a path the user picks, and it should report what it would remove before removing anything.

## How to check this again

- `grep -rnE "\b(OpenProcess|ReadProcessMemory|WriteProcessMemory|CreateRemoteThread|VirtualAllocEx|VirtualProtectEx|SetWindowsHookEx|SetWinEventHook|QueueUserAPC)\b" src-tauri/src web/` returns exactly one hit, the `OpenProcess` above, and it is called with `PROCESS_QUERY_LIMITED_INFORMATION`.
- The `windows` crate feature list in `src-tauri/Cargo.toml` is the whole Win32 surface available to the build. Adding a feature that carries an injection API is itself the design change.
- Every `unsafe` block is a documented Win32 call: PDH, ETW, registry reads, `CreateFile`, `DeviceIoControl`, the window calls, the Task Scheduler interface, and the process-name query above.
