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

## A related rule: no recursive delete through a link

The installer runs as administrator and the app's folders under `%LOCALAPPDATA%` and `%APPDATA%` are writable by any process running as the user. The installer script therefore never runs `RMDir /r` on them. The installed program does the removal (`src-tauri/src/oldinstall.rs`, started with `--remove-old-install` or `--remove-data-folder`), checks `FILE_ATTRIBUTE_REPARSE_POINT` on every entry, removes a junction or directory symlink as a link and never descends into it. The CI proof plants junctions pointing at sentinel folders and fails if anything inside is touched.

Known limit: between the program checking that a folder is a real directory and listing it, a process running as the user could swap it for a junction. That needs the swap to land inside a window of microseconds on a folder the user's own processes have to guess the timing of, and the program is the only thing that deletes from it, so it is accepted and written down rather than closed.

## How to check this again

- `grep -rnE "\b(OpenProcess|ReadProcessMemory|WriteProcessMemory|CreateRemoteThread|VirtualAllocEx|VirtualProtectEx|SetWindowsHookEx|SetWinEventHook|QueueUserAPC)\b" src-tauri/src web/` returns exactly one hit, the `OpenProcess` above, and it is called with `PROCESS_QUERY_LIMITED_INFORMATION`.
- The `windows` crate feature list in `src-tauri/Cargo.toml` is the whole Win32 surface available to the build. Adding a feature that carries an injection API is itself the design change.
- Every `unsafe` block is a documented Win32 call: PDH, ETW, registry reads, `CreateFile`, `DeviceIoControl`, the window calls, the Task Scheduler interface, and the process-name query above.
